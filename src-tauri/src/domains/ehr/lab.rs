use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{
    FhirCodeableConcept, FhirCodeableReference, FhirIdentifier, FhirReference,
};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirServiceRequest {
    pub resource_type: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifier: Vec<FhirIdentifier>,
    pub status: String,
    pub intent: String,
    pub priority: String,
    pub code: FhirCodeableReference,
    pub subject: FhirReference,
    pub encounter: FhirReference,
    pub authored_on: String,
    pub requester: FhirReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirDiagnosticReport {
    pub resource_type: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub based_on: Vec<FhirReference>,
    pub status: String,
    pub code: FhirCodeableConcept,
    pub subject: FhirReference,
    pub issued: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub performer: Vec<FhirReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conclusion_code: Vec<FhirCodeableConcept>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateLabOrderInput {
    pub country_code: String,
    pub site_uid: String,
    pub patient_uid: String,
    pub encounter_uid: String,
    pub requester_uid: String,
    pub test_loinc_code: String,
    pub test_display: String,
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordLabResultInput {
    pub country_code: String,
    pub site_uid: String,
    pub lab_order_uid: String,
    pub verified_by_uid: String,
    pub result_value: String,
    pub is_critical: bool,
    pub interpretation_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct CriticalLabResultAlert {
    pub uid: String,
    pub patient_uid: String,
    pub lab_order_uid: String,
    pub loinc_code: String,
    pub result_value: String,
    pub issued_at: String,
}

#[derive(Debug, sqlx::FromRow)]
struct LabOrderRow {
    uid: String,
    site_uid: String,
    patient_uid: String,
    test_loinc_code: String,
    fhir_json: String,
}

/// HL7 FHIR R5 `ServiceRequest` & `DiagnosticReport` laboratory workflows,
/// specimen barcode generation, and critical result alerts.
pub struct LabService;

impl LabService {
    pub async fn create_order(
        db: &Database,
        input: CreateLabOrderInput,
    ) -> AppResult<(FhirServiceRequest, String)> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        CanonicalUid::parse(&input.encounter_uid)?;
        CanonicalUid::parse(&input.requester_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let order_uid = mutation.next_uid(&input.country_code, "LAB").await?;
        let now = Utc::now();
        let specimen_barcode = format!(
            "ZH-{}-SPEC-{}-{:06}",
            input.country_code.trim().to_ascii_uppercase(),
            now.format("%Y%m%d"),
            order_uid.sequence()
        );

        let fhir_order = FhirServiceRequest {
            resource_type: "ServiceRequest".to_string(),
            id: order_uid.to_string(),
            identifier: vec![FhirIdentifier {
                use_field: Some("usual".to_string()),
                system: Some("https://zarishhealth.org/specimen-barcode".to_string()),
                value: specimen_barcode.clone(),
            }],
            status: "active".to_string(),
            intent: "order".to_string(),
            priority: input.priority.trim().to_ascii_lowercase(),
            code: FhirCodeableReference {
                concept: Some(FhirCodeableConcept::from_coding(
                    "http://loinc.org",
                    &input.test_loinc_code,
                    &input.test_display,
                )),
                reference: None,
            },
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            encounter: FhirReference::new("Encounter", &input.encounter_uid, None),
            authored_on: now.to_rfc3339(),
            requester: FhirReference::new("Practitioner", &input.requester_uid, None),
        };

        let fhir_val = serde_json::to_value(&fhir_order)?;
        let fhir_str = serde_json::to_string(&fhir_order)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_lab_orders (
                uid, site_uid, patient_uid, encounter_uid, test_loinc_code,
                specimen_barcode, priority, status, fhir_json, ordered_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, ?9)
            "#,
        )
        .bind(order_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.encounter_uid)
        .bind(&input.test_loinc_code)
        .bind(&specimen_barcode)
        .bind(&fhir_order.priority)
        .bind(&fhir_str)
        .bind(&fhir_order.authored_on)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.requester_uid,
                    domain: DomainKind::Ehr,
                    action: "LAB_ORDER_CREATE",
                    resource_type: "ServiceRequest",
                    resource_id: order_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "specimen_barcode": specimen_barcode,
                        "test_loinc_code": input.test_loinc_code,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok((fhir_order, specimen_barcode))
    }

    pub async fn record_result(
        db: &Database,
        input: RecordLabResultInput,
    ) -> AppResult<FhirDiagnosticReport> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.lab_order_uid)?;
        CanonicalUid::parse(&input.verified_by_uid)?;

        let order: LabOrderRow = sqlx::query_as(
            r#"
            SELECT uid, site_uid, patient_uid, test_loinc_code, fhir_json
            FROM ehr_lab_orders
            WHERE uid = ?1 AND site_uid = ?2
            "#,
        )
        .bind(&input.lab_order_uid)
        .bind(&input.site_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!("lab order '{}' not found", input.lab_order_uid))
        })?;

        let parsed_order: FhirServiceRequest = serde_json::from_str(&order.fhir_json)?;
        let test_concept = parsed_order.code.concept.unwrap_or_else(|| {
            FhirCodeableConcept::from_coding("http://loinc.org", &order.test_loinc_code, &order.test_loinc_code)
        });

        let mut mutation = db.begin_atomic().await?;
        let report_uid = mutation.next_uid(&input.country_code, "DIAG").await?;
        let now = Utc::now().to_rfc3339();

        let conclusion_codes = if input.is_critical {
            vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/v3-ObservationInterpretation",
                "CRIT",
                "Critical abnormal result",
            )]
        } else {
            vec![]
        };

        let fhir_report = FhirDiagnosticReport {
            resource_type: "DiagnosticReport".to_string(),
            id: report_uid.to_string(),
            based_on: vec![FhirReference::new("ServiceRequest", &order.uid, None)],
            status: "final".to_string(),
            code: test_concept,
            subject: FhirReference::new("Patient", &order.patient_uid, None),
            issued: now.clone(),
            performer: vec![FhirReference::new("Practitioner", &input.verified_by_uid, None)],
            conclusion: Some(match &input.interpretation_note {
                Some(note) => format!("{} — {}", input.result_value, note),
                None => input.result_value.clone(),
            }),
            conclusion_code: conclusion_codes,
        };

        let fhir_val = serde_json::to_value(&fhir_report)?;
        let fhir_str = serde_json::to_string(&fhir_report)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_lab_results (
                uid, site_uid, patient_uid, lab_order_uid, loinc_code,
                result_value, is_critical, verified_by_uid, fhir_json, issued_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
        )
        .bind(report_uid.as_str())
        .bind(&order.site_uid)
        .bind(&order.patient_uid)
        .bind(&order.uid)
        .bind(&order.test_loinc_code)
        .bind(&input.result_value)
        .bind(if input.is_critical { 1_i64 } else { 0_i64 })
        .bind(&input.verified_by_uid)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query("UPDATE ehr_lab_orders SET status = 'completed' WHERE uid = ?1")
            .bind(&order.uid)
            .execute(&mut **mutation.tx())
            .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &order.site_uid,
                    actor_uid: &input.verified_by_uid,
                    domain: DomainKind::Ehr,
                    action: "LAB_RESULT_VERIFY",
                    resource_type: "DiagnosticReport",
                    resource_id: report_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "lab_order_uid": order.uid,
                        "is_critical": input.is_critical,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_report)
    }

    pub async fn list_critical_results(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<CriticalLabResultAlert>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, patient_uid, lab_order_uid, loinc_code, result_value, issued_at
            FROM ehr_lab_results
            WHERE site_uid = ?1 AND is_critical = 1
            ORDER BY issued_at DESC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

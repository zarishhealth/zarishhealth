use chrono::{Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirImmunizationProtocol {
    pub dose_number: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirImmunization {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub vaccine_code: FhirCodeableConcept,
    pub patient: FhirReference,
    pub occurrence_date_time: String,
    pub lot_number: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocol_applied: Vec<FhirImmunizationProtocol>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordImmunizationInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub vaccine_code: String,
    pub vaccine_display: String,
    pub dose_number: i64,
    pub lot_number: String,
    pub administered_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct OverdueImmunizationAlert {
    pub uid: String,
    pub patient_uid: String,
    pub vaccine_code: String,
    pub dose_number: i64,
    pub next_due_date: String,
}

/// HL7 FHIR R5 `Immunization` service managing pediatric/maternal EPI schedules,
/// vaccine lot tracking, and overdue alerts.
pub struct ImmunizationService;

impl ImmunizationService {
    /// Computes the next EPI scheduled date for multi-dose pediatric/maternal vaccines.
    pub fn compute_next_due_date(
        vaccine_code: &str,
        dose_number: i64,
        administered: NaiveDate,
    ) -> Option<NaiveDate> {
        let code = vaccine_code.trim().to_ascii_uppercase();
        match (code.as_str(), dose_number) {
            ("PENTA" | "OPV" | "PCV", 1 | 2) => Some(administered + Duration::days(28)),
            ("ROTA", 1) => Some(administered + Duration::days(28)),
            ("MCV" | "MR", 1) => Some(administered + Duration::days(180)),
            ("TT" | "TD", 1) => Some(administered + Duration::days(28)),
            ("TT" | "TD", 2) => Some(administered + Duration::days(180)),
            _ => None,
        }
    }

    pub async fn record_immunization(
        db: &Database,
        input: RecordImmunizationInput,
    ) -> AppResult<(FhirImmunization, Option<String>)> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        if input.dose_number <= 0 || input.lot_number.trim().is_empty() {
            return Err(AppError::Validation(
                "dose_number must be >= 1 and lot_number is required".to_string(),
            ));
        }

        let next_due = Self::compute_next_due_date(
            &input.vaccine_code,
            input.dose_number,
            input.administered_date,
        )
        .map(|d| d.format("%Y-%m-%d").to_string());

        let mut mutation = db.begin_atomic().await?;
        let imm_uid = mutation.next_uid(&input.country_code, "IMM").await?;
        let occurrence = format!(
            "{}T{}",
            input.administered_date.format("%Y-%m-%d"),
            Utc::now().format("%H:%M:%SZ")
        );

        let fhir_imm = FhirImmunization {
            resource_type: "Immunization".to_string(),
            id: imm_uid.to_string(),
            status: "completed".to_string(),
            vaccine_code: FhirCodeableConcept::from_coding(
                "http://hl7.org/fhir/sid/cvx",
                &input.vaccine_code,
                &input.vaccine_display,
            ),
            patient: FhirReference::new("Patient", &input.patient_uid, None),
            occurrence_date_time: occurrence.clone(),
            lot_number: input.lot_number.trim().to_string(),
            protocol_applied: vec![FhirImmunizationProtocol {
                dose_number: input.dose_number.to_string(),
                series: Some("EPI".to_string()),
            }],
        };

        let fhir_val = serde_json::to_value(&fhir_imm)?;
        let fhir_str = serde_json::to_string(&fhir_imm)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_immunizations (
                uid, site_uid, patient_uid, vaccine_code, dose_number,
                lot_number, administered_at, next_due_date, fhir_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
        )
        .bind(imm_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(input.vaccine_code.trim().to_ascii_uppercase())
        .bind(input.dose_number)
        .bind(input.lot_number.trim())
        .bind(&occurrence)
        .bind(&next_due)
        .bind(&fhir_str)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "IMMUNIZATION_RECORD",
                    resource_type: "Immunization",
                    resource_id: imm_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "vaccine_code": input.vaccine_code,
                        "dose_number": input.dose_number,
                        "lot_number": input.lot_number,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok((fhir_imm, next_due))
    }

    pub async fn list_overdue_for_site(
        db: &Database,
        site_uid: &str,
        as_of_date: NaiveDate,
    ) -> AppResult<Vec<OverdueImmunizationAlert>> {
        CanonicalUid::parse(site_uid)?;
        let date_str = as_of_date.format("%Y-%m-%d").to_string();

        let rows = sqlx::query_as(
            r#"
            SELECT i.uid, i.patient_uid, i.vaccine_code, i.dose_number, i.next_due_date
            FROM ehr_immunizations i
            WHERE i.site_uid = ?1
              AND i.next_due_date IS NOT NULL
              AND i.next_due_date < ?2
              AND NOT EXISTS (
                  SELECT 1 FROM ehr_immunizations follow
                  WHERE follow.patient_uid = i.patient_uid
                    AND follow.vaccine_code = i.vaccine_code
                    AND follow.dose_number > i.dose_number
              )
            ORDER BY i.next_due_date ASC
            "#,
        )
        .bind(site_uid)
        .bind(date_str)
        .fetch_all(db.pool())
        .await?;

        Ok(rows)
    }
}

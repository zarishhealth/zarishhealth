use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirCondition {
    pub resource_type: String,
    pub id: String,
    pub clinical_status: FhirCodeableConcept,
    pub verification_status: FhirCodeableConcept,
    pub code: FhirCodeableConcept,
    pub subject: FhirReference,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<FhirReference>,
    pub recorded_date: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirAllergyIntolerance {
    pub resource_type: String,
    pub id: String,
    pub clinical_status: FhirCodeableConcept,
    pub verification_status: FhirCodeableConcept,
    #[serde(rename = "type")]
    pub allergy_type: FhirCodeableConcept,
    pub category: Vec<String>,
    pub criticality: String,
    pub code: FhirCodeableConcept,
    pub patient: FhirReference,
    pub recorded_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordConditionInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub encounter_uid: Option<String>,
    pub icd10_code: String,
    pub display: String,
    pub clinical_status: String,
    pub severity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordAllergyInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub allergen_code: String,
    pub allergen_name: String,
    pub category: String,
    pub criticality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllergyConflictAlert {
    pub allergy_uid: String,
    pub allergen_code: String,
    pub allergen_display: String,
    pub criticality: String,
    pub matched_medication: String,
}

#[derive(Debug, sqlx::FromRow)]
struct AllergyRow {
    uid: String,
    icd10_or_snomed_code: String,
    severity: Option<String>,
    fhir_json: String,
}

/// HL7 FHIR R5 `Condition` & `AllergyIntolerance` problem list and drug-allergy cross-checking.
pub struct ConditionService;

impl ConditionService {
    pub async fn record_condition(
        db: &Database,
        input: RecordConditionInput,
    ) -> AppResult<FhirCondition> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let cond_uid = mutation.next_uid(&input.country_code, "COND").await?;
        let now = Utc::now().to_rfc3339();

        let fhir_cond = FhirCondition {
            resource_type: "Condition".to_string(),
            id: cond_uid.to_string(),
            clinical_status: FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/condition-clinical",
                &input.clinical_status,
                &input.clinical_status,
            ),
            verification_status: FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/condition-ver-status",
                "confirmed",
                "Confirmed",
            ),
            code: FhirCodeableConcept::from_coding(
                "http://hl7.org/fhir/sid/icd-10",
                &input.icd10_code,
                &input.display,
            ),
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            encounter: input
                .encounter_uid
                .as_deref()
                .map(|e| FhirReference::new("Encounter", e, None)),
            recorded_date: now.clone(),
        };

        let fhir_val = serde_json::to_value(&fhir_cond)?;
        let fhir_str = serde_json::to_string(&fhir_cond)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_conditions (
                uid, site_uid, patient_uid, encounter_uid, record_kind,
                icd10_or_snomed_code, clinical_status, severity, fhir_json, recorded_at
            ) VALUES (?1, ?2, ?3, ?4, 'Condition', ?5, ?6, ?7, ?8, ?9)
            "#,
        )
        .bind(cond_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.encounter_uid)
        .bind(&input.icd10_code)
        .bind(&input.clinical_status)
        .bind(&input.severity)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "CONDITION_RECORD",
                    resource_type: "Condition",
                    resource_id: cond_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "icd10_code": input.icd10_code,
                        "patient_uid": input.patient_uid,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_cond)
    }

    pub async fn record_allergy(
        db: &Database,
        input: RecordAllergyInput,
    ) -> AppResult<FhirAllergyIntolerance> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let allergy_uid = mutation.next_uid(&input.country_code, "ALRG").await?;
        let now = Utc::now().to_rfc3339();

        let fhir_allergy = FhirAllergyIntolerance {
            resource_type: "AllergyIntolerance".to_string(),
            id: allergy_uid.to_string(),
            clinical_status: FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/allergyintolerance-clinical",
                "active",
                "Active",
            ),
            verification_status: FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/allergyintolerance-verification",
                "confirmed",
                "Confirmed",
            ),
            allergy_type: FhirCodeableConcept::from_coding(
                "http://hl7.org/fhir/allergy-intolerance-type",
                "allergy",
                "Allergy",
            ),
            category: vec![input.category.trim().to_ascii_lowercase()],
            criticality: input.criticality.trim().to_ascii_lowercase(),
            code: FhirCodeableConcept::from_coding(
                "http://snomed.info/sct",
                &input.allergen_code,
                &input.allergen_name,
            ),
            patient: FhirReference::new("Patient", &input.patient_uid, None),
            recorded_date: now.clone(),
        };

        let fhir_val = serde_json::to_value(&fhir_allergy)?;
        let fhir_str = serde_json::to_string(&fhir_allergy)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_conditions (
                uid, site_uid, patient_uid, encounter_uid, record_kind,
                icd10_or_snomed_code, clinical_status, severity, fhir_json, recorded_at
            ) VALUES (?1, ?2, ?3, NULL, 'AllergyIntolerance', ?4, 'active', ?5, ?6, ?7)
            "#,
        )
        .bind(allergy_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.allergen_code)
        .bind(&fhir_allergy.criticality)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "ALLERGY_RECORD",
                    resource_type: "AllergyIntolerance",
                    resource_id: allergy_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "allergen": input.allergen_name,
                        "criticality": fhir_allergy.criticality,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_allergy)
    }

    /// Cross-checks a patient's active allergies against a medication code or name
    /// (including common beta-lactam / penicillin class cross-reactivity).
    pub async fn check_drug_allergy_conflicts(
        db: &Database,
        patient_uid: &str,
        medication_code: &str,
        medication_name: &str,
    ) -> AppResult<Vec<AllergyConflictAlert>> {
        CanonicalUid::parse(patient_uid)?;

        let allergies: Vec<AllergyRow> = sqlx::query_as(
            r#"
            SELECT uid, icd10_or_snomed_code, severity, fhir_json
            FROM ehr_conditions
            WHERE patient_uid = ?1
              AND record_kind = 'AllergyIntolerance'
              AND clinical_status = 'active'
            "#,
        )
        .bind(patient_uid)
        .fetch_all(db.pool())
        .await?;

        let med_code_upper = medication_code.to_ascii_uppercase();
        let med_name_upper = medication_name.to_ascii_uppercase();
        let mut alerts = Vec::new();

        for row in allergies {
            let parsed: FhirAllergyIntolerance = serde_json::from_str(&row.fhir_json)?;
            let display = parsed
                .code
                .text
                .clone()
                .unwrap_or_else(|| row.icd10_or_snomed_code.clone());
            let allergen_upper = display.to_ascii_uppercase();
            let allergen_code_upper = row.icd10_or_snomed_code.to_ascii_uppercase();

            let direct_match = allergen_code_upper == med_code_upper
                || med_name_upper.contains(&allergen_upper)
                || allergen_upper.contains(&med_name_upper);

            let penicillin_class_match = (allergen_upper.contains("PENICILLIN")
                || allergen_upper.contains("AMOXICILLIN")
                || allergen_upper.contains("BETA-LACTAM"))
                && (med_name_upper.contains("AMOX")
                    || med_name_upper.contains("AMPICILLIN")
                    || med_name_upper.contains("PENICILLIN")
                    || med_code_upper.starts_with("AMOX"));

            if direct_match || penicillin_class_match {
                alerts.push(AllergyConflictAlert {
                    allergy_uid: row.uid,
                    allergen_code: row.icd10_or_snomed_code,
                    allergen_display: display,
                    criticality: row.severity.unwrap_or_else(|| "high".to_string()),
                    matched_medication: format!("{medication_code} ({medication_name})"),
                });
            }
        }

        Ok(alerts)
    }

    pub async fn list_problem_list(
        db: &Database,
        site_uid: &str,
        patient_uid: &str,
    ) -> AppResult<Vec<serde_json::Value>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let rows: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT fhir_json
            FROM ehr_conditions
            WHERE site_uid = ?1 AND patient_uid = ?2
            ORDER BY recorded_at DESC
            "#,
        )
        .bind(site_uid)
        .bind(patient_uid)
        .fetch_all(db.pool())
        .await?;

        rows.into_iter()
            .map(|s| serde_json::from_str(&s).map_err(AppError::from))
            .collect()
    }
}

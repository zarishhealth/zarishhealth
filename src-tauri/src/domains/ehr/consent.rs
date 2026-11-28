use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirPeriod, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirConsentProvision {
    pub period: FhirPeriod,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action: Vec<FhirCodeableConcept>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirConsent {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub category: Vec<FhirCodeableConcept>,
    pub subject: FhirReference,
    pub date: String,
    pub decision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provision: Option<FhirConsentProvision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordConsentInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub scope: String,
    pub decision: String,
}

/// HL7 FHIR R5 `Consent` patient privacy directives and data-sharing scopes.
pub struct ConsentService;

impl ConsentService {
    pub async fn record_consent(
        db: &Database,
        input: RecordConsentInput,
    ) -> AppResult<FhirConsent> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        let decision = input.decision.trim().to_ascii_lowercase();
        if decision != "permit" && decision != "deny" {
            return Err(AppError::Validation(
                "FHIR R5 Consent.decision must be 'permit' or 'deny'".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        let consent_uid = mutation.next_uid(&input.country_code, "CONS").await?;
        let now = Utc::now().to_rfc3339();

        let fhir_consent = FhirConsent {
            resource_type: "Consent".to_string(),
            id: consent_uid.to_string(),
            status: "active".to_string(),
            category: vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/consentcategorycodes",
                &input.scope,
                &input.scope,
            )],
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            date: now.clone(),
            decision: decision.clone(),
            provision: Some(FhirConsentProvision {
                period: FhirPeriod {
                    start: now.clone(),
                    end: None,
                },
                action: vec![FhirCodeableConcept::from_coding(
                    "http://terminology.hl7.org/CodeSystem/consentaction",
                    "access",
                    "Access",
                )],
            }),
        };

        let fhir_val = serde_json::to_value(&fhir_consent)?;
        let fhir_str = serde_json::to_string(&fhir_consent)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_consents (
                uid, site_uid, patient_uid, scope, status, granted_at, fhir_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )
        .bind(consent_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(input.scope.trim())
        .bind(if decision == "permit" { "active" } else { "inactive" })
        .bind(&now)
        .bind(&fhir_str)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "CONSENT_RECORD",
                    resource_type: "Consent",
                    resource_id: consent_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "scope": input.scope,
                        "decision": decision,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_consent)
    }

    pub async fn check_sharing_permitted(
        db: &Database,
        patient_uid: &str,
        scope: &str,
    ) -> AppResult<bool> {
        CanonicalUid::parse(patient_uid)?;
        let status: Option<String> = sqlx::query_scalar(
            r#"
            SELECT status
            FROM ehr_consents
            WHERE patient_uid = ?1 AND scope = ?2
            ORDER BY granted_at DESC
            LIMIT 1
            "#,
        )
        .bind(patient_uid)
        .bind(scope.trim())
        .fetch_optional(db.pool())
        .await?;

        Ok(status.as_deref() == Some("active"))
    }
}

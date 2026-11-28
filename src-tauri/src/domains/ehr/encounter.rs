use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{
    FhirCodeableConcept, FhirCodeableReference, FhirPeriod, FhirReference,
};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirEncounterParticipant {
    #[serde(rename = "type", default, skip_serializing_if = "Vec::is_empty")]
    pub type_field: Vec<FhirCodeableConcept>,
    pub actor: FhirReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirEncounterReason {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub value: Vec<FhirCodeableReference>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirEncounter {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub class: Vec<FhirCodeableConcept>,
    pub subject: FhirReference,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participant: Vec<FhirEncounterParticipant>,
    pub actual_period: FhirPeriod,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reason: Vec<FhirEncounterReason>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoapNotes {
    pub subjective: String,
    pub objective: String,
    pub assessment: String,
    pub plan: String,
    pub icd10_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordEncounterInput {
    pub country_code: String,
    pub site_uid: String,
    pub patient_uid: String,
    pub visit_uid: Option<String>,
    pub practitioner_uid: String,
    pub encounter_class: String,
    pub soap_notes: SoapNotes,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct EncounterRecord {
    pub uid: String,
    pub site_uid: String,
    pub patient_uid: String,
    pub visit_uid: Option<String>,
    pub practitioner_uid: String,
    pub status: String,
    pub encounter_class: String,
    pub soap_notes_json: String,
    pub fhir_json: String,
    pub occurred_at: String,
}

/// HL7 FHIR R5 `Encounter` clinical consultations, SOAP notes, and provider attribution.
pub struct EncounterService;

impl EncounterService {
    pub async fn record_completed(
        db: &Database,
        input: RecordEncounterInput,
    ) -> AppResult<FhirEncounter> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        CanonicalUid::parse(&input.practitioner_uid)?;
        if let Some(ref v_uid) = input.visit_uid {
            CanonicalUid::parse(v_uid)?;
        }

        let mut mutation = db.begin_atomic().await?;
        let encounter_uid = mutation.next_uid(&input.country_code, "ENC").await?;
        let clock = mutation.lamport_clock();
        let now = Utc::now().to_rfc3339();

        let reason_concepts = input
            .soap_notes
            .icd10_codes
            .iter()
            .map(|code| FhirCodeableReference {
                concept: Some(FhirCodeableConcept::from_coding(
                    "http://hl7.org/fhir/sid/icd-10",
                    code,
                    &input.soap_notes.assessment,
                )),
                reference: None,
            })
            .collect();

        let fhir_encounter = FhirEncounter {
            resource_type: "Encounter".to_string(),
            id: encounter_uid.to_string(),
            status: "completed".to_string(),
            class: vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/v3-ActCode",
                &input.encounter_class,
                &input.encounter_class,
            )],
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            participant: vec![FhirEncounterParticipant {
                type_field: vec![FhirCodeableConcept::from_coding(
                    "http://terminology.hl7.org/CodeSystem/v3-ParticipationType",
                    "PPRF",
                    "primary performer",
                )],
                actor: FhirReference::new("Practitioner", &input.practitioner_uid, None),
            }],
            actual_period: FhirPeriod {
                start: now.clone(),
                end: Some(now.clone()),
            },
            reason: vec![FhirEncounterReason {
                value: reason_concepts,
            }],
        };

        let soap_str = serde_json::to_string(&input.soap_notes)?;
        let fhir_val = serde_json::to_value(&fhir_encounter)?;
        let fhir_str = serde_json::to_string(&fhir_encounter)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_encounters (
                uid, site_uid, patient_uid, visit_uid, practitioner_uid,
                status, encounter_class, soap_notes_json, fhir_json, occurred_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, 'completed', ?6, ?7, ?8, ?9)
            "#,
        )
        .bind(encounter_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.visit_uid)
        .bind(&input.practitioner_uid)
        .bind(&input.encounter_class)
        .bind(&soap_str)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.practitioner_uid,
                    domain: DomainKind::Ehr,
                    action: "ENCOUNTER_COMPLETE",
                    resource_type: "Encounter",
                    resource_id: encounter_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "patient_uid": input.patient_uid,
                        "icd10_codes": input.soap_notes.icd10_codes,
                    }),
                },
                Some(DomainEvent::EncounterCompleted {
                    encounter_uid: encounter_uid.to_string(),
                    patient_uid: input.patient_uid,
                    site_uid: input.site_uid,
                    practitioner_uid: input.practitioner_uid,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_encounter)
    }

    pub async fn list_by_patient(
        db: &Database,
        site_uid: &str,
        patient_uid: &str,
    ) -> AppResult<Vec<EncounterRecord>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, patient_uid, visit_uid, practitioner_uid,
                   status, encounter_class, soap_notes_json, fhir_json, occurred_at
            FROM ehr_encounters
            WHERE site_uid = ?1 AND patient_uid = ?2
            ORDER BY occurred_at DESC
            "#,
        )
        .bind(site_uid)
        .bind(patient_uid)
        .fetch_all(db.pool())
        .await?;

        Ok(rows)
    }

    pub async fn get_by_uid(db: &Database, encounter_uid: &str) -> AppResult<FhirEncounter> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT fhir_json FROM ehr_encounters WHERE uid = ?1")
                .bind(encounter_uid)
                .fetch_optional(db.pool())
                .await?;
        let str_val = raw.ok_or_else(|| {
            AppError::NotFound(format!("encounter '{encounter_uid}' not found"))
        })?;
        Ok(serde_json::from_str(&str_val)?)
    }
}

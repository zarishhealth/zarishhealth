use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirAnnotation, FhirCodeableConcept, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirImagingStudy {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub subject: FhirReference,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<FhirReference>,
    pub started: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modality: Vec<FhirCodeableConcept>,
    pub number_of_series: i32,
    pub number_of_instances: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub study_instance_uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_instance_uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sop_instance_uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_site_snomed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dicomweb_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note: Vec<FhirAnnotation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordImagingStudyInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub encounter_uid: Option<String>,
    pub modality: String,
    pub attachment_uid: Option<String>,
    pub findings_summary: String,
    #[serde(default)]
    pub study_instance_uid: Option<String>,
    #[serde(default)]
    pub series_instance_uid: Option<String>,
    #[serde(default)]
    pub sop_instance_uid: Option<String>,
    #[serde(default)]
    pub body_site_snomed: Option<String>,
    #[serde(default)]
    pub dicomweb_endpoint: Option<String>,
}

/// HL7 FHIR R5 `ImagingStudy` radiology requisitions, DICOM/DICOMweb metadata,
/// and `zh_core::platform::files` attachment linking.
pub struct ImagingService;

impl ImagingService {
    pub async fn record_study(
        db: &Database,
        input: RecordImagingStudyInput,
    ) -> AppResult<FhirImagingStudy> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        if let Some(ref enc_uid) = input.encounter_uid {
            CanonicalUid::parse(enc_uid)?;
        }

        if let Some(ref att_uid) = input.attachment_uid {
            CanonicalUid::parse(att_uid)?;
            let exists: Option<String> = sqlx::query_scalar(
                "SELECT uid FROM attachments WHERE uid = ?1 AND site_uid = ?2",
            )
            .bind(att_uid)
            .bind(&input.site_uid)
            .fetch_optional(db.pool())
            .await?;

            if exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "linked attachment '{att_uid}' not found at site '{}'",
                    input.site_uid
                )));
            }
        }

        let mut mutation = db.begin_atomic().await?;
        let img_uid = mutation.next_uid(&input.country_code, "IMG").await?;
        let now = Utc::now().to_rfc3339();

        let notes = input
            .attachment_uid
            .as_ref()
            .map(|uid| {
                vec![FhirAnnotation {
                    text: format!("DocumentReference/{uid}"),
                    time: Some(now.clone()),
                }]
            })
            .unwrap_or_default();

        let fhir_img = FhirImagingStudy {
            resource_type: "ImagingStudy".to_string(),
            id: img_uid.to_string(),
            status: "available".to_string(),
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            encounter: input
                .encounter_uid
                .as_deref()
                .map(|e| FhirReference::new("Encounter", e, None)),
            started: now.clone(),
            modality: vec![FhirCodeableConcept::from_coding(
                "http://dicom.nema.org/resources/ontology/DCM",
                input.modality.trim(),
                input.modality.trim(),
            )],
            number_of_series: 1,
            number_of_instances: if input.attachment_uid.is_some() || input.sop_instance_uid.is_some() {
                1
            } else {
                0
            },
            description: Some(input.findings_summary.clone()),
            study_instance_uid: input.study_instance_uid.clone(),
            series_instance_uid: input.series_instance_uid.clone(),
            sop_instance_uid: input.sop_instance_uid.clone(),
            body_site_snomed: input.body_site_snomed.clone(),
            dicomweb_endpoint: input.dicomweb_endpoint.clone(),
            note: notes,
        };

        let fhir_val = serde_json::to_value(&fhir_img)?;
        let fhir_str = serde_json::to_string(&fhir_img)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_imaging_studies (
                uid, site_uid, patient_uid, encounter_uid, modality,
                attachment_uid, findings_summary, fhir_json, performed_at,
                study_instance_uid, series_instance_uid, sop_instance_uid,
                body_site_snomed, dicomweb_endpoint
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            "#,
        )
        .bind(img_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.encounter_uid)
        .bind(input.modality.trim())
        .bind(&input.attachment_uid)
        .bind(&input.findings_summary)
        .bind(&fhir_str)
        .bind(&now)
        .bind(&input.study_instance_uid)
        .bind(&input.series_instance_uid)
        .bind(&input.sop_instance_uid)
        .bind(&input.body_site_snomed)
        .bind(&input.dicomweb_endpoint)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "IMAGING_STUDY_RECORD",
                    resource_type: "ImagingStudy",
                    resource_id: img_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "modality": input.modality,
                        "attachment_uid": input.attachment_uid,
                        "study_instance_uid": input.study_instance_uid,
                        "body_site_snomed": input.body_site_snomed,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_img)
    }

    pub async fn list_by_patient(
        db: &Database,
        site_uid: &str,
        patient_uid: &str,
    ) -> AppResult<Vec<FhirImagingStudy>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let rows: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT fhir_json
            FROM ehr_imaging_studies
            WHERE site_uid = ?1 AND patient_uid = ?2
            ORDER BY performed_at DESC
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

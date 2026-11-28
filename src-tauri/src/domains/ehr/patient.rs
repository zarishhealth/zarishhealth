use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{compute_phonetic_key, Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{
    FhirContactPoint, FhirHumanName, FhirIdentifier, FhirMeta, FhirReference,
};
use crate::domains::platform::audit::AuditService;
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirPatient {
    pub resource_type: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<FhirMeta>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifier: Vec<FhirIdentifier>,
    pub active: bool,
    pub name: Vec<FhirHumanName>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub telecom: Vec<FhirContactPoint>,
    pub gender: String,
    pub birth_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managing_organization: Option<FhirReference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterPatientRequest {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub national_or_camp_id: Option<String>,
    pub given_name: String,
    pub family_name: String,
    pub gender: String,
    pub birth_date: String,
    pub phone: Option<String>,
    pub biometric_hash: Option<String>,
    pub allow_possible_duplicate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateMatch {
    pub patient_uid: String,
    pub match_reason: String,
    pub confidence_score: f64,
    pub patient: FhirPatient,
}

#[derive(Debug, sqlx::FromRow)]
struct PatientRow {
    uid: String,
    national_or_camp_id: Option<String>,
    phonetic_key: String,
    birth_date: String,
    biometric_hash: Option<String>,
    fhir_json: String,
}

/// Manages HL7 FHIR R5 `Patient` registration, biometric linking, and fuzzy phonetic deduplication.
pub struct PatientService;

impl PatientService {
    /// Detects potential duplicate patients by biometric hash, national/camp ID,
    /// or phonetic name + birth date match.
    pub async fn find_potential_duplicates(
        db: &Database,
        site_uid: &str,
        national_or_camp_id: Option<&str>,
        given_name: &str,
        family_name: &str,
        birth_date: &str,
        biometric_hash: Option<&str>,
    ) -> AppResult<Vec<DuplicateMatch>> {
        CanonicalUid::parse(site_uid)?;
        let phonetic_key = compute_phonetic_key(given_name, family_name);

        let candidates: Vec<PatientRow> = sqlx::query_as(
            r#"
            SELECT uid, national_or_camp_id, phonetic_key, birth_date, biometric_hash, fhir_json
            FROM ehr_patients
            WHERE site_uid = ?1
              AND (
                  (?2 IS NOT NULL AND biometric_hash = ?2)
                  OR (?3 IS NOT NULL AND national_or_camp_id = ?3)
                  OR (phonetic_key = ?4 AND birth_date = ?5)
              )
            LIMIT 25
            "#,
        )
        .bind(site_uid)
        .bind(biometric_hash)
        .bind(national_or_camp_id)
        .bind(&phonetic_key)
        .bind(birth_date)
        .fetch_all(db.pool())
        .await?;

        let mut matches = Vec::with_capacity(candidates.len());
        for row in candidates {
            let patient: FhirPatient = serde_json::from_str(&row.fhir_json)?;
            let (reason, score) = if biometric_hash.is_some()
                && row.biometric_hash.as_deref() == biometric_hash
            {
                ("BIOMETRIC_EXACT".to_string(), 1.0)
            } else if national_or_camp_id.is_some()
                && row.national_or_camp_id.as_deref() == national_or_camp_id
            {
                ("IDENTIFIER_EXACT".to_string(), 0.98)
            } else if row.phonetic_key == phonetic_key && row.birth_date == birth_date {
                ("PHONETIC_DOB_FUZZY".to_string(), 0.85)
            } else {
                ("CANDIDATE".to_string(), 0.60)
            };

            matches.push(DuplicateMatch {
                patient_uid: row.uid,
                match_reason: reason,
                confidence_score: score,
                patient,
            });
        }

        matches.sort_by(|a, b| {
            b.confidence_score
                .partial_cmp(&a.confidence_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(matches)
    }

    pub async fn register(
        db: &Database,
        req: RegisterPatientRequest,
    ) -> AppResult<FhirPatient> {
        CanonicalUid::parse(&req.site_uid)?;
        if req.given_name.trim().is_empty() || req.family_name.trim().is_empty() {
            return Err(AppError::Validation(
                "patient given_name and family_name are required".to_string(),
            ));
        }

        let duplicates = Self::find_potential_duplicates(
            db,
            &req.site_uid,
            req.national_or_camp_id.as_deref(),
            &req.given_name,
            &req.family_name,
            &req.birth_date,
            req.biometric_hash.as_deref(),
        )
        .await?;

        if let Some(exact) = duplicates.iter().find(|d| d.confidence_score >= 0.98) {
            return Err(AppError::Conflict(format!(
                "duplicate patient detected ({}) matching existing UID '{}'",
                exact.match_reason, exact.patient_uid
            )));
        }

        if !req.allow_possible_duplicate && !duplicates.is_empty() {
            return Err(AppError::Conflict(format!(
                "possible phonetic duplicate detected matching existing UID '{}'",
                duplicates[0].patient_uid
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        let patient_uid = mutation.next_uid(&req.country_code, "PAT").await?;
        let clock = mutation.lamport_clock();
        let phonetic_key = compute_phonetic_key(&req.given_name, &req.family_name);

        let mut identifiers = vec![FhirIdentifier {
            use_field: Some("official".to_string()),
            system: Some("https://zarishhealth.org/uid".to_string()),
            value: patient_uid.to_string(),
        }];
        if let Some(ref camp_id) = req.national_or_camp_id {
            if !camp_id.trim().is_empty() {
                identifiers.push(FhirIdentifier {
                    use_field: Some("secondary".to_string()),
                    system: Some("https://zarishhealth.org/national-or-camp-id".to_string()),
                    value: camp_id.trim().to_string(),
                });
            }
        }

        let mut telecom = Vec::new();
        if let Some(ref phone) = req.phone {
            if !phone.trim().is_empty() {
                telecom.push(FhirContactPoint {
                    system: "phone".to_string(),
                    value: phone.trim().to_string(),
                    use_field: Some("mobile".to_string()),
                });
            }
        }

        let full_name = format!("{} {}", req.given_name.trim(), req.family_name.trim());
        let fhir_patient = FhirPatient {
            resource_type: "Patient".to_string(),
            id: patient_uid.to_string(),
            meta: Some(FhirMeta {
                version_id: Some(clock.to_string()),
                last_updated: Some(Utc::now().to_rfc3339()),
                profile: vec!["http://hl7.org/fhir/StructureDefinition/Patient".to_string()],
            }),
            identifier: identifiers,
            active: true,
            name: vec![FhirHumanName {
                use_field: Some("official".to_string()),
                family: req.family_name.trim().to_string(),
                given: vec![req.given_name.trim().to_string()],
                text: Some(full_name.clone()),
            }],
            telecom,
            gender: req.gender.trim().to_ascii_lowercase(),
            birth_date: req.birth_date.trim().to_string(),
            managing_organization: Some(FhirReference::new(
                "Organization",
                &req.site_uid,
                None,
            )),
        };

        let fhir_json_value = serde_json::to_value(&fhir_patient)?;
        let fhir_json_str = serde_json::to_string(&fhir_patient)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_patients (
                uid, site_uid, national_or_camp_id, given_name, family_name,
                phonetic_key, gender, birth_date, phone, biometric_hash,
                fhir_json, lamport_clock
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
        )
        .bind(patient_uid.as_str())
        .bind(&req.site_uid)
        .bind(req.national_or_camp_id.as_deref())
        .bind(req.given_name.trim())
        .bind(req.family_name.trim())
        .bind(&phonetic_key)
        .bind(fhir_patient.gender.as_str())
        .bind(fhir_patient.birth_date.as_str())
        .bind(req.phone.as_deref())
        .bind(req.biometric_hash.as_deref())
        .bind(&fhir_json_str)
        .bind(clock)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &req.site_uid,
                    actor_uid: &req.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "PATIENT_REGISTER",
                    resource_type: "Patient",
                    resource_id: patient_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_json_value,
                    audit_details_json: &serde_json::json!({
                        "full_name": full_name,
                        "birth_date": req.birth_date,
                    }),
                },
                Some(DomainEvent::PatientRegistered {
                    patient_uid: patient_uid.to_string(),
                    site_uid: req.site_uid,
                    full_name,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_patient)
    }

    pub async fn get_by_uid(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        patient_uid: &str,
    ) -> AppResult<FhirPatient> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let fhir_str: Option<String> = sqlx::query_scalar(
            "SELECT fhir_json FROM ehr_patients WHERE uid = ?1 AND site_uid = ?2",
        )
        .bind(patient_uid)
        .bind(site_uid)
        .fetch_optional(db.pool())
        .await?;

        let raw = fhir_str.ok_or_else(|| {
            AppError::NotFound(format!("patient '{patient_uid}' not found at site '{site_uid}'"))
        })?;

        AuditService::log_phi_access(
            db,
            site_uid,
            actor_uid,
            "PHI_PATIENT_READ",
            "Patient",
            patient_uid,
            serde_json::json!({ "patient_uid": patient_uid }),
        )
        .await?;

        Ok(serde_json::from_str(&raw)?)
    }

    pub async fn search(
        db: &Database,
        site_uid: &str,
        query: &str,
        limit: i64,
    ) -> AppResult<Vec<FhirPatient>> {
        CanonicalUid::parse(site_uid)?;
        let like_q = format!("%{}%", query.trim());
        let phonetic_q = format!("%{}%", compute_phonetic_key(query, ""));
        let capped = limit.clamp(1, 100);

        let rows: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT fhir_json
            FROM ehr_patients
            WHERE site_uid = ?1
              AND (
                  uid LIKE ?2
                  OR COALESCE(national_or_camp_id, '') LIKE ?2
                  OR given_name LIKE ?2
                  OR family_name LIKE ?2
                  OR phonetic_key LIKE ?3
              )
            ORDER BY updated_at DESC
            LIMIT ?4
            "#,
        )
        .bind(site_uid)
        .bind(&like_q)
        .bind(&phonetic_q)
        .bind(capped)
        .fetch_all(db.pool())
        .await?;

        rows.into_iter()
            .map(|r| serde_json::from_str(&r).map_err(AppError::from))
            .collect()
    }
}

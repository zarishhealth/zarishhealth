use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirPeriod, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CareProgramKind {
    Hiv,
    Tb,
    Mnch,
    Ncd,
    Cmam,
}

impl CareProgramKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hiv => "HIV",
            Self::Tb => "TB",
            Self::Mnch => "MNCH",
            Self::Ncd => "NCD",
            Self::Cmam => "CMAM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirEpisodeOfCare {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    #[serde(rename = "type")]
    pub program_type: Vec<FhirCodeableConcept>,
    pub patient: FhirReference,
    pub managing_organization: FhirReference,
    pub period: FhirPeriod,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirCarePlan {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub intent: String,
    pub title: String,
    pub subject: FhirReference,
    pub period: FhirPeriod,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supporting_info: Vec<FhirReference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrollCareProgramInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub program_kind: CareProgramKind,
    pub care_plan_title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramEnrollment {
    pub episode_of_care: FhirEpisodeOfCare,
    pub care_plan: FhirCarePlan,
}

/// HL7 FHIR R5 `EpisodeOfCare` & `CarePlan` longitudinal cohorts (HIV, TB, MNCH, NCD, CMAM).
pub struct ProgramService;

impl ProgramService {
    pub async fn enroll_patient(
        db: &Database,
        input: EnrollCareProgramInput,
    ) -> AppResult<ProgramEnrollment> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let episode_uid = mutation.next_uid(&input.country_code, "CARE").await?;
        let plan_uid = mutation.next_uid(&input.country_code, "PLAN").await?;
        let now = Utc::now().to_rfc3339();

        let episode = FhirEpisodeOfCare {
            resource_type: "EpisodeOfCare".to_string(),
            id: episode_uid.to_string(),
            status: "active".to_string(),
            program_type: vec![FhirCodeableConcept::from_coding(
                "https://zarishhealth.org/programs",
                input.program_kind.as_str(),
                input.program_kind.as_str(),
            )],
            patient: FhirReference::new("Patient", &input.patient_uid, None),
            managing_organization: FhirReference::new("Organization", &input.site_uid, None),
            period: FhirPeriod {
                start: now.clone(),
                end: None,
            },
        };

        let care_plan = FhirCarePlan {
            resource_type: "CarePlan".to_string(),
            id: plan_uid.to_string(),
            status: "active".to_string(),
            intent: "plan".to_string(),
            title: input.care_plan_title.clone(),
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            period: FhirPeriod {
                start: now.clone(),
                end: None,
            },
            supporting_info: vec![FhirReference::new(
                "EpisodeOfCare",
                episode_uid.as_str(),
                None,
            )],
        };

        let bundle = ProgramEnrollment {
            episode_of_care: episode.clone(),
            care_plan: care_plan.clone(),
        };
        let fhir_val = serde_json::to_value(&bundle)?;
        let fhir_str = serde_json::to_string(&bundle)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_care_programs (
                uid, site_uid, patient_uid, program_code, status, enrolled_at, fhir_json
            ) VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6)
            "#,
        )
        .bind(episode_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(input.program_kind.as_str())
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
                    action: "CARE_PROGRAM_ENROLL",
                    resource_type: "EpisodeOfCare",
                    resource_id: episode_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "program_code": input.program_kind.as_str(),
                        "patient_uid": input.patient_uid,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(bundle)
    }

    pub async fn list_active_cohorts(
        db: &Database,
        site_uid: &str,
        program_kind: Option<CareProgramKind>,
    ) -> AppResult<Vec<ProgramEnrollment>> {
        CanonicalUid::parse(site_uid)?;

        let rows: Vec<String> = match program_kind {
            Some(kind) => {
                sqlx::query_scalar(
                    r#"
                    SELECT fhir_json
                    FROM ehr_care_programs
                    WHERE site_uid = ?1 AND program_code = ?2 AND status = 'active'
                    ORDER BY enrolled_at DESC
                    "#,
                )
                .bind(site_uid)
                .bind(kind.as_str())
                .fetch_all(db.pool())
                .await?
            }
            None => {
                sqlx::query_scalar(
                    r#"
                    SELECT fhir_json
                    FROM ehr_care_programs
                    WHERE site_uid = ?1 AND status = 'active'
                    ORDER BY enrolled_at DESC
                    "#,
                )
                .bind(site_uid)
                .fetch_all(db.pool())
                .await?
            }
        };

        rows.into_iter()
            .map(|s| serde_json::from_str(&s).map_err(AppError::from))
            .collect()
    }
}

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirCoding, FhirPeriod, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TriageAcuity {
    Red,
    Yellow,
    Green,
}

impl TriageAcuity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Red => "RED",
            Self::Yellow => "YELLOW",
            Self::Green => "GREEN",
        }
    }

    pub fn priority_score(self) -> i32 {
        match self {
            Self::Red => 100,
            Self::Yellow => 50,
            Self::Green => 10,
        }
    }

    pub fn fhir_class_code(self) -> &'static str {
        match self {
            Self::Red => "EMER",
            Self::Yellow | Self::Green => "AMB",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QueueStatus {
    Waiting,
    InTriage,
    InConsultation,
    Completed,
    Cancelled,
}

impl QueueStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "WAITING",
            Self::InTriage => "IN_TRIAGE",
            Self::InConsultation => "IN_CONSULTATION",
            Self::Completed => "COMPLETED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirVisit {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub class: Vec<FhirCodeableConcept>,
    pub priority: FhirCodeableConcept,
    pub subject: FhirReference,
    pub actual_period: FhirPeriod,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckInVisitInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub triage_acuity: TriageAcuity,
    pub chief_complaint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct VisitQueueItem {
    pub uid: String,
    pub site_uid: String,
    pub patient_uid: String,
    pub triage_acuity: String,
    pub queue_status: String,
    pub chief_complaint: String,
    pub checked_in_at: String,
    pub completed_at: Option<String>,
    pub fhir_json: String,
}

/// Facility check-in, triage acuity prioritization, and waiting-room queue management.
pub struct VisitService;

impl VisitService {
    pub async fn check_in(db: &Database, input: CheckInVisitInput) -> AppResult<VisitQueueItem> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let visit_uid = mutation.next_uid(&input.country_code, "VIS").await?;
        let now = Utc::now().to_rfc3339();

        let fhir_visit = FhirVisit {
            resource_type: "Encounter".to_string(),
            id: visit_uid.to_string(),
            status: "planned".to_string(),
            class: vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/v3-ActCode",
                input.triage_acuity.fhir_class_code(),
                input.triage_acuity.as_str(),
            )],
            priority: FhirCodeableConcept {
                coding: vec![FhirCoding {
                    system: Some("https://zarishhealth.org/triage-acuity".to_string()),
                    code: input.triage_acuity.as_str().to_string(),
                    display: Some(format!("Priority {}", input.triage_acuity.priority_score())),
                }],
                text: Some(input.chief_complaint.clone()),
            },
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            actual_period: FhirPeriod {
                start: now.clone(),
                end: None,
            },
        };

        let fhir_val = serde_json::to_value(&fhir_visit)?;
        let fhir_str = serde_json::to_string(&fhir_visit)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_visits (
                uid, site_uid, patient_uid, triage_acuity, queue_status,
                chief_complaint, checked_in_at, fhir_json
            ) VALUES (?1, ?2, ?3, ?4, 'WAITING', ?5, ?6, ?7)
            "#,
        )
        .bind(visit_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(input.triage_acuity.as_str())
        .bind(input.chief_complaint.trim())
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
                    action: "VISIT_CHECK_IN",
                    resource_type: "Encounter",
                    resource_id: visit_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "patient_uid": input.patient_uid,
                        "triage_acuity": input.triage_acuity.as_str(),
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, visit_uid.as_str()).await
    }

    /// Returns active clinic waiting queue ordered by triage acuity (`RED > YELLOW > GREEN`) then arrival time.
    pub async fn get_waiting_queue(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<VisitQueueItem>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, patient_uid, triage_acuity, queue_status,
                   chief_complaint, checked_in_at, completed_at, fhir_json
            FROM ehr_visits
            WHERE site_uid = ?1 AND queue_status IN ('WAITING', 'IN_TRIAGE', 'IN_CONSULTATION')
            ORDER BY
                CASE triage_acuity
                    WHEN 'RED' THEN 1
                    WHEN 'YELLOW' THEN 2
                    ELSE 3
                END ASC,
                checked_in_at ASC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    pub async fn advance_status(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        visit_uid: &str,
        next_status: QueueStatus,
    ) -> AppResult<VisitQueueItem> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(visit_uid)?;

        let existing = Self::get_by_uid(db, visit_uid).await?;
        if existing.site_uid != site_uid {
            return Err(AppError::Forbidden(
                "cannot update visit belonging to another site".to_string(),
            ));
        }

        let mut fhir_visit: FhirVisit = serde_json::from_str(&existing.fhir_json)?;
        fhir_visit.status = match next_status {
            QueueStatus::Waiting => "planned",
            QueueStatus::InTriage | QueueStatus::InConsultation => "in-progress",
            QueueStatus::Completed => "completed",
            QueueStatus::Cancelled => "cancelled",
        }
        .to_string();

        let completed_at = if matches!(next_status, QueueStatus::Completed | QueueStatus::Cancelled) {
            let now = Utc::now().to_rfc3339();
            fhir_visit.actual_period.end = Some(now.clone());
            Some(now)
        } else {
            None
        };

        let fhir_val = serde_json::to_value(&fhir_visit)?;
        let fhir_str = serde_json::to_string(&fhir_visit)?;

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            UPDATE ehr_visits
            SET queue_status = ?1,
                completed_at = COALESCE(?2, completed_at),
                fhir_json = ?3
            WHERE uid = ?4 AND site_uid = ?5
            "#,
        )
        .bind(next_status.as_str())
        .bind(&completed_at)
        .bind(&fhir_str)
        .bind(visit_uid)
        .bind(site_uid)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Ehr,
                    action: "VISIT_STATUS_UPDATE",
                    resource_type: "Encounter",
                    resource_id: visit_uid,
                    operation: SyncOperation::Update,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "queue_status": next_status.as_str(),
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, visit_uid).await
    }

    pub async fn get_by_uid(db: &Database, visit_uid: &str) -> AppResult<VisitQueueItem> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, patient_uid, triage_acuity, queue_status,
                   chief_complaint, checked_in_at, completed_at, fhir_json
            FROM ehr_visits
            WHERE uid = ?1
            "#,
        )
        .bind(visit_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("visit '{visit_uid}' not found")))
    }
}

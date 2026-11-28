use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::AppResult;
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct RapidAssessment {
    pub uid: String,
    pub site_uid: String,
    pub form_id: String,
    pub household_uid: Option<String>,
    pub assessor_uid: String,
    pub answers_json: String,
    pub vulnerability_score: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub submitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitAssessmentInput {
    pub country_code: String,
    pub site_uid: String,
    pub form_id: String,
    pub household_uid: Option<String>,
    pub assessor_uid: String,
    pub answers: serde_json::Value,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// Geo-tagged rapid needs assessments and JSON-schema household survey ingestion.
pub struct AssessmentService;

impl AssessmentService {
    /// Evaluates the vulnerability score from `household-assessment.json` survey answers.
    pub fn score_household_survey(answers: &serde_json::Value) -> i64 {
        let mut score = 0_i64;
        if let Some(head) = answers.get("head_of_household_gender").and_then(|v| v.as_str()) {
            match head {
                "CHILD_HEADED" => score += 4,
                "FEMALE" | "ELDERLY_60_PLUS" => score += 2,
                _ => {}
            }
        }
        if let Some(shelter) = answers.get("shelter_damage_severity").and_then(|v| v.as_str()) {
            match shelter {
                "DESTROYED" => score += 4,
                "MAJOR_DAMAGE" => score += 2,
                _ => {}
            }
        }
        if answers.get("primary_water_source").and_then(|v| v.as_str())
            == Some("SURFACE_UNPROTECTED")
        {
            score += 3;
        }
        if answers
            .get("food_consumption_meals_yesterday")
            .and_then(|v| v.as_i64())
            .is_some_and(|m| m <= 1)
        {
            score += 3;
        }
        if answers
            .get("pregnant_or_lactating_present")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            score += 2;
        }
        if answers
            .get("unvaccinated_children_present")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            score += 2;
        }
        if answers
            .get("acute_watery_diarrhea_cases")
            .and_then(|v| v.as_i64())
            .is_some_and(|c| c > 0)
        {
            score += 2;
        }
        score.clamp(0, 20)
    }

    pub async fn submit_assessment(
        db: &Database,
        input: SubmitAssessmentInput,
    ) -> AppResult<RapidAssessment> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.assessor_uid)?;
        if let Some(ref hh) = input.household_uid {
            CanonicalUid::parse(hh)?;
        }

        let score = Self::score_household_survey(&input.answers);
        let answers_str = serde_json::to_string(&input.answers)?;
        let now = Utc::now().to_rfc3339();

        let mut mutation = db.begin_atomic().await?;
        let asmt_uid = mutation.next_uid(&input.country_code, "ASMT").await?;

        sqlx::query(
            r#"
            INSERT INTO ngo_assessments (
                uid, site_uid, form_id, household_uid, assessor_uid,
                answers_json, vulnerability_score, latitude, longitude, submitted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
        )
        .bind(asmt_uid.as_str())
        .bind(&input.site_uid)
        .bind(input.form_id.trim())
        .bind(&input.household_uid)
        .bind(&input.assessor_uid)
        .bind(&answers_str)
        .bind(score)
        .bind(input.latitude)
        .bind(input.longitude)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let assessment = RapidAssessment {
            uid: asmt_uid.to_string(),
            site_uid: input.site_uid.clone(),
            form_id: input.form_id.trim().to_string(),
            household_uid: input.household_uid,
            assessor_uid: input.assessor_uid.clone(),
            answers_json: answers_str,
            vulnerability_score: score,
            latitude: input.latitude,
            longitude: input.longitude,
            submitted_at: now,
        };

        let payload = serde_json::to_value(&assessment)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.assessor_uid,
                    domain: DomainKind::Ngo,
                    action: "RAPID_ASSESSMENT_SUBMIT",
                    resource_type: "QuestionnaireResponse",
                    resource_id: &assessment.uid,
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &serde_json::json!({
                        "form_id": assessment.form_id,
                        "vulnerability_score": score,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(assessment)
    }

    pub async fn list_site_assessments(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<RapidAssessment>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, form_id, household_uid, assessor_uid,
                   answers_json, vulnerability_score, latitude, longitude, submitted_at
            FROM ngo_assessments
            WHERE site_uid = ?1
            ORDER BY submitted_at DESC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::error::AppResult;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct MealIndicator {
    pub uid: String,
    pub project_uid: String,
    pub site_uid: String,
    pub indicator_code: String,
    pub indicator_name: String,
    pub target_value: f64,
    pub actual_value: f64,
    pub period_label: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MealKpiSnapshot {
    pub project_uid: String,
    pub site_uid: String,
    pub period_label: String,
    pub outpatient_encounters: i64,
    pub immunizations_administered: i64,
    pub care_program_enrollments: i64,
    pub beneficiaries_enrolled: i64,
    pub chw_outreach_visits: i64,
    pub chw_clinical_referrals: i64,
    pub household_assessments: i64,
    pub indicators: Vec<MealIndicator>,
}

/// Real-time MEAL KPI aggregation engine mapping clinical and humanitarian metrics to donor logframes.
pub struct MealService;

impl MealService {
    /// Aggregates live EHR + NGO indicators from `zarish.db` into donor logframe rows.
    pub async fn aggregate_site_kpis(
        db: &Database,
        country_code: &str,
        project_uid: &str,
        site_uid: &str,
        period_label: &str,
    ) -> AppResult<MealKpiSnapshot> {
        CanonicalUid::parse(project_uid)?;
        CanonicalUid::parse(site_uid)?;

        let outpatient_encounters: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_encounters WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let immunizations_administered: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_immunizations WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let care_program_enrollments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_care_programs WHERE site_uid = ?1 AND status = 'active'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let beneficiaries_enrolled: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ngo_beneficiaries WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let chw_outreach_visits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ngo_outreach_visits WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let chw_clinical_referrals: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ngo_outreach_visits WHERE site_uid = ?1 AND referred_to_site_uid IS NOT NULL",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let household_assessments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ngo_assessments WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let definitions = [
            ("IND-OPD-VISITS", "Total Clinical Consultations", 500.0, outpatient_encounters as f64),
            ("IND-EPI-DOSES", "Routine EPI Vaccine Doses Administered", 250.0, immunizations_administered as f64),
            ("IND-PROGRAM-ENROLLED", "Active Longitudinal Care Program Enrollees", 100.0, care_program_enrollments as f64),
            ("IND-CHW-REFERRALS", "Community-to-Clinic Electronic Referrals", 75.0, chw_clinical_referrals as f64),
            ("IND-HH-ASSESSED", "Rapid Household Vulnerability Assessments", 150.0, household_assessments as f64),
        ];

        let mut indicators = Vec::with_capacity(definitions.len());
        let mut tx = db.pool().begin().await?;

        for (code, name, target, actual) in definitions {
            let uid = CanonicalUid::deterministic(
                country_code,
                "MEAL",
                &format!("{project_uid}:{site_uid}:{period_label}:{code}"),
            )?;

            sqlx::query(
                r#"
                INSERT INTO ngo_meal_indicators (
                    uid, project_uid, site_uid, indicator_code, indicator_name,
                    target_value, actual_value, period_label
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ON CONFLICT(uid) DO UPDATE SET
                    actual_value = excluded.actual_value,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                "#,
            )
            .bind(uid.as_str())
            .bind(project_uid)
            .bind(site_uid)
            .bind(code)
            .bind(name)
            .bind(target)
            .bind(actual)
            .bind(period_label)
            .execute(&mut *tx)
            .await?;

            let row: MealIndicator = sqlx::query_as(
                r#"
                SELECT uid, project_uid, site_uid, indicator_code, indicator_name,
                       target_value, actual_value, period_label, updated_at
                FROM ngo_meal_indicators
                WHERE uid = ?1
                "#,
            )
            .bind(uid.as_str())
            .fetch_one(&mut *tx)
            .await?;
            indicators.push(row);
        }

        tx.commit().await?;

        Ok(MealKpiSnapshot {
            project_uid: project_uid.to_string(),
            site_uid: site_uid.to_string(),
            period_label: period_label.to_string(),
            outpatient_encounters,
            immunizations_administered,
            care_program_enrollments,
            beneficiaries_enrolled,
            chw_outreach_visits,
            chw_clinical_referrals,
            household_assessments,
            indicators,
        })
    }
}

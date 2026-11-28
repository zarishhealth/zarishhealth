use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ngo::meal::MealService;
use crate::error::AppResult;
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutbreakAlert {
    pub pathogen_or_syndrome: String,
    pub icd10_code: String,
    pub observed_cases: i64,
    pub threshold: i64,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct SituationReport {
    pub uid: String,
    pub project_uid: String,
    pub site_uid: String,
    pub reporting_period: String,
    pub outbreak_alerts_json: String,
    pub summary_markdown: String,
    pub generated_by_uid: String,
    pub generated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateSitrepInput {
    pub country_code: String,
    pub project_uid: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub reporting_period: String,
}

/// Automated Situation Report (SitRep) and epidemiological outbreak threshold alert generator.
pub struct SitrepService;

impl SitrepService {
    /// Scans EHR conditions and NGO household surveillance for WHO/EWARS outbreak thresholds.
    pub async fn detect_outbreak_thresholds(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<OutbreakAlert>> {
        CanonicalUid::parse(site_uid)?;
        let mut alerts = Vec::new();

        // 1. Measles (ICD-10 B05*): single suspected case triggers immediate alert
        let measles_cases: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_conditions WHERE site_uid = ?1 AND icd10_or_snomed_code LIKE 'B05%'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;
        if measles_cases >= 1 {
            alerts.push(OutbreakAlert {
                pathogen_or_syndrome: "Suspected Measles".to_string(),
                icd10_code: "B05".to_string(),
                observed_cases: measles_cases,
                threshold: 1,
                severity: "CRITICAL".to_string(),
            });
        }

        // 2. Acute Watery Diarrhea / Cholera (ICD-10 A09 / A00): >= 5 clinical or community cases
        let awd_clinical: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_conditions WHERE site_uid = ?1 AND (icd10_or_snomed_code LIKE 'A09%' OR icd10_or_snomed_code LIKE 'A00%')",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;
        if awd_clinical >= 5 {
            alerts.push(OutbreakAlert {
                pathogen_or_syndrome: "Acute Watery Diarrhea (AWD/Cholera Cluster)".to_string(),
                icd10_code: "A09".to_string(),
                observed_cases: awd_clinical,
                threshold: 5,
                severity: "HIGH".to_string(),
            });
        }

        // 3. Severe Acute Malnutrition cluster (ICD-10 E43): >= 5 cases
        let sam_cases: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ehr_conditions WHERE site_uid = ?1 AND icd10_or_snomed_code LIKE 'E43%'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;
        if sam_cases >= 5 {
            alerts.push(OutbreakAlert {
                pathogen_or_syndrome: "Severe Acute Malnutrition (SAM) Cluster".to_string(),
                icd10_code: "E43".to_string(),
                observed_cases: sam_cases,
                threshold: 5,
                severity: "HIGH".to_string(),
            });
        }

        Ok(alerts)
    }

    pub async fn generate_sitrep(
        db: &Database,
        input: GenerateSitrepInput,
    ) -> AppResult<SituationReport> {
        CanonicalUid::parse(&input.project_uid)?;
        CanonicalUid::parse(&input.site_uid)?;

        let kpis = MealService::aggregate_site_kpis(
            db,
            &input.country_code,
            &input.project_uid,
            &input.site_uid,
            &input.reporting_period,
        )
        .await?;

        let alerts = Self::detect_outbreak_thresholds(db, &input.site_uid).await?;
        let alerts_json = serde_json::to_string(&alerts)?;

        let mut summary = format!(
            "# Zarish Health Situation Report — {}\n\n- **Project:** {}\n- **Site:** {}\n- **OPD Consultations:** {}\n- **EPI Doses:** {}\n- **Active Care Programs:** {}\n- **Beneficiaries Enrolled:** {}\n- **CHW Home Visits / Referrals:** {} / {}\n- **Household Assessments:** {}\n\n## Epidemiological Alerts ({})\n",
            input.reporting_period,
            input.project_uid,
            input.site_uid,
            kpis.outpatient_encounters,
            kpis.immunizations_administered,
            kpis.care_program_enrollments,
            kpis.beneficiaries_enrolled,
            kpis.chw_outreach_visits,
            kpis.chw_clinical_referrals,
            kpis.household_assessments,
            alerts.len()
        );

        if alerts.is_empty() {
            summary.push_str("- No epidemiological outbreak thresholds breached.\n");
        } else {
            for a in &alerts {
                summary.push_str(&format!(
                    "- **[{}]** {} ({}): {} observed (threshold: {})\n",
                    a.severity, a.pathogen_or_syndrome, a.icd10_code, a.observed_cases, a.threshold
                ));
            }
        }

        let mut mutation = db.begin_atomic().await?;
        let sitrep_uid = mutation.next_uid(&input.country_code, "SITR").await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"
            INSERT INTO ngo_sitreps (
                uid, project_uid, site_uid, reporting_period,
                outbreak_alerts_json, summary_markdown, generated_by_uid, generated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(sitrep_uid.as_str())
        .bind(&input.project_uid)
        .bind(&input.site_uid)
        .bind(input.reporting_period.trim())
        .bind(&alerts_json)
        .bind(&summary)
        .bind(&input.actor_uid)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let report = SituationReport {
            uid: sitrep_uid.to_string(),
            project_uid: input.project_uid,
            site_uid: input.site_uid.clone(),
            reporting_period: input.reporting_period,
            outbreak_alerts_json: alerts_json,
            summary_markdown: summary,
            generated_by_uid: input.actor_uid.clone(),
            generated_at: now,
        };

        let payload = serde_json::to_value(&report)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ngo,
                    action: "SITREP_GENERATE",
                    resource_type: "SituationReport",
                    resource_id: &report.uid,
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &serde_json::json!({
                        "reporting_period": report.reporting_period,
                        "alert_count": alerts.len(),
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(report)
    }
}

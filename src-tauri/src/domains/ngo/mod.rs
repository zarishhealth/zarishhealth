pub mod assessment;
pub mod beneficiary;
pub mod meal;
pub mod outreach;
pub mod sitrep;

pub use assessment::{AssessmentService, RapidAssessment, SubmitAssessmentInput};
pub use beneficiary::{
    AidDistributionItem, BeneficiaryRecord, BeneficiaryService, DistributeAidInput,
    EnrollBeneficiaryInput, VulnerabilityFactors,
};
pub use meal::{MealIndicator, MealKpiSnapshot, MealService};
pub use outreach::{LogOutreachVisitInput, OutreachService, OutreachVisit};
pub use sitrep::{GenerateSitrepInput, OutbreakAlert, SitrepService, SituationReport};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::domains::ehr::{ConditionService, RecordConditionInput};
    use crate::event_bus::EventBus;
    use std::path::PathBuf;
    use uuid::Uuid;

    async fn setup_ngo_db(tag: &str) -> (Database, PathBuf) {
        let db_path = std::env::temp_dir().join(format!("zarish_ngo_{tag}_{}.db", Uuid::new_v4()));
        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect ngo db");
        (db, db_path)
    }

    fn cleanup_ngo_db(db_path: &PathBuf) {
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    }

    #[tokio::test]
    async fn ngo_beneficiary_outreach_assessment_meal_and_sitrep_workflow() {
        let (db, db_path) = setup_ngo_db("full_ngo");
        let outreach_site = "ZH-BD-SITE-000106";
        let clinic_site = "ZH-BD-SITE-000104";
        let project = "ZH-BD-PROJ-000011";
        let chw = "ZH-BD-USER-000012";

        let ben = BeneficiaryService::enroll_beneficiary(
            &db,
            EnrollBeneficiaryInput {
                country_code: "BD".to_string(),
                site_uid: outreach_site.to_string(),
                actor_uid: chw.to_string(),
                existing_household_uid: None,
                full_name: "Noorjahan Begum".to_string(),
                gender: "female".to_string(),
                age_years: 29,
                vulnerability_factors: VulnerabilityFactors {
                    single_female_headed: true,
                    child_or_elderly_headed: false,
                    displaced_or_damaged_shelter: true,
                    chronic_illness_or_disability: false,
                    pregnant_or_lactating: true,
                    acute_malnutrition_in_household: false,
                },
            },
        )
        .await
        .expect("enroll beneficiary");
        assert_eq!(ben.vulnerability_score, 10);

        OutreachService::log_visit_and_referral(
            &db,
            LogOutreachVisitInput {
                country_code: "BD".to_string(),
                site_uid: outreach_site.to_string(),
                chw_uid: chw.to_string(),
                beneficiary_uid: ben.uid.clone(),
                visit_notes: "High fever + rash; referred to clinic isolation bay".to_string(),
                referred_to_site_uid: Some(clinic_site.to_string()),
                referral_urgency: Some("EMERGENCY".to_string()),
                latitude: Some(21.1982),
                longitude: Some(92.1509),
            },
        )
        .await
        .expect("log outreach referral");

        let assessment = AssessmentService::submit_assessment(
            &db,
            SubmitAssessmentInput {
                country_code: "BD".to_string(),
                site_uid: outreach_site.to_string(),
                form_id: "zh-form-household-assessment".to_string(),
                household_uid: Some(ben.household_uid.clone()),
                assessor_uid: chw.to_string(),
                answers: serde_json::json!({
                    "head_of_household_gender": "FEMALE",
                    "shelter_damage_severity": "DESTROYED",
                    "primary_water_source": "SURFACE_UNPROTECTED",
                    "food_consumption_meals_yesterday": 1,
                    "pregnant_or_lactating_present": true,
                    "unvaccinated_children_present": true,
                    "acute_watery_diarrhea_cases": 1
                }),
                latitude: Some(21.1982),
                longitude: Some(92.1509),
            },
        )
        .await
        .expect("submit household assessment");
        assert_eq!(assessment.vulnerability_score, 18);

        // Record a measles diagnosis at outreach_site to test SitRep outbreak detection
        ConditionService::record_condition(
            &db,
            RecordConditionInput {
                country_code: "BD".to_string(),
                site_uid: outreach_site.to_string(),
                actor_uid: chw.to_string(),
                patient_uid: "ZH-BD-PAT-000001".to_string(),
                encounter_uid: None,
                icd10_code: "B05.9".to_string(),
                display: "Measles without complication".to_string(),
                clinical_status: "active".to_string(),
                severity: Some("high".to_string()),
            },
        )
        .await
        .unwrap();

        let sitrep = SitrepService::generate_sitrep(
            &db,
            GenerateSitrepInput {
                country_code: "BD".to_string(),
                project_uid: project.to_string(),
                site_uid: outreach_site.to_string(),
                actor_uid: chw.to_string(),
                reporting_period: "2026-W48".to_string(),
            },
        )
        .await
        .expect("generate sitrep");

        assert!(sitrep.summary_markdown.contains("Suspected Measles"));
        assert!(sitrep.summary_markdown.contains("CHW Home Visits / Referrals:** 1 / 1"));

        cleanup_ngo_db(&db_path);
    }
}

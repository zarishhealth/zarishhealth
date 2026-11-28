use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AidDistributionItem {
    pub kit_code: String,
    pub kit_name: String,
    pub quantity: i64,
    pub distributed_at: String,
    pub distributed_by_uid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct BeneficiaryRecord {
    pub uid: String,
    pub site_uid: String,
    pub household_uid: String,
    pub full_name: String,
    pub gender: String,
    pub age_years: i64,
    pub vulnerability_score: i64,
    pub aid_history_json: String,
    pub enrolled_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VulnerabilityFactors {
    pub single_female_headed: bool,
    pub child_or_elderly_headed: bool,
    pub displaced_or_damaged_shelter: bool,
    pub chronic_illness_or_disability: bool,
    pub pregnant_or_lactating: bool,
    pub acute_malnutrition_in_household: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrollBeneficiaryInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub existing_household_uid: Option<String>,
    pub full_name: String,
    pub gender: String,
    pub age_years: i64,
    pub vulnerability_factors: VulnerabilityFactors,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributeAidInput {
    pub site_uid: String,
    pub actor_uid: String,
    pub beneficiary_uid: String,
    pub kit_code: String,
    pub kit_name: String,
    pub quantity: i64,
}

/// NGO Household & Beneficiary Registry with vulnerability scoring and non-clinical aid tracking.
pub struct BeneficiaryService;

impl BeneficiaryService {
    pub fn compute_vulnerability_score(factors: &VulnerabilityFactors) -> i64 {
        let mut score = 0_i64;
        if factors.single_female_headed {
            score += 3;
        }
        if factors.child_or_elderly_headed {
            score += 4;
        }
        if factors.displaced_or_damaged_shelter {
            score += 4;
        }
        if factors.chronic_illness_or_disability {
            score += 3;
        }
        if factors.pregnant_or_lactating {
            score += 3;
        }
        if factors.acute_malnutrition_in_household {
            score += 3;
        }
        score.clamp(0, 20)
    }

    pub async fn enroll_beneficiary(
        db: &Database,
        input: EnrollBeneficiaryInput,
    ) -> AppResult<BeneficiaryRecord> {
        CanonicalUid::parse(&input.site_uid)?;
        if input.full_name.trim().is_empty() {
            return Err(AppError::Validation(
                "beneficiary full_name is required".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        let ben_uid = mutation.next_uid(&input.country_code, "BEN").await?;
        let household_uid = match input.existing_household_uid {
            Some(ref hh) => {
                CanonicalUid::parse(hh)?;
                hh.clone()
            }
            None => mutation.next_uid(&input.country_code, "HH").await?.to_string(),
        };

        let score = Self::compute_vulnerability_score(&input.vulnerability_factors);
        let clock = mutation.lamport_clock();
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"
            INSERT INTO ngo_beneficiaries (
                uid, site_uid, household_uid, full_name, gender,
                age_years, vulnerability_score, aid_history_json, enrolled_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '[]', ?8)
            "#,
        )
        .bind(ben_uid.as_str())
        .bind(&input.site_uid)
        .bind(&household_uid)
        .bind(input.full_name.trim())
        .bind(input.gender.trim().to_ascii_lowercase())
        .bind(input.age_years.max(0))
        .bind(score)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": ben_uid.as_str(),
            "household_uid": household_uid,
            "full_name": input.full_name.trim(),
            "vulnerability_score": score,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ngo,
                    action: "BENEFICIARY_ENROLL",
                    resource_type: "Beneficiary",
                    resource_id: ben_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                Some(DomainEvent::BeneficiaryEnrolled {
                    beneficiary_uid: ben_uid.to_string(),
                    household_uid: household_uid.clone(),
                    site_uid: input.site_uid.clone(),
                    vulnerability_score: score,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, ben_uid.as_str()).await
    }

    pub async fn record_aid_distribution(
        db: &Database,
        input: DistributeAidInput,
    ) -> AppResult<BeneficiaryRecord> {
        if input.quantity <= 0 {
            return Err(AppError::Validation(
                "aid distribution quantity must be positive".to_string(),
            ));
        }

        let existing = Self::get_by_uid(db, &input.beneficiary_uid).await?;
        if existing.site_uid != input.site_uid {
            return Err(AppError::Forbidden(
                "beneficiary belongs to another site".to_string(),
            ));
        }

        let mut history: Vec<AidDistributionItem> =
            serde_json::from_str(&existing.aid_history_json)?;
        let item = AidDistributionItem {
            kit_code: input.kit_code.trim().to_string(),
            kit_name: input.kit_name.trim().to_string(),
            quantity: input.quantity,
            distributed_at: Utc::now().to_rfc3339(),
            distributed_by_uid: input.actor_uid.clone(),
        };
        history.push(item.clone());
        let updated_json = serde_json::to_string(&history)?;

        let mut mutation = db.begin_atomic().await?;
        sqlx::query("UPDATE ngo_beneficiaries SET aid_history_json = ?1 WHERE uid = ?2")
            .bind(&updated_json)
            .bind(&existing.uid)
            .execute(&mut **mutation.tx())
            .await?;

        let payload = serde_json::to_value(&item)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ngo,
                    action: "BENEFICIARY_AID_DISTRIBUTE",
                    resource_type: "Beneficiary",
                    resource_id: &existing.uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, &existing.uid).await
    }

    pub async fn get_by_uid(db: &Database, beneficiary_uid: &str) -> AppResult<BeneficiaryRecord> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, household_uid, full_name, gender,
                   age_years, vulnerability_score, aid_history_json, enrolled_at
            FROM ngo_beneficiaries
            WHERE uid = ?1
            "#,
        )
        .bind(beneficiary_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("beneficiary '{beneficiary_uid}' not found")))
    }
}

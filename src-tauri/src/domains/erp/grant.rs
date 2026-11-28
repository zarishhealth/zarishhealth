use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, Transaction};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct GrantAgreement {
    pub uid: String,
    pub project_uid: String,
    pub donor_name: String,
    pub grant_code: String,
    pub currency: String,
    pub total_budget: f64,
    pub committed_amount: f64,
    pub expended_amount: f64,
    pub start_date: String,
    pub end_date: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGrantInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub project_uid: String,
    pub donor_name: String,
    pub grant_code: String,
    pub currency: String,
    pub total_budget: f64,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrantBudgetCheck {
    pub grant_uid: String,
    pub currency: String,
    pub total_budget: f64,
    pub committed_amount: f64,
    pub expended_amount: f64,
    pub available_balance: f64,
    pub requested_amount: f64,
    pub approved: bool,
}

/// Donor grant agreements, restricted budget lines, and burn-rate/milestone enforcement.
pub struct GrantService;

impl GrantService {
    pub async fn create_grant(
        db: &Database,
        input: CreateGrantInput,
    ) -> AppResult<GrantAgreement> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.project_uid)?;
        if input.total_budget <= 0.0 {
            return Err(AppError::Validation(
                "grant total_budget must be positive".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        let grant_uid = mutation.next_uid(&input.country_code, "GRNT").await?;
        let currency = input.currency.trim().to_ascii_uppercase();

        sqlx::query(
            r#"
            INSERT INTO erp_grants (
                uid, project_uid, donor_name, grant_code, currency,
                total_budget, committed_amount, expended_amount,
                start_date, end_date, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0.0, 0.0, ?7, ?8, 'ACTIVE')
            "#,
        )
        .bind(grant_uid.as_str())
        .bind(&input.project_uid)
        .bind(input.donor_name.trim())
        .bind(input.grant_code.trim())
        .bind(&currency)
        .bind(input.total_budget)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": grant_uid.as_str(),
            "grant_code": input.grant_code.trim(),
            "donor_name": input.donor_name.trim(),
            "total_budget": input.total_budget,
            "currency": currency,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "GRANT_CREATE",
                    resource_type: "GrantAgreement",
                    resource_id: grant_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_grant(db, grant_uid.as_str()).await
    }

    pub async fn get_grant(db: &Database, grant_uid: &str) -> AppResult<GrantAgreement> {
        CanonicalUid::parse(grant_uid)?;
        sqlx::query_as(
            r#"
            SELECT uid, project_uid, donor_name, grant_code, currency,
                   total_budget, committed_amount, expended_amount,
                   start_date, end_date, status
            FROM erp_grants
            WHERE uid = ?1
            "#,
        )
        .bind(grant_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("grant '{grant_uid}' not found")))
    }

    pub async fn check_available_budget(
        db: &Database,
        grant_uid: &str,
        requested_amount: f64,
        currency: &str,
    ) -> AppResult<GrantBudgetCheck> {
        let grant = Self::get_grant(db, grant_uid).await?;
        if grant.status != "ACTIVE" {
            return Err(AppError::Conflict(format!(
                "grant '{}' is '{}', expected 'ACTIVE'",
                grant.uid, grant.status
            )));
        }
        if !grant.currency.eq_ignore_ascii_case(currency.trim()) {
            return Err(AppError::Validation(format!(
                "currency mismatch: grant '{}' uses '{}', requested '{}'",
                grant.uid, grant.currency, currency
            )));
        }

        let available = grant.total_budget - grant.committed_amount - grant.expended_amount;
        let approved = requested_amount > 0.0 && available >= requested_amount;

        Ok(GrantBudgetCheck {
            grant_uid: grant.uid,
            currency: grant.currency,
            total_budget: grant.total_budget,
            committed_amount: grant.committed_amount,
            expended_amount: grant.expended_amount,
            available_balance: available,
            requested_amount,
            approved,
        })
    }

    pub async fn reserve_commitment_in_tx(
        tx: &mut Transaction<'_, Sqlite>,
        grant_uid: &str,
        amount: f64,
    ) -> AppResult<()> {
        let grant: GrantAgreement = sqlx::query_as(
            r#"
            SELECT uid, project_uid, donor_name, grant_code, currency,
                   total_budget, committed_amount, expended_amount,
                   start_date, end_date, status
            FROM erp_grants
            WHERE uid = ?1
            "#,
        )
        .bind(grant_uid)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("grant '{grant_uid}' not found")))?;

        if grant.status != "ACTIVE" {
            return Err(AppError::Conflict(format!(
                "grant '{}' is '{}', expected 'ACTIVE'",
                grant.uid, grant.status
            )));
        }

        let available = grant.total_budget - grant.committed_amount - grant.expended_amount;
        if available < amount {
            return Err(AppError::Conflict(format!(
                "grant '{}' budget exceeded: available {:.2} {}, requested {:.2} {}",
                grant_uid, available, grant.currency, amount, grant.currency
            )));
        }

        sqlx::query("UPDATE erp_grants SET committed_amount = committed_amount + ?1 WHERE uid = ?2")
            .bind(amount)
            .bind(grant_uid)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    pub async fn settle_commitment_to_expended_in_tx(
        tx: &mut Transaction<'_, Sqlite>,
        grant_uid: &str,
        amount: f64,
    ) -> AppResult<()> {
        sqlx::query(
            r#"
            UPDATE erp_grants
            SET committed_amount = MAX(0.0, committed_amount - ?1),
                expended_amount = expended_amount + ?1
            WHERE uid = ?2
            "#,
        )
        .bind(amount)
        .bind(grant_uid)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

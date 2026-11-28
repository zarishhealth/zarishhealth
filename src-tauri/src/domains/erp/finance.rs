use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::erp::grant::GrantService;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct FinanceLedgerEntry {
    pub uid: String,
    pub site_uid: String,
    pub grant_uid: Option<String>,
    pub voucher_type: String,
    pub amount: f64,
    pub currency: String,
    pub description: String,
    pub actor_uid: String,
    pub posted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostVoucherInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub grant_uid: Option<String>,
    pub voucher_type: String,
    pub amount: f64,
    pub currency: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrantBurnRateReport {
    pub grant_uid: String,
    pub currency: String,
    pub total_budget: f64,
    pub expended_amount: f64,
    pub committed_amount: f64,
    pub burn_rate_percent: f64,
    pub time_elapsed_percent: f64,
    pub status_flag: String,
}

/// Multi-currency site ledger, petty cash vouchers, expense tracking, and donor burn-rate calculations.
pub struct FinanceService;

impl FinanceService {
    pub async fn post_voucher(
        db: &Database,
        input: PostVoucherInput,
    ) -> AppResult<FinanceLedgerEntry> {
        CanonicalUid::parse(&input.site_uid)?;
        if input.amount == 0.0 {
            return Err(AppError::Validation(
                "voucher amount cannot be zero".to_string(),
            ));
        }

        let currency = input.currency.trim().to_ascii_uppercase();
        if let Some(ref grant_uid) = input.grant_uid {
            CanonicalUid::parse(grant_uid)?;
            if input.amount > 0.0 {
                let check =
                    GrantService::check_available_budget(db, grant_uid, input.amount, &currency)
                        .await?;
                if !check.approved {
                    return Err(AppError::Conflict(format!(
                        "grant '{}' insufficient balance ({:.2} {}) for voucher ({:.2} {})",
                        grant_uid, check.available_balance, check.currency, input.amount, currency
                    )));
                }
            }
        }

        let mut mutation = db.begin_atomic().await?;
        let voucher_uid = mutation.next_uid(&input.country_code, "FIN").await?;
        let now = Utc::now().to_rfc3339();

        if let Some(ref grant_uid) = input.grant_uid {
            if input.amount > 0.0 {
                sqlx::query(
                    "UPDATE erp_grants SET expended_amount = expended_amount + ?1 WHERE uid = ?2",
                )
                .bind(input.amount)
                .bind(grant_uid)
                .execute(&mut **mutation.tx())
                .await?;
            }
        }

        sqlx::query(
            r#"
            INSERT INTO erp_finance_ledger (
                uid, site_uid, grant_uid, voucher_type, amount, currency,
                description, actor_uid, posted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
        )
        .bind(voucher_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.grant_uid)
        .bind(input.voucher_type.trim().to_ascii_uppercase())
        .bind(input.amount)
        .bind(&currency)
        .bind(input.description.trim())
        .bind(&input.actor_uid)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let entry = FinanceLedgerEntry {
            uid: voucher_uid.to_string(),
            site_uid: input.site_uid.clone(),
            grant_uid: input.grant_uid.clone(),
            voucher_type: input.voucher_type.trim().to_ascii_uppercase(),
            amount: input.amount,
            currency,
            description: input.description.trim().to_string(),
            actor_uid: input.actor_uid.clone(),
            posted_at: now,
        };

        let payload = serde_json::to_value(&entry)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "FINANCE_VOUCHER_POST",
                    resource_type: "FinanceVoucher",
                    resource_id: &entry.uid,
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(entry)
    }

    pub async fn calculate_grant_burn_rate(
        db: &Database,
        grant_uid: &str,
        as_of_date: NaiveDate,
    ) -> AppResult<GrantBurnRateReport> {
        let grant = GrantService::get_grant(db, grant_uid).await?;
        let start = NaiveDate::parse_from_str(&grant.start_date, "%Y-%m-%d")
            .map_err(|e| AppError::Validation(format!("invalid grant start_date: {e}")))?;
        let end = NaiveDate::parse_from_str(&grant.end_date, "%Y-%m-%d")
            .map_err(|e| AppError::Validation(format!("invalid grant end_date: {e}")))?;

        let total_days = (end - start).num_days().max(1) as f64;
        let elapsed_days = (as_of_date - start).num_days().clamp(0, total_days as i64) as f64;

        let time_elapsed_percent = ((elapsed_days / total_days) * 1000.0).round() / 10.0;
        let burn_rate_percent =
            (((grant.expended_amount / grant.total_budget.max(0.01)) * 1000.0).round()) / 10.0;

        let status_flag = if burn_rate_percent > time_elapsed_percent + 15.0 {
            "OVER_PACING"
        } else if burn_rate_percent + 20.0 < time_elapsed_percent {
            "UNDER_SPENDING"
        } else {
            "ON_TRACK"
        };

        Ok(GrantBurnRateReport {
            grant_uid: grant.uid,
            currency: grant.currency,
            total_budget: grant.total_budget,
            expended_amount: grant.expended_amount,
            committed_amount: grant.committed_amount,
            burn_rate_percent,
            time_elapsed_percent,
            status_flag: status_flag.to_string(),
        })
    }

    pub async fn list_site_ledger(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<FinanceLedgerEntry>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, grant_uid, voucher_type, amount, currency,
                   description, actor_uid, posted_at
            FROM erp_finance_ledger
            WHERE site_uid = ?1
            ORDER BY posted_at DESC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

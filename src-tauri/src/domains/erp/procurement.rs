use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::erp::grant::GrantService;
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcurementLineItem {
    pub item_code: String,
    pub description: String,
    pub quantity: i64,
    pub unit_price: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProcurementRecord {
    pub uid: String,
    pub site_uid: String,
    pub grant_uid: String,
    pub stage: String,
    pub vendor_name: Option<String>,
    pub line_items_json: String,
    pub total_amount: f64,
    pub currency: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePurchaseRequestInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub grant_uid: String,
    pub currency: String,
    pub line_items: Vec<ProcurementLineItem>,
}

/// Manages `PurchaseRequest -> RFQ -> PurchaseOrder -> GRN` lifecycle
/// with synchronous budget pre-checks against `zh_core::erp::grant` and `finance`.
pub struct ProcurementService;

impl ProcurementService {
    /// Creates a Purchase Request (`PR`) after synchronously verifying restricted grant budget availability.
    pub async fn create_purchase_request(
        db: &Database,
        input: CreatePurchaseRequestInput,
    ) -> AppResult<ProcurementRecord> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.grant_uid)?;
        if input.line_items.is_empty() {
            return Err(AppError::Validation(
                "purchase request must contain at least one line item".to_string(),
            ));
        }

        let total_amount: f64 = input
            .line_items
            .iter()
            .map(|li| li.quantity as f64 * li.unit_price)
            .sum();

        if total_amount <= 0.0 {
            return Err(AppError::Validation(
                "purchase request total_amount must be positive".to_string(),
            ));
        }

        let check = GrantService::check_available_budget(
            db,
            &input.grant_uid,
            total_amount,
            &input.currency,
        )
        .await?;

        let mut mutation = db.begin_atomic().await?;
        let pr_uid = mutation.next_uid(&input.country_code, "PO").await?;
        let clock = mutation.lamport_clock();

        if !check.approved {
            mutation
                .record_mutation(
                    MutationRecord {
                        site_uid: &input.site_uid,
                        actor_uid: &input.actor_uid,
                        domain: DomainKind::Erp,
                        action: "PROCUREMENT_BUDGET_REJECTED",
                        resource_type: "PurchaseRequest",
                        resource_id: pr_uid.as_str(),
                        operation: SyncOperation::Create,
                        payload_json: &serde_json::to_value(&check)?,
                        audit_details_json: &serde_json::to_value(&check)?,
                    },
                    Some(DomainEvent::GrantBudgetChecked {
                        grant_uid: input.grant_uid.clone(),
                        procurement_uid: pr_uid.to_string(),
                        site_uid: input.site_uid.clone(),
                        requested_amount: total_amount,
                        approved: false,
                        lamport_clock: clock,
                    }),
                )
                .await?;
            mutation.commit().await?;

            return Err(AppError::Conflict(format!(
                "grant budget insufficient: available {:.2} {}, requested {:.2} {}",
                check.available_balance, check.currency, total_amount, check.currency
            )));
        }

        let line_items_str = serde_json::to_string(&input.line_items)?;
        let currency = input.currency.trim().to_ascii_uppercase();

        sqlx::query(
            r#"
            INSERT INTO erp_procurements (
                uid, site_uid, grant_uid, stage, vendor_name,
                line_items_json, total_amount, currency, status
            ) VALUES (?1, ?2, ?3, 'PR', NULL, ?4, ?5, ?6, 'APPROVED_FOR_RFQ')
            "#,
        )
        .bind(pr_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.grant_uid)
        .bind(&line_items_str)
        .bind(total_amount)
        .bind(&currency)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": pr_uid.as_str(),
            "grant_uid": input.grant_uid,
            "stage": "PR",
            "total_amount": total_amount,
            "currency": currency,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "PROCUREMENT_PR_CREATE",
                    resource_type: "PurchaseRequest",
                    resource_id: pr_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                Some(DomainEvent::GrantBudgetChecked {
                    grant_uid: input.grant_uid.clone(),
                    procurement_uid: pr_uid.to_string(),
                    site_uid: input.site_uid.clone(),
                    requested_amount: total_amount,
                    approved: true,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, pr_uid.as_str()).await
    }

    pub async fn advance_to_rfq(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        procurement_uid: &str,
        vendor_name: &str,
    ) -> AppResult<ProcurementRecord> {
        let existing = Self::get_by_uid(db, procurement_uid).await?;
        if existing.site_uid != site_uid || existing.stage != "PR" {
            return Err(AppError::Conflict(format!(
                "procurement '{}' cannot transition to RFQ from stage '{}'",
                procurement_uid, existing.stage
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            UPDATE erp_procurements
            SET stage = 'RFQ',
                vendor_name = ?1,
                status = 'QUOTATION_RECEIVED',
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?2
            "#,
        )
        .bind(vendor_name.trim())
        .bind(procurement_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({ "stage": "RFQ", "vendor_name": vendor_name.trim() });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "PROCUREMENT_RFQ",
                    resource_type: "PurchaseOrder",
                    resource_id: procurement_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, procurement_uid).await
    }

    /// Issues a formal Purchase Order (`PO`) and atomically commits funds on `erp_grants`.
    pub async fn issue_purchase_order(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        procurement_uid: &str,
    ) -> AppResult<ProcurementRecord> {
        let existing = Self::get_by_uid(db, procurement_uid).await?;
        if existing.site_uid != site_uid || existing.stage != "RFQ" {
            return Err(AppError::Conflict(format!(
                "procurement '{}' cannot issue PO from stage '{}'",
                procurement_uid, existing.stage
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        GrantService::reserve_commitment_in_tx(
            mutation.tx(),
            &existing.grant_uid,
            existing.total_amount,
        )
        .await?;

        sqlx::query(
            r#"
            UPDATE erp_procurements
            SET stage = 'PO',
                status = 'ORDERED',
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?1
            "#,
        )
        .bind(procurement_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "stage": "PO",
            "committed_amount": existing.total_amount,
            "grant_uid": existing.grant_uid,
        });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "PROCUREMENT_PO_ISSUE",
                    resource_type: "PurchaseOrder",
                    resource_id: procurement_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, procurement_uid).await
    }

    /// Completes three-way matching (`GRN`), settles grant commitment -> expended, and posts finance voucher.
    pub async fn complete_grn(
        db: &Database,
        country_code: &str,
        site_uid: &str,
        actor_uid: &str,
        procurement_uid: &str,
        grn_number: &str,
    ) -> AppResult<ProcurementRecord> {
        let existing = Self::get_by_uid(db, procurement_uid).await?;
        if existing.site_uid != site_uid || existing.stage != "PO" {
            return Err(AppError::Conflict(format!(
                "procurement '{}' cannot complete GRN from stage '{}'",
                procurement_uid, existing.stage
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        GrantService::settle_commitment_to_expended_in_tx(
            mutation.tx(),
            &existing.grant_uid,
            existing.total_amount,
        )
        .await?;

        let fin_uid = mutation.next_uid(country_code, "FIN").await?;
        sqlx::query(
            r#"
            INSERT INTO erp_finance_ledger (
                uid, site_uid, grant_uid, voucher_type, amount, currency,
                description, actor_uid, posted_at
            ) VALUES (?1, ?2, ?3, 'VENDOR_PAYMENT', ?4, ?5, ?6, ?7, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            "#,
        )
        .bind(fin_uid.as_str())
        .bind(site_uid)
        .bind(&existing.grant_uid)
        .bind(existing.total_amount)
        .bind(&existing.currency)
        .bind(format!("GRN {grn_number} settlement for {procurement_uid}"))
        .bind(actor_uid)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            UPDATE erp_procurements
            SET stage = 'GRN',
                status = 'COMPLETED',
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?1
            "#,
        )
        .bind(procurement_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "stage": "GRN",
            "grn_number": grn_number,
            "finance_voucher_uid": fin_uid.as_str(),
            "expended_amount": existing.total_amount,
        });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "PROCUREMENT_GRN_COMPLETE",
                    resource_type: "PurchaseOrder",
                    resource_id: procurement_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_by_uid(db, procurement_uid).await
    }

    pub async fn get_by_uid(db: &Database, procurement_uid: &str) -> AppResult<ProcurementRecord> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, grant_uid, stage, vendor_name, line_items_json,
                   total_amount, currency, status, created_at, updated_at
            FROM erp_procurements
            WHERE uid = ?1
            "#,
        )
        .bind(procurement_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("procurement '{procurement_uid}' not found")))
    }
}

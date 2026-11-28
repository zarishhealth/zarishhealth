use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct WarehouseTransfer {
    pub uid: String,
    pub from_site_uid: String,
    pub to_site_uid: String,
    pub item_code: String,
    pub batch_uid: String,
    pub quantity: i64,
    pub grn_number: Option<String>,
    pub cold_chain_temp_c: Option<f64>,
    pub status: String,
    pub created_at: String,
    pub received_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ColdChainLog {
    pub uid: String,
    pub site_uid: String,
    pub unit_name: String,
    pub temperature_c: f64,
    pub excursion_alert: i64,
    pub recorded_by_uid: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitiateTransferInput {
    pub country_code: String,
    pub from_site_uid: String,
    pub to_site_uid: String,
    pub actor_uid: String,
    pub batch_uid: String,
    pub quantity: i64,
    pub dispatch_temp_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmGrnTransferInput {
    pub country_code: String,
    pub to_site_uid: String,
    pub actor_uid: String,
    pub transfer_uid: String,
    pub grn_number: String,
    pub arrival_temp_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordColdChainInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub unit_name: String,
    pub temperature_c: f64,
}

/// Manages inter-site warehouse stock transfers, Goods Received Notes (GRN),
/// and WHO EPI cold-chain temperature excursion logs (2.0°C – 8.0°C).
pub struct WarehouseService;

impl WarehouseService {
    pub async fn initiate_transfer(
        db: &Database,
        input: InitiateTransferInput,
    ) -> AppResult<WarehouseTransfer> {
        CanonicalUid::parse(&input.from_site_uid)?;
        CanonicalUid::parse(&input.to_site_uid)?;
        CanonicalUid::parse(&input.batch_uid)?;
        if input.from_site_uid == input.to_site_uid {
            return Err(AppError::Validation(
                "source and destination site UIDs must differ".to_string(),
            ));
        }
        if input.quantity <= 0 {
            return Err(AppError::Validation(
                "transfer quantity must be positive".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        let batch: Option<(String, i64)> = sqlx::query_as(
            "SELECT item_code, quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1 AND site_uid = ?2",
        )
        .bind(&input.batch_uid)
        .bind(&input.from_site_uid)
        .fetch_optional(&mut **mutation.tx())
        .await?;

        let (item_code, on_hand) = batch.ok_or_else(|| {
            AppError::NotFound(format!(
                "source batch '{}' not found at site '{}'",
                input.batch_uid, input.from_site_uid
            ))
        })?;

        if on_hand < input.quantity {
            return Err(AppError::Conflict(format!(
                "insufficient stock in batch '{}': available {}, requested {}",
                input.batch_uid, on_hand, input.quantity
            )));
        }

        sqlx::query(
            "UPDATE erp_inventory_batches SET quantity_on_hand = quantity_on_hand - ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE uid = ?2",
        )
        .bind(input.quantity)
        .bind(&input.batch_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let transfer_uid = mutation.next_uid(&input.country_code, "WH").await?;
        let mov_uid = mutation.next_uid(&input.country_code, "MOV").await?;

        sqlx::query(
            r#"
            INSERT INTO erp_warehouse_transfers (
                uid, from_site_uid, to_site_uid, item_code, batch_uid,
                quantity, cold_chain_temp_c, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'IN_TRANSIT')
            "#,
        )
        .bind(transfer_uid.as_str())
        .bind(&input.from_site_uid)
        .bind(&input.to_site_uid)
        .bind(&item_code)
        .bind(&input.batch_uid)
        .bind(input.quantity)
        .bind(input.dispatch_temp_c)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            INSERT INTO erp_stock_movements (
                uid, site_uid, batch_uid, movement_type, quantity_delta, reference_uid, actor_uid
            ) VALUES (?1, ?2, ?3, 'TRANSFER_OUT', ?4, ?5, ?6)
            "#,
        )
        .bind(mov_uid.as_str())
        .bind(&input.from_site_uid)
        .bind(&input.batch_uid)
        .bind(-input.quantity)
        .bind(transfer_uid.as_str())
        .bind(&input.actor_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "transfer_uid": transfer_uid.as_str(),
            "from_site_uid": input.from_site_uid,
            "to_site_uid": input.to_site_uid,
            "item_code": item_code,
            "quantity": input.quantity,
        });

        let clock = mutation.lamport_clock();
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.from_site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "WAREHOUSE_TRANSFER_OUT",
                    resource_type: "WarehouseTransfer",
                    resource_id: transfer_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                Some(DomainEvent::StockAdjusted {
                    movement_uid: mov_uid.to_string(),
                    site_uid: input.from_site_uid.clone(),
                    batch_uid: input.batch_uid,
                    item_code,
                    quantity_delta: -input.quantity,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Self::get_transfer(db, transfer_uid.as_str()).await
    }

    /// Confirms receipt at destination site with a Goods Received Note (GRN) and credits local batch stock.
    pub async fn confirm_grn_receipt(
        db: &Database,
        input: ConfirmGrnTransferInput,
    ) -> AppResult<WarehouseTransfer> {
        CanonicalUid::parse(&input.to_site_uid)?;
        CanonicalUid::parse(&input.transfer_uid)?;

        let transfer = Self::get_transfer(db, &input.transfer_uid).await?;
        if transfer.to_site_uid != input.to_site_uid {
            return Err(AppError::Forbidden(
                "transfer destination does not match site_uid".to_string(),
            ));
        }
        if transfer.status != "IN_TRANSIT" {
            return Err(AppError::Conflict(format!(
                "transfer '{}' is '{}', expected 'IN_TRANSIT'",
                transfer.uid, transfer.status
            )));
        }

        let source_batch: (String, String, String, i64, f64, String) = sqlx::query_as(
            r#"
            SELECT item_name, batch_number, expiry_date, reorder_level, unit_cost, currency
            FROM erp_inventory_batches
            WHERE uid = ?1
            "#,
        )
        .bind(&transfer.batch_uid)
        .fetch_one(db.pool())
        .await?;

        let mut mutation = db.begin_atomic().await?;
        let dest_batch_uid = mutation.next_uid(&input.country_code, "INV").await?;
        let mov_uid = mutation.next_uid(&input.country_code, "MOV").await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"
            UPDATE erp_warehouse_transfers
            SET status = 'RECEIVED',
                grn_number = ?1,
                cold_chain_temp_c = COALESCE(?2, cold_chain_temp_c),
                received_at = ?3
            WHERE uid = ?4
            "#,
        )
        .bind(input.grn_number.trim())
        .bind(input.arrival_temp_c)
        .bind(&now)
        .bind(&transfer.uid)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            INSERT INTO erp_inventory_batches (
                uid, site_uid, item_code, item_name, batch_number, expiry_date,
                quantity_on_hand, reorder_level, unit_cost, currency
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(site_uid, item_code, batch_number) DO UPDATE SET
                quantity_on_hand = erp_inventory_batches.quantity_on_hand + excluded.quantity_on_hand,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            "#,
        )
        .bind(dest_batch_uid.as_str())
        .bind(&input.to_site_uid)
        .bind(&transfer.item_code)
        .bind(&source_batch.0)
        .bind(&source_batch.1)
        .bind(&source_batch.2)
        .bind(transfer.quantity)
        .bind(source_batch.3)
        .bind(source_batch.4)
        .bind(&source_batch.5)
        .execute(&mut **mutation.tx())
        .await?;

        let actual_dest_uid: String = sqlx::query_scalar(
            "SELECT uid FROM erp_inventory_batches WHERE site_uid = ?1 AND item_code = ?2 AND batch_number = ?3",
        )
        .bind(&input.to_site_uid)
        .bind(&transfer.item_code)
        .bind(&source_batch.1)
        .fetch_one(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            INSERT INTO erp_stock_movements (
                uid, site_uid, batch_uid, movement_type, quantity_delta, reference_uid, actor_uid
            ) VALUES (?1, ?2, ?3, 'TRANSFER_GRN_IN', ?4, ?5, ?6)
            "#,
        )
        .bind(mov_uid.as_str())
        .bind(&input.to_site_uid)
        .bind(&actual_dest_uid)
        .bind(transfer.quantity)
        .bind(&transfer.uid)
        .bind(&input.actor_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "transfer_uid": transfer.uid,
            "grn_number": input.grn_number.trim(),
            "dest_batch_uid": actual_dest_uid,
            "quantity_received": transfer.quantity,
        });

        let clock = mutation.lamport_clock();
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.to_site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "WAREHOUSE_GRN_RECEIVE",
                    resource_type: "WarehouseTransfer",
                    resource_id: &transfer.uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                Some(DomainEvent::StockAdjusted {
                    movement_uid: mov_uid.to_string(),
                    site_uid: input.to_site_uid.clone(),
                    batch_uid: actual_dest_uid,
                    item_code: transfer.item_code.clone(),
                    quantity_delta: transfer.quantity,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Self::get_transfer(db, &transfer.uid).await
    }

    pub async fn record_cold_chain_temp(
        db: &Database,
        input: RecordColdChainInput,
    ) -> AppResult<ColdChainLog> {
        CanonicalUid::parse(&input.site_uid)?;

        // Standard WHO cold-chain safe range: 2.0°C to 8.0°C
        let excursion = !(2.0..=8.0).contains(&input.temperature_c);
        let mut mutation = db.begin_atomic().await?;
        let log_uid = mutation.next_uid(&input.country_code, "CCLN").await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"
            INSERT INTO erp_cold_chain_logs (
                uid, site_uid, unit_name, temperature_c, excursion_alert, recorded_by_uid, recorded_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )
        .bind(log_uid.as_str())
        .bind(&input.site_uid)
        .bind(input.unit_name.trim())
        .bind(input.temperature_c)
        .bind(if excursion { 1_i64 } else { 0_i64 })
        .bind(&input.actor_uid)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": log_uid.as_str(),
            "unit_name": input.unit_name.trim(),
            "temperature_c": input.temperature_c,
            "excursion_alert": excursion,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: if excursion {
                        "COLD_CHAIN_EXCURSION"
                    } else {
                        "COLD_CHAIN_LOG"
                    },
                    resource_type: "ColdChainLog",
                    resource_id: log_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;

        Ok(ColdChainLog {
            uid: log_uid.to_string(),
            site_uid: input.site_uid,
            unit_name: input.unit_name,
            temperature_c: input.temperature_c,
            excursion_alert: if excursion { 1 } else { 0 },
            recorded_by_uid: input.actor_uid,
            recorded_at: now,
        })
    }

    pub async fn get_transfer(db: &Database, transfer_uid: &str) -> AppResult<WarehouseTransfer> {
        sqlx::query_as(
            r#"
            SELECT uid, from_site_uid, to_site_uid, item_code, batch_uid,
                   quantity, grn_number, cold_chain_temp_c, status, created_at, received_at
            FROM erp_warehouse_transfers
            WHERE uid = ?1
            "#,
        )
        .bind(transfer_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("warehouse transfer '{transfer_uid}' not found")))
    }
}

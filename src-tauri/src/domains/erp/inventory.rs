use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tracing::error;

use crate::db::uid::CanonicalUid;
use crate::db::{AdjustStockInput, Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct InventoryBatch {
    pub uid: String,
    pub site_uid: String,
    pub item_code: String,
    pub item_name: String,
    pub batch_number: String,
    pub expiry_date: String,
    pub quantity_on_hand: i64,
    pub reorder_level: i64,
    pub unit_cost: f64,
    pub currency: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiveBatchInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub item_code: String,
    pub item_name: String,
    pub batch_number: String,
    pub expiry_date: String,
    pub quantity: i64,
    pub reorder_level: i64,
    pub unit_cost: f64,
    pub currency: String,
    pub reference_uid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FefoBatchDeduction {
    pub batch_uid: String,
    pub batch_number: String,
    pub expiry_date: String,
    pub quantity_deducted: i64,
    pub remaining_in_batch: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockAlert {
    pub batch_uid: String,
    pub item_code: String,
    pub item_name: String,
    pub batch_number: String,
    pub expiry_date: String,
    pub quantity_on_hand: i64,
    pub reorder_level: i64,
    pub alert_kind: String,
}

/// Humanitarian ERP Site Stock Ledger with FEFO (First-Expired-First-Out) allocation,
/// expiry/low-stock alerts, and live `MedicationDispensed` EventBus subscription.
pub struct InventoryService;

impl InventoryService {
    /// Receives a new or existing batch at a site and logs the stock movement atomically.
    pub async fn receive_batch(
        db: &Database,
        input: ReceiveBatchInput,
    ) -> AppResult<InventoryBatch> {
        CanonicalUid::parse(&input.site_uid)?;
        if input.quantity <= 0 {
            return Err(AppError::Validation(
                "received batch quantity must be positive".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        let candidate_uid = mutation.next_uid(&input.country_code, "INV").await?;
        let mov_uid = mutation.next_uid(&input.country_code, "MOV").await?;

        sqlx::query(
            r#"
            INSERT INTO erp_inventory_batches (
                uid, site_uid, item_code, item_name, batch_number, expiry_date,
                quantity_on_hand, reorder_level, unit_cost, currency
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(site_uid, item_code, batch_number) DO UPDATE SET
                quantity_on_hand = erp_inventory_batches.quantity_on_hand + excluded.quantity_on_hand,
                reorder_level = excluded.reorder_level,
                unit_cost = excluded.unit_cost,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            "#,
        )
        .bind(candidate_uid.as_str())
        .bind(&input.site_uid)
        .bind(input.item_code.trim())
        .bind(input.item_name.trim())
        .bind(input.batch_number.trim())
        .bind(input.expiry_date.trim())
        .bind(input.quantity)
        .bind(input.reorder_level)
        .bind(input.unit_cost)
        .bind(input.currency.trim().to_ascii_uppercase())
        .execute(&mut **mutation.tx())
        .await?;

        let stored: InventoryBatch = sqlx::query_as(
            r#"
            SELECT uid, site_uid, item_code, item_name, batch_number, expiry_date,
                   quantity_on_hand, reorder_level, unit_cost, currency, updated_at
            FROM erp_inventory_batches
            WHERE site_uid = ?1 AND item_code = ?2 AND batch_number = ?3
            "#,
        )
        .bind(&input.site_uid)
        .bind(input.item_code.trim())
        .bind(input.batch_number.trim())
        .fetch_one(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            INSERT INTO erp_stock_movements (
                uid, site_uid, batch_uid, movement_type, quantity_delta, reference_uid, actor_uid
            ) VALUES (?1, ?2, ?3, 'BATCH_RECEIVE', ?4, ?5, ?6)
            "#,
        )
        .bind(mov_uid.as_str())
        .bind(&input.site_uid)
        .bind(&stored.uid)
        .bind(input.quantity)
        .bind(&input.reference_uid)
        .bind(&input.actor_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let clock = mutation.lamport_clock();
        let payload = serde_json::to_value(&stored)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "INVENTORY_BATCH_RECEIVE",
                    resource_type: "InventoryBatch",
                    resource_id: &stored.uid,
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &serde_json::json!({
                        "item_code": stored.item_code,
                        "batch_number": stored.batch_number,
                        "quantity_added": input.quantity,
                    }),
                },
                Some(DomainEvent::StockAdjusted {
                    movement_uid: mov_uid.to_string(),
                    site_uid: input.site_uid.clone(),
                    batch_uid: stored.uid.clone(),
                    item_code: stored.item_code.clone(),
                    quantity_delta: input.quantity,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Ok(stored)
    }

    /// Allocates and deducts `required_qty` across non-expired site batches in strict
    /// First-Expired-First-Out (`ORDER BY expiry_date ASC`) order inside a single atomic transaction.
    pub async fn allocate_fefo(
        db: &Database,
        country_code: &str,
        site_uid: &str,
        actor_uid: &str,
        item_code: &str,
        required_qty: i64,
        reference_uid: Option<&str>,
    ) -> AppResult<Vec<FefoBatchDeduction>> {
        CanonicalUid::parse(site_uid)?;
        if required_qty <= 0 {
            return Err(AppError::Validation(
                "FEFO allocation quantity must be positive".to_string(),
            ));
        }

        let today = Utc::now().format("%Y-%m-%d").to_string();
        let mut mutation = db.begin_atomic().await?;

        let batches: Vec<InventoryBatch> = sqlx::query_as(
            r#"
            SELECT uid, site_uid, item_code, item_name, batch_number, expiry_date,
                   quantity_on_hand, reorder_level, unit_cost, currency, updated_at
            FROM erp_inventory_batches
            WHERE site_uid = ?1
              AND item_code = ?2
              AND quantity_on_hand > 0
              AND expiry_date >= ?3
            ORDER BY expiry_date ASC, uid ASC
            "#,
        )
        .bind(site_uid)
        .bind(item_code.trim())
        .bind(&today)
        .fetch_all(&mut **mutation.tx())
        .await?;

        let total_available: i64 = batches.iter().map(|b| b.quantity_on_hand).sum();
        if total_available < required_qty {
            return Err(AppError::Conflict(format!(
                "insufficient non-expired FEFO stock for '{}' at '{}': available {}, requested {}",
                item_code, site_uid, total_available, required_qty
            )));
        }

        let clock = mutation.lamport_clock();
        let mut remaining_needed = required_qty;
        let mut deductions = Vec::new();

        for batch in batches {
            if remaining_needed == 0 {
                break;
            }
            let take = remaining_needed.min(batch.quantity_on_hand);
            let new_qty = batch.quantity_on_hand - take;
            remaining_needed -= take;

            sqlx::query(
                r#"
                UPDATE erp_inventory_batches
                SET quantity_on_hand = ?1,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                WHERE uid = ?2
                "#,
            )
            .bind(new_qty)
            .bind(&batch.uid)
            .execute(&mut **mutation.tx())
            .await?;

            let mov_uid = mutation.next_uid(country_code, "MOV").await?;
            sqlx::query(
                r#"
                INSERT INTO erp_stock_movements (
                    uid, site_uid, batch_uid, movement_type, quantity_delta, reference_uid, actor_uid
                ) VALUES (?1, ?2, ?3, 'FEFO_ALLOCATION', ?4, ?5, ?6)
                "#,
            )
            .bind(mov_uid.as_str())
            .bind(site_uid)
            .bind(&batch.uid)
            .bind(-take)
            .bind(reference_uid)
            .bind(actor_uid)
            .execute(&mut **mutation.tx())
            .await?;

            let payload = serde_json::json!({
                "movement_uid": mov_uid.as_str(),
                "batch_uid": batch.uid,
                "item_code": batch.item_code,
                "quantity_deducted": take,
                "remaining_in_batch": new_qty,
                "reference_uid": reference_uid,
            });

            mutation
                .record_mutation(
                    MutationRecord {
                        site_uid,
                        actor_uid,
                        domain: DomainKind::Erp,
                        action: "INVENTORY_FEFO_DEDUCT",
                        resource_type: "StockMovement",
                        resource_id: mov_uid.as_str(),
                        operation: SyncOperation::Create,
                        payload_json: &payload,
                        audit_details_json: &payload,
                    },
                    Some(DomainEvent::StockAdjusted {
                        movement_uid: mov_uid.to_string(),
                        site_uid: site_uid.to_string(),
                        batch_uid: batch.uid.clone(),
                        item_code: batch.item_code.clone(),
                        quantity_delta: -take,
                        lamport_clock: clock,
                    }),
                )
                .await?;

            deductions.push(FefoBatchDeduction {
                batch_uid: batch.uid,
                batch_number: batch.batch_number,
                expiry_date: batch.expiry_date,
                quantity_deducted: take,
                remaining_in_batch: new_qty,
            });
        }

        mutation.commit().await?;
        Ok(deductions)
    }

    /// Lists low-stock, near-expiry, and expired inventory alerts for a site.
    pub async fn list_alerts(
        db: &Database,
        site_uid: &str,
        near_expiry_days: i64,
    ) -> AppResult<Vec<StockAlert>> {
        CanonicalUid::parse(site_uid)?;
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let threshold = (Utc::now() + Duration::days(near_expiry_days.max(1)))
            .format("%Y-%m-%d")
            .to_string();

        let batches: Vec<InventoryBatch> = sqlx::query_as(
            r#"
            SELECT uid, site_uid, item_code, item_name, batch_number, expiry_date,
                   quantity_on_hand, reorder_level, unit_cost, currency, updated_at
            FROM erp_inventory_batches
            WHERE site_uid = ?1
              AND (quantity_on_hand <= reorder_level OR expiry_date <= ?2)
            ORDER BY expiry_date ASC
            "#,
        )
        .bind(site_uid)
        .bind(&threshold)
        .fetch_all(db.pool())
        .await?;

        let alerts = batches
            .into_iter()
            .map(|b| {
                let kind = if b.expiry_date < today {
                    "EXPIRED"
                } else if b.expiry_date <= threshold && b.quantity_on_hand <= b.reorder_level {
                    "LOW_STOCK_AND_NEAR_EXPIRY"
                } else if b.expiry_date <= threshold {
                    "NEAR_EXPIRY"
                } else {
                    "LOW_STOCK"
                };

                StockAlert {
                    batch_uid: b.uid,
                    item_code: b.item_code,
                    item_name: b.item_name,
                    batch_number: b.batch_number,
                    expiry_date: b.expiry_date,
                    quantity_on_hand: b.quantity_on_hand,
                    reorder_level: b.reorder_level,
                    alert_kind: kind.to_string(),
                }
            })
            .collect();

        Ok(alerts)
    }

    pub async fn list_site_stock(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<InventoryBatch>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, item_code, item_name, batch_number, expiry_date,
                   quantity_on_hand, reorder_level, unit_cost, currency, updated_at
            FROM erp_inventory_batches
            WHERE site_uid = ?1
            ORDER BY item_code ASC, expiry_date ASC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    /// Spawns a background Tokio listener subscribing to `MedicationDispensed` events
    /// to automatically deduct site stock in real time.
    pub fn spawn_medication_dispense_listener(
        db: Database,
        country_code: String,
    ) -> JoinHandle<()> {
        let mut rx = db.event_bus().subscribe();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(DomainEvent::MedicationDispensed {
                        dispense_uid,
                        site_uid,
                        medication_code,
                        batch_uid,
                        quantity,
                        ..
                    }) => {
                        let res = db
                            .adjust_stock_atomic(AdjustStockInput {
                                country_code: country_code.clone(),
                                site_uid,
                                actor_uid: "SYSTEM".to_string(),
                                batch_uid,
                                item_code: medication_code,
                                movement_type: "PHARMACY_DISPENSE".to_string(),
                                quantity_delta: -quantity,
                                reference_uid: Some(dispense_uid),
                            })
                            .await;
                        if let Err(err) = res {
                            error!("failed to deduct inventory on MedicationDispensed: {err}");
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
    }
}

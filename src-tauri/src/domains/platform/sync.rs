use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::platform::audit::AuditService;
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct SyncQueueEntry {
    pub id: String,
    pub site_uid: String,
    pub domain: String,
    pub resource_type: String,
    pub resource_id: String,
    pub operation: String,
    pub lamport_clock: i64,
    pub payload_json: String,
    pub status: String,
    pub conflict_server_json: Option<String>,
    pub retry_count: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct SyncCheckpoint {
    pub site_uid: String,
    pub last_lamport_clock: i64,
    pub last_bundle_id: Option<String>,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSummary {
    pub site_uid: String,
    pub pending_count: i64,
    pub synced_count: i64,
    pub conflict_count: i64,
    pub failed_count: i64,
    pub checkpoint: Option<SyncCheckpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "strategy", content = "mergedPayload")]
pub enum ConflictResolutionStrategy {
    KeepLocal,
    AcceptServer,
    MergeManual(serde_json::Value),
}

/// Manages `sync_event_queue` states, delta checkpoints, and clinical conflict reconciliation.
pub struct SyncService;

impl SyncService {
    pub async fn list_pending(
        db: &Database,
        site_uid: &str,
        limit: i64,
    ) -> AppResult<Vec<SyncQueueEntry>> {
        CanonicalUid::parse(site_uid)?;
        let capped = limit.clamp(1, 500);
        let rows = sqlx::query_as(
            r#"
            SELECT id, site_uid, domain, resource_type, resource_id, operation,
                   lamport_clock, payload_json, status, conflict_server_json,
                   retry_count, last_error, created_at, synced_at
            FROM sync_event_queue
            WHERE site_uid = ?1 AND status = 'PENDING'
            ORDER BY lamport_clock ASC
            LIMIT ?2
            "#,
        )
        .bind(site_uid)
        .bind(capped)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    pub async fn list_conflicts(db: &Database, site_uid: &str) -> AppResult<Vec<SyncQueueEntry>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT id, site_uid, domain, resource_type, resource_id, operation,
                   lamport_clock, payload_json, status, conflict_server_json,
                   retry_count, last_error, created_at, synced_at
            FROM sync_event_queue
            WHERE site_uid = ?1 AND status = 'CONFLICT'
            ORDER BY lamport_clock ASC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    /// Marks batched queue items as `SYNCED` and advances the site's delta checkpoint.
    pub async fn mark_synced(
        db: &Database,
        site_uid: &str,
        queue_ids: &[String],
        bundle_id: &str,
    ) -> AppResult<usize> {
        CanonicalUid::parse(site_uid)?;
        if queue_ids.is_empty() {
            return Ok(0);
        }

        let mut tx = db.pool().begin().await?;
        let mut updated = 0_usize;
        let mut max_clock = 0_i64;

        for qid in queue_ids {
            let row_clock: Option<i64> = sqlx::query_scalar(
                r#"
                UPDATE sync_event_queue
                SET status = 'SYNCED',
                    last_error = NULL,
                    synced_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                WHERE id = ?1 AND site_uid = ?2
                RETURNING lamport_clock
                "#,
            )
            .bind(qid)
            .bind(site_uid)
            .fetch_optional(&mut *tx)
            .await?;

            if let Some(clk) = row_clock {
                updated += 1;
                if clk > max_clock {
                    max_clock = clk;
                }
            }
        }

        sqlx::query(
            r#"
            INSERT INTO sync_checkpoints (site_uid, last_lamport_clock, last_bundle_id, last_synced_at)
            VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            ON CONFLICT(site_uid) DO UPDATE SET
                last_lamport_clock = MAX(sync_checkpoints.last_lamport_clock, excluded.last_lamport_clock),
                last_bundle_id = excluded.last_bundle_id,
                last_synced_at = excluded.last_synced_at
            "#,
        )
        .bind(site_uid)
        .bind(max_clock)
        .bind(bundle_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(updated)
    }

    /// Marks an entry as `CONFLICT` (HTTP 409) while preserving the server payload for human reconciliation.
    pub async fn mark_conflict(
        db: &Database,
        queue_id: &str,
        server_payload: serde_json::Value,
        error_msg: &str,
    ) -> AppResult<()> {
        let server_str = serde_json::to_string(&server_payload)?;
        let res = sqlx::query(
            r#"
            UPDATE sync_event_queue
            SET status = 'CONFLICT',
                conflict_server_json = ?1,
                retry_count = retry_count + 1,
                last_error = ?2
            WHERE id = ?3
            "#,
        )
        .bind(&server_str)
        .bind(error_msg)
        .bind(queue_id)
        .execute(db.pool())
        .await?;

        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "sync queue entry '{queue_id}' not found"
            )));
        }
        Ok(())
    }

    pub async fn mark_failed(db: &Database, queue_id: &str, error_msg: &str) -> AppResult<()> {
        let res = sqlx::query(
            r#"
            UPDATE sync_event_queue
            SET status = 'FAILED',
                retry_count = retry_count + 1,
                last_error = ?1
            WHERE id = ?2
            "#,
        )
        .bind(error_msg)
        .bind(queue_id)
        .execute(db.pool())
        .await?;

        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "sync queue entry '{queue_id}' not found"
            )));
        }
        Ok(())
    }

    /// Reconciles a `CONFLICT` entry using the clinician/admin chosen resolution strategy.
    pub async fn resolve_conflict(
        db: &Database,
        actor_uid: &str,
        queue_id: &str,
        strategy: ConflictResolutionStrategy,
    ) -> AppResult<SyncQueueEntry> {
        let entry: SyncQueueEntry = sqlx::query_as(
            r#"
            SELECT id, site_uid, domain, resource_type, resource_id, operation,
                   lamport_clock, payload_json, status, conflict_server_json,
                   retry_count, last_error, created_at, synced_at
            FROM sync_event_queue
            WHERE id = ?1
            "#,
        )
        .bind(queue_id)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("sync queue entry '{queue_id}' not found")))?;

        if entry.status != "CONFLICT" {
            return Err(AppError::Conflict(format!(
                "sync entry '{queue_id}' is in status '{}', expected 'CONFLICT'",
                entry.status
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        let new_clock = mutation.lamport_clock();

        match &strategy {
            ConflictResolutionStrategy::KeepLocal => {
                sqlx::query(
                    r#"
                    UPDATE sync_event_queue
                    SET status = 'PENDING',
                        lamport_clock = ?1,
                        conflict_server_json = NULL,
                        last_error = NULL
                    WHERE id = ?2
                    "#,
                )
                .bind(new_clock)
                .bind(queue_id)
                .execute(&mut **mutation.tx())
                .await?;
            }
            ConflictResolutionStrategy::AcceptServer => {
                let server_json = entry
                    .conflict_server_json
                    .clone()
                    .unwrap_or_else(|| entry.payload_json.clone());
                sqlx::query(
                    r#"
                    UPDATE sync_event_queue
                    SET status = 'SYNCED',
                        payload_json = ?1,
                        conflict_server_json = NULL,
                        last_error = NULL,
                        synced_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                    WHERE id = ?2
                    "#,
                )
                .bind(server_json)
                .bind(queue_id)
                .execute(&mut **mutation.tx())
                .await?;
            }
            ConflictResolutionStrategy::MergeManual(merged) => {
                let merged_str = serde_json::to_string(merged)?;
                sqlx::query(
                    r#"
                    UPDATE sync_event_queue
                    SET status = 'PENDING',
                        payload_json = ?1,
                        lamport_clock = ?2,
                        conflict_server_json = NULL,
                        last_error = NULL
                    WHERE id = ?3
                    "#,
                )
                .bind(merged_str)
                .bind(new_clock)
                .bind(queue_id)
                .execute(&mut **mutation.tx())
                .await?;
            }
        }

        mutation.commit().await?;

        let strategy_label = match &strategy {
            ConflictResolutionStrategy::KeepLocal => "KEEP_LOCAL",
            ConflictResolutionStrategy::AcceptServer => "ACCEPT_SERVER",
            ConflictResolutionStrategy::MergeManual(_) => "MERGE_MANUAL",
        };

        AuditService::log_system_event(
            db,
            &entry.site_uid,
            actor_uid,
            DomainKind::Platform,
            "SYNC_CONFLICT_RESOLVED",
            &entry.resource_type,
            &entry.resource_id,
            serde_json::json!({
                "queue_id": queue_id,
                "strategy": strategy_label,
            }),
        )
        .await?;

        if !matches!(strategy, ConflictResolutionStrategy::AcceptServer) {
            let domain = match entry.domain.as_str() {
                "EHR" => DomainKind::Ehr,
                "ERP" => DomainKind::Erp,
                "NGO" => DomainKind::Ngo,
                _ => DomainKind::Platform,
            };
            db.event_bus().publish(DomainEvent::SyncRequired {
                queue_id: entry.id.clone(),
                site_uid: entry.site_uid.clone(),
                domain,
                resource_type: entry.resource_type.clone(),
                resource_id: entry.resource_id.clone(),
                lamport_clock: new_clock,
            });
        }

        sqlx::query_as(
            r#"
            SELECT id, site_uid, domain, resource_type, resource_id, operation,
                   lamport_clock, payload_json, status, conflict_server_json,
                   retry_count, last_error, created_at, synced_at
            FROM sync_event_queue
            WHERE id = ?1
            "#,
        )
        .bind(queue_id)
        .fetch_one(db.pool())
        .await
        .map_err(AppError::from)
    }

    pub async fn get_sync_summary(db: &Database, site_uid: &str) -> AppResult<SyncSummary> {
        CanonicalUid::parse(site_uid)?;

        let pending_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_event_queue WHERE site_uid = ?1 AND status = 'PENDING'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let synced_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_event_queue WHERE site_uid = ?1 AND status = 'SYNCED'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let conflict_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_event_queue WHERE site_uid = ?1 AND status = 'CONFLICT'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let failed_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_event_queue WHERE site_uid = ?1 AND status = 'FAILED'",
        )
        .bind(site_uid)
        .fetch_one(db.pool())
        .await?;

        let checkpoint: Option<SyncCheckpoint> = sqlx::query_as(
            "SELECT site_uid, last_lamport_clock, last_bundle_id, last_synced_at FROM sync_checkpoints WHERE site_uid = ?1",
        )
        .bind(site_uid)
        .fetch_optional(db.pool())
        .await?;

        Ok(SyncSummary {
            site_uid: site_uid.to_string(),
            pending_count,
            synced_count,
            conflict_count,
            failed_count,
            checkpoint,
        })
    }
}

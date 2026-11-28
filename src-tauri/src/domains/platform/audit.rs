use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AuditEntry {
    pub seq_id: i64,
    pub id: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub domain: String,
    pub action: String,
    pub resource_type: String,
    pub resource_uid: String,
    pub lamport_clock: i64,
    pub prev_hash: String,
    pub entry_hash: String,
    pub details_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditQueryFilter {
    pub site_uid: Option<String>,
    pub actor_uid: Option<String>,
    pub domain: Option<String>,
    pub resource_type: Option<String>,
    pub resource_uid: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditChainReport {
    pub total_entries: usize,
    pub valid: bool,
    pub broken_at_seq_id: Option<i64>,
}

/// Cryptographically chained, immutable PHI access and system audit logger.
pub struct AuditService;

impl AuditService {
    /// Logs a read-only PHI access event (e.g., opening a patient chart or exporting records).
    #[allow(clippy::too_many_arguments)]
    pub async fn log_phi_access(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        action: &str,
        resource_type: &str,
        resource_uid: &str,
        details: serde_json::Value,
    ) -> AppResult<String> {
        Self::log_system_event(
            db,
            site_uid,
            actor_uid,
            DomainKind::Ehr,
            action,
            resource_type,
            resource_uid,
            details,
        )
        .await
    }

    /// Appends a cryptographically chained entry to `audit_ledger` atomically.
    #[allow(clippy::too_many_arguments)]
    pub async fn log_system_event(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        domain: DomainKind,
        action: &str,
        resource_type: &str,
        resource_uid: &str,
        details: serde_json::Value,
    ) -> AppResult<String> {
        CanonicalUid::parse(site_uid)?;
        if actor_uid != "SYSTEM" {
            CanonicalUid::parse(actor_uid)?;
        }

        let mut tx = db.pool().begin().await?;
        let lamport_clock: i64 = sqlx::query_scalar(
            "UPDATE lamport_state SET current_clock = current_clock + 1 WHERE id = 1 RETURNING current_clock",
        )
        .fetch_one(&mut *tx)
        .await?;

        let audit_id = Uuid::new_v4().to_string();
        let details_str = serde_json::to_string(&details)?;

        let prev_hash: String = sqlx::query_scalar(
            "SELECT entry_hash FROM audit_ledger ORDER BY seq_id DESC LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or_else(|| "0".repeat(64));

        let entry_hash = compute_chain_hash(
            &prev_hash,
            &audit_id,
            site_uid,
            actor_uid,
            domain.as_str(),
            action,
            resource_type,
            resource_uid,
            lamport_clock,
            &details_str,
        );

        sqlx::query(
            r#"
            INSERT INTO audit_ledger (
                id, site_uid, actor_uid, domain, action, resource_type,
                resource_uid, lamport_clock, prev_hash, entry_hash, details_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            "#,
        )
        .bind(&audit_id)
        .bind(site_uid)
        .bind(actor_uid)
        .bind(domain.as_str())
        .bind(action)
        .bind(resource_type)
        .bind(resource_uid)
        .bind(lamport_clock)
        .bind(&prev_hash)
        .bind(&entry_hash)
        .bind(&details_str)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(audit_id)
    }

    pub async fn query_logs(
        db: &Database,
        filter: AuditQueryFilter,
    ) -> AppResult<Vec<AuditEntry>> {
        let limit = filter.limit.unwrap_or(100).clamp(1, 500);
        let rows = sqlx::query_as(
            r#"
            SELECT seq_id, id, site_uid, actor_uid, domain, action, resource_type,
                   resource_uid, lamport_clock, prev_hash, entry_hash, details_json, created_at
            FROM audit_ledger
            WHERE (?1 IS NULL OR site_uid = ?1)
              AND (?2 IS NULL OR actor_uid = ?2)
              AND (?3 IS NULL OR domain = ?3)
              AND (?4 IS NULL OR resource_type = ?4)
              AND (?5 IS NULL OR resource_uid = ?5)
            ORDER BY seq_id DESC
            LIMIT ?6
            "#,
        )
        .bind(filter.site_uid)
        .bind(filter.actor_uid)
        .bind(filter.domain)
        .bind(filter.resource_type)
        .bind(filter.resource_uid)
        .bind(limit)
        .fetch_all(db.pool())
        .await?;

        Ok(rows)
    }

    /// Walks the entire `audit_ledger` in sequence order and verifies every SHA-256 hash link.
    pub async fn verify_hash_chain(db: &Database) -> AppResult<AuditChainReport> {
        let rows: Vec<AuditEntry> = sqlx::query_as(
            r#"
            SELECT seq_id, id, site_uid, actor_uid, domain, action, resource_type,
                   resource_uid, lamport_clock, prev_hash, entry_hash, details_json, created_at
            FROM audit_ledger
            ORDER BY seq_id ASC
            "#,
        )
        .fetch_all(db.pool())
        .await?;

        let mut expected_prev = "0".repeat(64);
        for row in &rows {
            if row.prev_hash != expected_prev {
                return Ok(AuditChainReport {
                    total_entries: rows.len(),
                    valid: false,
                    broken_at_seq_id: Some(row.seq_id),
                });
            }

            let recomputed = compute_chain_hash(
                &row.prev_hash,
                &row.id,
                &row.site_uid,
                &row.actor_uid,
                &row.domain,
                &row.action,
                &row.resource_type,
                &row.resource_uid,
                row.lamport_clock,
                &row.details_json,
            );

            if recomputed != row.entry_hash {
                return Ok(AuditChainReport {
                    total_entries: rows.len(),
                    valid: false,
                    broken_at_seq_id: Some(row.seq_id),
                });
            }

            expected_prev = row.entry_hash.clone();
        }

        Ok(AuditChainReport {
            total_entries: rows.len(),
            valid: true,
            broken_at_seq_id: None,
        })
    }

    /// Ensures a single audit record exists (utility helper for compliance checks).
    pub async fn get_by_id(db: &Database, audit_id: &str) -> AppResult<AuditEntry> {
        sqlx::query_as(
            r#"
            SELECT seq_id, id, site_uid, actor_uid, domain, action, resource_type,
                   resource_uid, lamport_clock, prev_hash, entry_hash, details_json, created_at
            FROM audit_ledger
            WHERE id = ?1
            "#,
        )
        .bind(audit_id)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("audit entry '{audit_id}' not found")))
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_chain_hash(
    prev_hash: &str,
    audit_id: &str,
    site_uid: &str,
    actor_uid: &str,
    domain: &str,
    action: &str,
    resource_type: &str,
    resource_uid: &str,
    lamport_clock: i64,
    details_json: &str,
) -> String {
    let mut hasher = Sha256::new();
    for part in [
        prev_hash,
        audit_id,
        site_uid,
        actor_uid,
        domain,
        action,
        resource_type,
        resource_uid,
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"|");
    }
    hasher.update(lamport_clock.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(details_json.as_bytes());

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

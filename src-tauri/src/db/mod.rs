pub mod uid;

use std::fmt::Write as _;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Sqlite, SqlitePool, Transaction};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::db::uid::{next_uid_in_tx, CanonicalUid};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind, EventBus};

const SQLCIPHER_KEYRING_SERVICE: &str = "org.zarishhealth.ecosystem";
const SQLCIPHER_KEYRING_ACCOUNT: &str = "zarish.db.master_key.v1";

/// Resolves or provisions a 256-bit (64-hex-char) SQLCipher database master key.
/// Precedence:
/// 1. `ZARISH_DB_KEY_HEX` environment variable (64 hex chars — headless/CI deployments)
/// 2. Native OS Credential Vault (`keyring-rs` — desktop/mobile field devices)
/// 3. Ephemeral 256-bit CSPRNG key for in-memory or temporary test databases when keyring is unavailable.
pub fn resolve_or_provision_db_key(is_ephemeral: bool) -> AppResult<String> {
    if let Ok(env_key) = std::env::var("ZARISH_DB_KEY_HEX") {
        let trimmed = env_key.trim();
        if is_valid_hex_key_256(trimmed) {
            return Ok(trimmed.to_ascii_lowercase());
        }
        return Err(AppError::Crypto(
            "ZARISH_DB_KEY_HEX must be exactly 64 hexadecimal characters (256 bits)".to_string(),
        ));
    }

    if !is_ephemeral {
        if let Ok(entry) = keyring::Entry::new(SQLCIPHER_KEYRING_SERVICE, SQLCIPHER_KEYRING_ACCOUNT)
        {
            if let Ok(existing) = entry.get_password() {
                let trimmed = existing.trim();
                if is_valid_hex_key_256(trimmed) {
                    return Ok(trimmed.to_ascii_lowercase());
                }
            }
            let generated = generate_random_hex_key_256();
            if entry.set_password(&generated).is_ok() {
                return Ok(generated);
            }
        }
    }

    Ok(generate_random_hex_key_256())
}

fn generate_random_hex_key_256() -> String {
    let mut raw = [0u8; 32];
    OsRng.fill_bytes(&mut raw);
    let mut hex = String::with_capacity(64);
    for b in raw {
        let _ = write!(&mut hex, "{b:02x}");
    }
    raw.zeroize();
    hex
}

fn is_valid_hex_key_256(candidate: &str) -> bool {
    candidate.len() == 64 && candidate.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SyncOperation {
    Create,
    Update,
    Delete,
}

impl SyncOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "CREATE",
            Self::Update => "UPDATE",
            Self::Delete => "DELETE",
        }
    }
}

/// Metadata required to atomically record a mutation in `sync_event_queue` and `audit_ledger`.
pub struct MutationRecord<'a> {
    pub site_uid: &'a str,
    pub actor_uid: &'a str,
    pub domain: DomainKind,
    pub action: &'a str,
    pub resource_type: &'a str,
    pub resource_id: &'a str,
    pub operation: SyncOperation,
    pub payload_json: &'a serde_json::Value,
    pub audit_details_json: &'a serde_json::Value,
}

/// Input DTO for registering a patient atomically.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterPatientInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub national_or_camp_id: Option<String>,
    pub given_name: String,
    pub family_name: String,
    pub gender: String,
    pub birth_date: String,
    pub phone: Option<String>,
    pub biometric_hash: Option<String>,
    pub fhir_json: serde_json::Value,
}

/// Input DTO for recording a medication dispense atomically.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispenseMedicationInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub medication_request_uid: String,
    pub medication_code: String,
    pub batch_uid: String,
    pub quantity_dispensed: i64,
    pub fhir_json: serde_json::Value,
}

/// Input DTO for adjusting site inventory batch stock atomically.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdjustStockInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub batch_uid: String,
    pub item_code: String,
    pub movement_type: String,
    pub quantity_delta: i64,
    pub reference_uid: Option<String>,
}

/// Authoritative local SQLCipher-encrypted SQLite (`zarish.db`) persistence engine
/// with WAL mode, atomic Lamport-clocked `sync_event_queue`, chained `audit_ledger`, and `EventBus`.
#[derive(Debug, Clone)]
pub struct Database {
    pool: SqlitePool,
    event_bus: EventBus,
    encrypted_at_rest: bool,
}

impl Database {
    /// Connects to a SQLCipher-encrypted SQLite database file on disk using the OS keyring master key.
    pub async fn connect_path(db_path: &Path, event_bus: EventBus) -> AppResult<Self> {
        let is_temp = db_path.starts_with(std::env::temp_dir());
        let mut key_hex = resolve_or_provision_db_key(is_temp)?;
        let res = Self::connect_path_with_key(db_path, &key_hex, event_bus).await;
        key_hex.zeroize();
        res
    }

    /// Connects to a SQLite database file on disk with an explicit 256-bit hex SQLCipher key.
    pub async fn connect_path_with_key(
        db_path: &Path,
        key_hex: &str,
        event_bus: EventBus,
    ) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }
        let url = format!("sqlite://{}", db_path.to_string_lossy());
        Self::connect_url_with_key(&url, Some(key_hex), event_bus).await
    }

    /// Connects to a SQLite URL, applies SQLCipher encryption (when non-memory),
    /// configures WAL + `synchronous=NORMAL`, and runs embedded migrations.
    pub async fn connect_url(database_url: &str, event_bus: EventBus) -> AppResult<Self> {
        let is_memory = database_url.contains(":memory:");
        if is_memory {
            return Self::connect_url_with_key(database_url, None, event_bus).await;
        }
        let mut key_hex = resolve_or_provision_db_key(true)?;
        let res = Self::connect_url_with_key(database_url, Some(&key_hex), event_bus).await;
        key_hex.zeroize();
        res
    }

    /// Connects to a SQLite URL with optional 256-bit SQLCipher hex key applied to every pooled connection.
    pub async fn connect_url_with_key(
        database_url: &str,
        sqlcipher_key_hex: Option<&str>,
        event_bus: EventBus,
    ) -> AppResult<Self> {
        let is_memory = database_url.contains(":memory:");
        let mut options = SqliteConnectOptions::from_str(database_url)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        let encrypted_at_rest = if let Some(key_hex) = sqlcipher_key_hex {
            if !is_valid_hex_key_256(key_hex) {
                return Err(AppError::Crypto(
                    "SQLCipher key must be exactly 64 hexadecimal characters".to_string(),
                ));
            }
            options = options
                .pragma("key", format!("\"x'{key_hex}'\""))
                .pragma("cipher_compatibility", "4")
                .pragma("cipher_memory_security", "ON");
            !is_memory
        } else {
            false
        };

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await?;

        // Fail-closed key verification before running migrations
        let _schema_check: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master")
            .fetch_one(&pool)
            .await
            .map_err(|e| {
                AppError::Crypto(format!(
                    "failed to unlock SQLCipher database (wrong key or corrupted file): {e}"
                ))
            })?;

        sqlx::query("PRAGMA journal_mode = WAL;")
            .execute(&pool)
            .await?;
        sqlx::query("PRAGMA synchronous = NORMAL;")
            .execute(&pool)
            .await?;

        sqlx::migrate!("./migrations").run(&pool).await?;

        let active_mode: String = sqlx::query_scalar("PRAGMA journal_mode;")
            .fetch_one(&pool)
            .await?;

        if !is_memory && !active_mode.eq_ignore_ascii_case("wal") {
            return Err(AppError::Validation(format!(
                "expected SQLite WAL mode, found '{active_mode}'"
            )));
        }

        Ok(Self {
            pool,
            event_bus,
            encrypted_at_rest,
        })
    }

    pub fn is_encrypted_at_rest(&self) -> bool {
        self.encrypted_at_rest
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn event_bus(&self) -> &EventBus {
        &self.event_bus
    }

    pub async fn journal_mode(&self) -> AppResult<String> {
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode;")
            .fetch_one(&self.pool)
            .await?;
        Ok(mode)
    }

    pub async fn current_lamport_clock(&self) -> AppResult<i64> {
        let clock: i64 = sqlx::query_scalar("SELECT current_clock FROM lamport_state WHERE id = 1")
            .fetch_one(&self.pool)
            .await?;
        Ok(clock)
    }

    /// Begins an atomic database transaction and increments the monotonic Lamport clock.
    /// Any `DomainEvent`s recorded inside the `AtomicMutation` are published to the `EventBus`
    /// only after the SQLite transaction commits cleanly.
    pub async fn begin_atomic(&self) -> AppResult<AtomicMutation<'_>> {
        let mut tx = self.pool.begin().await?;
        let lamport_clock: i64 = sqlx::query_scalar(
            "UPDATE lamport_state SET current_clock = current_clock + 1 WHERE id = 1 RETURNING current_clock",
        )
        .fetch_one(&mut *tx)
        .await?;

        Ok(AtomicMutation {
            tx,
            lamport_clock,
            event_bus: &self.event_bus,
            pending_events: Vec::new(),
        })
    }

    /// Registers a patient in `ehr_patients`, records `sync_event_queue` + `audit_ledger`,
    /// and broadcasts `DomainEvent::PatientRegistered` + `DomainEvent::SyncRequired` atomically.
    pub async fn register_patient_atomic(
        &self,
        input: RegisterPatientInput,
    ) -> AppResult<(CanonicalUid, i64)> {
        CanonicalUid::parse(&input.site_uid)?;
        validate_actor_uid(&input.actor_uid)?;

        let mut mutation = self.begin_atomic().await?;
        let patient_uid = mutation.next_uid(&input.country_code, "PAT").await?;
        let phonetic_key = compute_phonetic_key(&input.given_name, &input.family_name);
        let fhir_str = serde_json::to_string(&input.fhir_json)?;
        let clock = mutation.lamport_clock();

        sqlx::query(
            r#"
            INSERT INTO ehr_patients (
                uid, site_uid, national_or_camp_id, given_name, family_name,
                phonetic_key, gender, birth_date, phone, biometric_hash,
                fhir_json, lamport_clock
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
        )
        .bind(patient_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.national_or_camp_id)
        .bind(&input.given_name)
        .bind(&input.family_name)
        .bind(&phonetic_key)
        .bind(&input.gender)
        .bind(&input.birth_date)
        .bind(&input.phone)
        .bind(&input.biometric_hash)
        .bind(&fhir_str)
        .bind(clock)
        .execute(&mut **mutation.tx())
        .await?;

        let full_name = format!("{} {}", input.given_name.trim(), input.family_name.trim());
        let audit_details = serde_json::json!({
            "full_name": full_name,
            "gender": input.gender,
            "birth_date": input.birth_date,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "PATIENT_REGISTER",
                    resource_type: "Patient",
                    resource_id: patient_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &input.fhir_json,
                    audit_details_json: &audit_details,
                },
                Some(DomainEvent::PatientRegistered {
                    patient_uid: patient_uid.to_string(),
                    site_uid: input.site_uid.clone(),
                    full_name,
                    lamport_clock: clock,
                }),
            )
            .await?;

        let committed_clock = mutation.commit().await?;
        Ok((patient_uid, committed_clock))
    }

    /// Dispenses a medication in `ehr_medication_dispenses`, writes sync + audit records,
    /// and emits `DomainEvent::MedicationDispensed` atomically.
    pub async fn dispense_medication_atomic(
        &self,
        input: DispenseMedicationInput,
    ) -> AppResult<(CanonicalUid, i64)> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        CanonicalUid::parse(&input.medication_request_uid)?;
        CanonicalUid::parse(&input.batch_uid)?;
        validate_actor_uid(&input.actor_uid)?;

        if input.quantity_dispensed <= 0 {
            return Err(AppError::Validation(
                "quantity_dispensed must be greater than zero".to_string(),
            ));
        }

        let mut mutation = self.begin_atomic().await?;
        let dispense_uid = mutation.next_uid(&input.country_code, "DISP").await?;
        let fhir_str = serde_json::to_string(&input.fhir_json)?;
        let clock = mutation.lamport_clock();

        sqlx::query(
            r#"
            INSERT INTO ehr_medication_dispenses (
                uid, site_uid, patient_uid, medication_request_uid, dispenser_uid,
                medication_code, batch_uid, quantity_dispensed, fhir_json, dispensed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            "#,
        )
        .bind(dispense_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.medication_request_uid)
        .bind(&input.actor_uid)
        .bind(&input.medication_code)
        .bind(&input.batch_uid)
        .bind(input.quantity_dispensed)
        .bind(&fhir_str)
        .execute(&mut **mutation.tx())
        .await?;

        let audit_details = serde_json::json!({
            "medication_code": input.medication_code,
            "batch_uid": input.batch_uid,
            "quantity_dispensed": input.quantity_dispensed,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "MEDICATION_DISPENSE",
                    resource_type: "MedicationDispense",
                    resource_id: dispense_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &input.fhir_json,
                    audit_details_json: &audit_details,
                },
                Some(DomainEvent::MedicationDispensed {
                    dispense_uid: dispense_uid.to_string(),
                    medication_request_uid: input.medication_request_uid,
                    patient_uid: input.patient_uid,
                    site_uid: input.site_uid,
                    medication_code: input.medication_code,
                    batch_uid: input.batch_uid,
                    quantity: input.quantity_dispensed,
                    lamport_clock: clock,
                }),
            )
            .await?;

        let committed_clock = mutation.commit().await?;
        Ok((dispense_uid, committed_clock))
    }

    /// Adjusts an inventory batch balance atomically, logging `erp_stock_movements`,
    /// `sync_event_queue`, `audit_ledger`, and broadcasting `DomainEvent::StockAdjusted`.
    pub async fn adjust_stock_atomic(
        &self,
        input: AdjustStockInput,
    ) -> AppResult<(CanonicalUid, i64)> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.batch_uid)?;
        validate_actor_uid(&input.actor_uid)?;

        let mut mutation = self.begin_atomic().await?;
        let movement_uid = mutation.next_uid(&input.country_code, "MOV").await?;
        let clock = mutation.lamport_clock();

        let current_qty: Option<i64> = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1 AND site_uid = ?2",
        )
        .bind(&input.batch_uid)
        .bind(&input.site_uid)
        .fetch_optional(&mut **mutation.tx())
        .await?;

        let existing = current_qty.ok_or_else(|| {
            AppError::NotFound(format!(
                "inventory batch '{}' not found at site '{}'",
                input.batch_uid, input.site_uid
            ))
        })?;

        let new_qty = existing + input.quantity_delta;
        if new_qty < 0 {
            return Err(AppError::Conflict(format!(
                "insufficient stock in batch '{}': available {}, requested delta {}",
                input.batch_uid, existing, input.quantity_delta
            )));
        }

        sqlx::query(
            r#"
            UPDATE erp_inventory_batches
            SET quantity_on_hand = ?1,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?2 AND site_uid = ?3
            "#,
        )
        .bind(new_qty)
        .bind(&input.batch_uid)
        .bind(&input.site_uid)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query(
            r#"
            INSERT INTO erp_stock_movements (
                uid, site_uid, batch_uid, movement_type, quantity_delta, reference_uid, actor_uid
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )
        .bind(movement_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.batch_uid)
        .bind(&input.movement_type)
        .bind(input.quantity_delta)
        .bind(&input.reference_uid)
        .bind(&input.actor_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "movement_uid": movement_uid.as_str(),
            "site_uid": input.site_uid,
            "batch_uid": input.batch_uid,
            "item_code": input.item_code,
            "movement_type": input.movement_type,
            "quantity_delta": input.quantity_delta,
            "quantity_after": new_qty,
            "reference_uid": input.reference_uid,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "STOCK_ADJUST",
                    resource_type: "StockMovement",
                    resource_id: movement_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                Some(DomainEvent::StockAdjusted {
                    movement_uid: movement_uid.to_string(),
                    site_uid: input.site_uid,
                    batch_uid: input.batch_uid,
                    item_code: input.item_code,
                    quantity_delta: input.quantity_delta,
                    lamport_clock: clock,
                }),
            )
            .await?;

        let committed_clock = mutation.commit().await?;
        Ok((movement_uid, committed_clock))
    }
}

/// Scoped unit-of-work wrapping a SQLite transaction, an incremented Lamport clock,
/// and deferred `DomainEvent` broadcasts fired strictly upon commit.
pub struct AtomicMutation<'a> {
    tx: Transaction<'a, Sqlite>,
    lamport_clock: i64,
    event_bus: &'a EventBus,
    pending_events: Vec<DomainEvent>,
}

impl<'a> AtomicMutation<'a> {
    pub fn tx(&mut self) -> &mut Transaction<'a, Sqlite> {
        &mut self.tx
    }

    pub fn lamport_clock(&self) -> i64 {
        self.lamport_clock
    }

    pub async fn next_uid(
        &mut self,
        country_code: &str,
        entity_type: &str,
    ) -> AppResult<CanonicalUid> {
        next_uid_in_tx(&mut self.tx, country_code, entity_type).await
    }

    /// Writes a mutation to `sync_event_queue`, appends a cryptographically chained record
    /// to `audit_ledger`, and queues the domain event + `SyncRequired` event for post-commit broadcast.
    pub async fn record_mutation(
        &mut self,
        record: MutationRecord<'_>,
        domain_event: Option<DomainEvent>,
    ) -> AppResult<String> {
        CanonicalUid::parse(record.site_uid)?;
        CanonicalUid::parse(record.resource_id)?;
        validate_actor_uid(record.actor_uid)?;

        let queue_id = Uuid::new_v4().to_string();
        let audit_id = Uuid::new_v4().to_string();
        let payload_str = serde_json::to_string(record.payload_json)?;
        let audit_details_str = serde_json::to_string(record.audit_details_json)?;

        sqlx::query(
            r#"
            INSERT INTO sync_event_queue (
                id, site_uid, domain, resource_type, resource_id,
                operation, lamport_clock, payload_json, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'PENDING')
            "#,
        )
        .bind(&queue_id)
        .bind(record.site_uid)
        .bind(record.domain.as_str())
        .bind(record.resource_type)
        .bind(record.resource_id)
        .bind(record.operation.as_str())
        .bind(self.lamport_clock)
        .bind(&payload_str)
        .execute(&mut *self.tx)
        .await?;

        let prev_hash: String = sqlx::query_scalar(
            "SELECT entry_hash FROM audit_ledger ORDER BY seq_id DESC LIMIT 1",
        )
        .fetch_optional(&mut *self.tx)
        .await?
        .unwrap_or_else(|| "0".repeat(64));

        let entry_hash = compute_audit_hash(
            &prev_hash,
            &audit_id,
            record.site_uid,
            record.actor_uid,
            record.domain,
            record.action,
            record.resource_type,
            record.resource_id,
            self.lamport_clock,
            &audit_details_str,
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
        .bind(record.site_uid)
        .bind(record.actor_uid)
        .bind(record.domain.as_str())
        .bind(record.action)
        .bind(record.resource_type)
        .bind(record.resource_id)
        .bind(self.lamport_clock)
        .bind(&prev_hash)
        .bind(&entry_hash)
        .bind(&audit_details_str)
        .execute(&mut *self.tx)
        .await?;

        if let Some(evt) = domain_event {
            self.pending_events.push(evt);
        }

        self.pending_events.push(DomainEvent::SyncRequired {
            queue_id: queue_id.clone(),
            site_uid: record.site_uid.to_string(),
            domain: record.domain,
            resource_type: record.resource_type.to_string(),
            resource_id: record.resource_id.to_string(),
            lamport_clock: self.lamport_clock,
        });

        Ok(queue_id)
    }

    /// Commits the SQLite transaction and broadcasts all queued `DomainEvent`s.
    pub async fn commit(self) -> AppResult<i64> {
        self.tx.commit().await?;
        for event in self.pending_events {
            self.event_bus.publish(event);
        }
        Ok(self.lamport_clock)
    }
}

fn validate_actor_uid(actor_uid: &str) -> AppResult<()> {
    if actor_uid == "SYSTEM" || CanonicalUid::is_valid(actor_uid) {
        return Ok(());
    }
    Err(AppError::InvalidUid(
        actor_uid.to_string(),
        "actor_uid must be 'SYSTEM' or a canonical ZH-{CC}-{TYPE}-{NNNNNN} UID".to_string(),
    ))
}

#[allow(clippy::too_many_arguments)]
fn compute_audit_hash(
    prev_hash: &str,
    audit_id: &str,
    site_uid: &str,
    actor_uid: &str,
    domain: DomainKind,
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
        domain.as_str(),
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

/// Computes a lightweight phonetic search key for offline `< 15ms` fuzzy patient lookup.
pub fn compute_phonetic_key(given_name: &str, family_name: &str) -> String {
    let combined = format!("{given_name} {family_name}").to_ascii_uppercase();
    let mut out = String::with_capacity(combined.len());
    let mut prev: Option<char> = None;

    for ch in combined.chars() {
        if !ch.is_ascii_alphabetic() {
            continue;
        }
        let mapped = match ch {
            'A' | 'E' | 'I' | 'O' | 'U' | 'H' | 'W' | 'Y' => continue,
            'B' | 'F' | 'P' | 'V' => '1',
            'C' | 'G' | 'J' | 'K' | 'Q' | 'S' | 'X' | 'Z' => '2',
            'D' | 'T' => '3',
            'L' => '4',
            'M' | 'N' => '5',
            'R' => '6',
            _ => continue,
        };
        if prev != Some(mapped) {
            out.push(mapped);
            prev = Some(mapped);
        }
    }

    if out.is_empty() {
        combined.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tokio::sync::broadcast::error::TryRecvError;

    struct TempDbFile {
        path: PathBuf,
    }

    impl TempDbFile {
        fn new(name: &str) -> Self {
            let file_name = format!("zarish_test_{}_{}.db", name, Uuid::new_v4());
            let path = std::env::temp_dir().join(file_name);
            Self { path }
        }
    }

    impl Drop for TempDbFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            let wal = PathBuf::from(format!("{}-wal", self.path.display()));
            let shm = PathBuf::from(format!("{}-shm", self.path.display()));
            let _ = std::fs::remove_file(wal);
            let _ = std::fs::remove_file(shm);
        }
    }

    #[tokio::test]
    async fn wal_mode_and_immutable_audit_triggers_are_enforced() {
        let temp = TempDbFile::new("wal_init");
        let bus = EventBus::new(64);
        let db = Database::connect_path(&temp.path, bus)
            .await
            .expect("connect disk db");

        let mode = db.journal_mode().await.expect("query journal_mode");
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert_eq!(db.current_lamport_clock().await.unwrap(), 0);

        let (pat_uid, clock) = db
            .register_patient_atomic(RegisterPatientInput {
                country_code: "BD".to_string(),
                site_uid: "ZH-BD-SITE-000104".to_string(),
                actor_uid: "ZH-BD-USER-000001".to_string(),
                national_or_camp_id: Some("FCN-402911".to_string()),
                given_name: "Fatima".to_string(),
                family_name: "Begum".to_string(),
                gender: "female".to_string(),
                birth_date: "1996-04-12".to_string(),
                phone: Some("+8801700000001".to_string()),
                biometric_hash: None,
                fhir_json: serde_json::json!({
                    "resourceType": "Patient",
                    "id": "pending",
                    "gender": "female"
                }),
            })
            .await
            .expect("register patient");

        assert_eq!(pat_uid.as_str(), "ZH-BD-PAT-000001");
        assert_eq!(clock, 1);

        // Verify append-only trigger prohibits UPDATE and DELETE on audit_ledger
        let update_err = sqlx::query("UPDATE audit_ledger SET action = 'TAMPERED' WHERE seq_id = 1")
            .execute(db.pool())
            .await
            .expect_err("audit_ledger update must fail");
        assert!(update_err.to_string().contains("append-only"));

        let delete_err = sqlx::query("DELETE FROM audit_ledger WHERE seq_id = 1")
            .execute(db.pool())
            .await
            .expect_err("audit_ledger delete must fail");
        assert!(delete_err.to_string().contains("append-only"));
    }

    #[tokio::test]
    async fn atomic_mutation_writes_sync_queue_audit_and_broadcasts_events() {
        let temp = TempDbFile::new("atomic_sync");
        let bus = EventBus::new(128);
        let mut rx = bus.subscribe();
        let db = Database::connect_path(&temp.path, bus)
            .await
            .expect("connect db");

        let (pat_uid, clock) = db
            .register_patient_atomic(RegisterPatientInput {
                country_code: "BD".to_string(),
                site_uid: "ZH-BD-SITE-000104".to_string(),
                actor_uid: "ZH-BD-USER-000002".to_string(),
                national_or_camp_id: None,
                given_name: "Rahim".to_string(),
                family_name: "Uddin".to_string(),
                gender: "male".to_string(),
                birth_date: "1989-11-03".to_string(),
                phone: None,
                biometric_hash: None,
                fhir_json: serde_json::json!({"resourceType": "Patient", "gender": "male"}),
            })
            .await
            .expect("atomic patient registration");

        assert_eq!(clock, 1);

        let sync_row: (String, String, String, i64, String) = sqlx::query_as(
            "SELECT domain, resource_type, resource_id, lamport_clock, status FROM sync_event_queue LIMIT 1",
        )
        .fetch_one(db.pool())
        .await
        .expect("fetch sync_event_queue");

        assert_eq!(sync_row.0, "EHR");
        assert_eq!(sync_row.1, "Patient");
        assert_eq!(sync_row.2, pat_uid.as_str());
        assert_eq!(sync_row.3, 1);
        assert_eq!(sync_row.4, "PENDING");

        let evt1 = rx.recv().await.expect("receive PatientRegistered");
        let evt2 = rx.recv().await.expect("receive SyncRequired");

        assert!(matches!(
            evt1,
            DomainEvent::PatientRegistered {
                ref patient_uid,
                lamport_clock: 1,
                ..
            } if patient_uid == pat_uid.as_str()
        ));
        assert!(matches!(
            evt2,
            DomainEvent::SyncRequired {
                domain: DomainKind::Ehr,
                ref resource_id,
                lamport_clock: 1,
                ..
            } if resource_id == pat_uid.as_str()
        ));
    }

    #[tokio::test]
    async fn uncommitted_mutation_rolls_back_clock_queue_and_events() {
        let temp = TempDbFile::new("rollback");
        let bus = EventBus::new(64);
        let mut rx = bus.subscribe();
        let db = Database::connect_path(&temp.path, bus)
            .await
            .expect("connect db");

        {
            let mut mutation = db.begin_atomic().await.expect("begin atomic");
            let uid = mutation.next_uid("BD", "BEN").await.expect("uid");
            let payload = serde_json::json!({"full_name": "Ayesha Akter"});

            sqlx::query(
                r#"
                INSERT INTO ngo_beneficiaries (
                    uid, site_uid, household_uid, full_name, gender, age_years, enrolled_at
                ) VALUES (?1, 'ZH-BD-SITE-000106', 'ZH-BD-HH-000010', 'Ayesha Akter', 'female', 28, '2026-11-28T00:00:00Z')
                "#,
            )
            .bind(uid.as_str())
            .execute(&mut **mutation.tx())
            .await
            .expect("insert inside uncommitted tx");

            mutation
                .record_mutation(
                    MutationRecord {
                        site_uid: "ZH-BD-SITE-000106",
                        actor_uid: "ZH-BD-USER-000003",
                        domain: DomainKind::Ngo,
                        action: "BENEFICIARY_ENROLL",
                        resource_type: "Beneficiary",
                        resource_id: uid.as_str(),
                        operation: SyncOperation::Create,
                        payload_json: &payload,
                        audit_details_json: &payload,
                    },
                    Some(DomainEvent::BeneficiaryEnrolled {
                        beneficiary_uid: uid.to_string(),
                        household_uid: "ZH-BD-HH-000010".to_string(),
                        site_uid: "ZH-BD-SITE-000106".to_string(),
                        vulnerability_score: 6,
                        lamport_clock: mutation.lamport_clock(),
                    }),
                )
                .await
                .expect("record mutation");
            // Drop without commit() -> automatic SQLite rollback
        }

        assert_eq!(db.current_lamport_clock().await.unwrap(), 0);
        let queue_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_event_queue")
            .fetch_one(db.pool())
            .await
            .unwrap();
        let audit_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_ledger")
            .fetch_one(db.pool())
            .await
            .unwrap();
        let ben_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ngo_beneficiaries")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(queue_count, 0);
        assert_eq!(audit_count, 0);
        assert_eq!(ben_count, 0);
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    #[tokio::test]
    async fn chained_audit_hashes_and_lamport_clocks_advance_across_domains() {
        let temp = TempDbFile::new("audit_chain");
        let bus = EventBus::new(128);
        let mut rx = bus.subscribe();
        let db = Database::connect_path(&temp.path, bus)
            .await
            .expect("connect db");

        // Seed an inventory batch for FEFO stock deduction testing
        sqlx::query(
            r#"
            INSERT INTO erp_inventory_batches (
                uid, site_uid, item_code, item_name, batch_number,
                expiry_date, quantity_on_hand, reorder_level, unit_cost, currency
            ) VALUES (
                'ZH-BD-INV-000001', 'ZH-BD-SITE-000104', 'AMOX-500', 'Amoxicillin 500mg',
                'BATCH-2026-A', '2027-06-30', 100, 20, 4.5, 'BDT'
            )
            "#,
        )
        .execute(db.pool())
        .await
        .expect("seed batch");

        let (_disp_uid, clock1) = db
            .dispense_medication_atomic(DispenseMedicationInput {
                country_code: "BD".to_string(),
                site_uid: "ZH-BD-SITE-000104".to_string(),
                actor_uid: "ZH-BD-USER-000010".to_string(),
                patient_uid: "ZH-BD-PAT-000001".to_string(),
                medication_request_uid: "ZH-BD-MED-000001".to_string(),
                medication_code: "AMOX-500".to_string(),
                batch_uid: "ZH-BD-INV-000001".to_string(),
                quantity_dispensed: 15,
                fhir_json: serde_json::json!({"resourceType": "MedicationDispense", "status": "completed"}),
            })
            .await
            .expect("dispense medication");

        let (_mov_uid, clock2) = db
            .adjust_stock_atomic(AdjustStockInput {
                country_code: "BD".to_string(),
                site_uid: "ZH-BD-SITE-000104".to_string(),
                actor_uid: "ZH-BD-USER-000010".to_string(),
                batch_uid: "ZH-BD-INV-000001".to_string(),
                item_code: "AMOX-500".to_string(),
                movement_type: "PHARMACY_DISPENSE".to_string(),
                quantity_delta: -15,
                reference_uid: Some("ZH-BD-DISP-000001".to_string()),
            })
            .await
            .expect("deduct stock");

        assert_eq!(clock1, 1);
        assert_eq!(clock2, 2);

        let qty_left: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = 'ZH-BD-INV-000001'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(qty_left, 85);

        let hashes: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT lamport_clock, prev_hash, entry_hash FROM audit_ledger ORDER BY seq_id ASC",
        )
        .fetch_all(db.pool())
        .await
        .unwrap();

        assert_eq!(hashes.len(), 2);
        assert_eq!(hashes[0].0, 1);
        assert_eq!(hashes[1].0, 2);
        assert_eq!(hashes[1].1, hashes[0].2);

        // Verify 4 events emitted in commit order
        assert!(matches!(rx.recv().await.unwrap(), DomainEvent::MedicationDispensed { .. }));
        assert!(matches!(rx.recv().await.unwrap(), DomainEvent::SyncRequired { .. }));
        assert!(matches!(rx.recv().await.unwrap(), DomainEvent::StockAdjusted { quantity_delta: -15, .. }));
        assert!(matches!(rx.recv().await.unwrap(), DomainEvent::SyncRequired { .. }));
    }
}

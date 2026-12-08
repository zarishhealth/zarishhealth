use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::platform::auth::AuthService;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

const KEYRING_SERVICE_NAME: &str = "org.zarishhealth.ecosystem";

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct UserProfile {
    pub uid: String,
    pub site_uid: String,
    pub department_uid: String,
    pub username: String,
    pub full_name: String,
    pub role_code: String,
    pub practitioner_fhir_json: Option<String>,
    pub is_active: i64,
    pub last_login_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateUserInput {
    pub country_code: String,
    pub site_uid: String,
    pub department_uid: String,
    pub username: String,
    pub full_name: String,
    pub role_code: String,
    pub pin_or_password: String,
    pub practitioner_fhir: Option<serde_json::Value>,
}

/// Manages practitioner/staff user profiles and native OS keyring secrets (`keyring-rs`).
pub struct IdentityService;

impl IdentityService {
    /// Creates a new facility user with Argon2id-hashed offline credentials and FHIR Practitioner JSON.
    pub async fn create_user(
        db: &Database,
        actor_uid: &str,
        input: CreateUserInput,
    ) -> AppResult<UserProfile> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.department_uid)?;

        if input.username.trim().is_empty() || input.full_name.trim().is_empty() {
            return Err(AppError::Validation(
                "username and full_name are required".to_string(),
            ));
        }

        let pin_hash =
            AuthService::hash_secret_for_role(&input.pin_or_password, &input.role_code)?;
        let practitioner_str = input
            .practitioner_fhir
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;

        let mut mutation = db.begin_atomic().await?;
        let user_uid = mutation.next_uid(&input.country_code, "USER").await?;

        sqlx::query(
            r#"
            INSERT INTO users (
                uid, site_uid, department_uid, username, full_name,
                role_code, pin_hash, practitioner_fhir_json, is_active
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)
            "#,
        )
        .bind(user_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.department_uid)
        .bind(input.username.trim())
        .bind(input.full_name.trim())
        .bind(input.role_code.trim().to_ascii_uppercase())
        .bind(&pin_hash)
        .bind(&practitioner_str)
        .execute(&mut **mutation.tx())
        .await?;

        let sync_payload = serde_json::json!({
            "uid": user_uid.as_str(),
            "site_uid": input.site_uid,
            "department_uid": input.department_uid,
            "username": input.username.trim(),
            "full_name": input.full_name.trim(),
            "role_code": input.role_code.trim().to_ascii_uppercase(),
            "practitioner": input.practitioner_fhir,
        });

        let audit_details = serde_json::json!({
            "username": input.username.trim(),
            "role_code": input.role_code.trim().to_ascii_uppercase(),
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid,
                    domain: DomainKind::Platform,
                    action: "USER_CREATE",
                    resource_type: "User",
                    resource_id: user_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &sync_payload,
                    audit_details_json: &audit_details,
                },
                None,
            )
            .await?;

        mutation.commit().await?;

        Self::get_user(db, user_uid.as_str()).await
    }

    pub async fn get_user(db: &Database, user_uid: &str) -> AppResult<UserProfile> {
        CanonicalUid::parse(user_uid)?;
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, department_uid, username, full_name, role_code,
                   practitioner_fhir_json, is_active, last_login_at, created_at, updated_at
            FROM users
            WHERE uid = ?1
            "#,
        )
        .bind(user_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("user '{user_uid}' not found")))
    }

    pub async fn list_users_by_site(
        db: &Database,
        site_uid: &str,
    ) -> AppResult<Vec<UserProfile>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, department_uid, username, full_name, role_code,
                   practitioner_fhir_json, is_active, last_login_at, created_at, updated_at
            FROM users
            WHERE site_uid = ?1
            ORDER BY full_name ASC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    pub async fn update_practitioner_fhir(
        db: &Database,
        actor_uid: &str,
        user_uid: &str,
        practitioner_fhir: serde_json::Value,
    ) -> AppResult<UserProfile> {
        let existing = Self::get_user(db, user_uid).await?;
        let json_str = serde_json::to_string(&practitioner_fhir)?;

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            UPDATE users
            SET practitioner_fhir_json = ?1,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?2
            "#,
        )
        .bind(&json_str)
        .bind(user_uid)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &existing.site_uid,
                    actor_uid,
                    domain: DomainKind::Platform,
                    action: "PRACTITIONER_CREDENTIALS_UPDATE",
                    resource_type: "Practitioner",
                    resource_id: user_uid,
                    operation: SyncOperation::Update,
                    payload_json: &practitioner_fhir,
                    audit_details_json: &serde_json::json!({ "user_uid": user_uid }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_user(db, user_uid).await
    }

    /// Stores a sensitive secret (e.g., OAuth2 refresh token or backup passphrase) in the OS keyring.
    pub fn store_vault_secret(account_key: &str, secret: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, account_key)
            .map_err(|e| AppError::Crypto(format!("keyring initialization failed: {e}")))?;
        entry
            .set_password(secret)
            .map_err(|e| AppError::Crypto(format!("keyring store failed: {e}")))
    }

    /// Reads a secret from the native OS credential vault.
    pub fn read_vault_secret(account_key: &str) -> AppResult<String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, account_key)
            .map_err(|e| AppError::Crypto(format!("keyring initialization failed: {e}")))?;
        entry
            .get_password()
            .map_err(|e| AppError::NotFound(format!("keyring secret '{account_key}' unavailable: {e}")))
    }

    /// Removes a secret from the native OS credential vault.
    pub fn delete_vault_secret(account_key: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, account_key)
            .map_err(|e| AppError::Crypto(format!("keyring initialization failed: {e}")))?;
        entry
            .delete_credential()
            .map_err(|e| AppError::Crypto(format!("keyring delete failed: {e}")))
    }
}

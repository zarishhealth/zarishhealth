use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

const MAX_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024; // 50 MiB cap per clinical file

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct StoredAttachment {
    pub uid: String,
    pub site_uid: String,
    pub owner_resource_uid: String,
    pub file_name: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256_hex: String,
    pub storage_rel_path: String,
    pub created_at: String,
}

/// Local sandboxed file storage manager for clinical attachments (X-rays, lab PDFs, scanned prescriptions)
/// with strict path-traversal confinement and SHA-256 integrity checksums.
#[derive(Debug, Clone)]
pub struct FileService {
    sandbox_root: PathBuf,
}

impl FileService {
    /// Initializes and canonicalizes the sandboxed local attachment root directory.
    pub async fn init(sandbox_root: PathBuf) -> AppResult<Self> {
        tokio::fs::create_dir_all(&sandbox_root).await?;
        let canonical_root = tokio::fs::canonicalize(&sandbox_root).await?;
        Ok(Self {
            sandbox_root: canonical_root,
        })
    }

    /// Validates, checksums, and persists a clinical attachment inside the site's sandboxed directory.
    #[allow(clippy::too_many_arguments)]
    pub async fn store_attachment(
        &self,
        db: &Database,
        country_code: &str,
        site_uid: &str,
        actor_uid: &str,
        owner_resource_uid: &str,
        raw_filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> AppResult<StoredAttachment> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(owner_resource_uid)?;

        if bytes.is_empty() {
            return Err(AppError::Validation(
                "attachment payload cannot be empty".to_string(),
            ));
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(AppError::Validation(format!(
                "attachment exceeds maximum size of {} bytes",
                MAX_ATTACHMENT_BYTES
            )));
        }

        let safe_filename = sanitize_filename(raw_filename)?;
        let sha256_hex = compute_sha256_hex(bytes);

        let mut mutation = db.begin_atomic().await?;
        let file_uid = mutation.next_uid(country_code, "FILE").await?;

        let site_dir = self.sandbox_root.join(site_uid);
        tokio::fs::create_dir_all(&site_dir).await?;
        let canonical_site_dir = tokio::fs::canonicalize(&site_dir).await?;
        if !canonical_site_dir.starts_with(&self.sandbox_root) {
            return Err(AppError::Forbidden(
                "attachment directory escaped sandbox boundary".to_string(),
            ));
        }

        let stored_name = format!("{}_{}", file_uid.as_str(), safe_filename);
        let rel_path = format!("{}/{}", site_uid, stored_name);
        let target_path = canonical_site_dir.join(&stored_name);

        if !target_path.starts_with(&self.sandbox_root) {
            return Err(AppError::Forbidden(
                "attachment file path escaped sandbox boundary".to_string(),
            ));
        }

        tokio::fs::write(&target_path, bytes).await?;

        sqlx::query(
            r#"
            INSERT INTO attachments (
                uid, site_uid, owner_resource_uid, file_name, mime_type,
                byte_size, sha256_hex, storage_rel_path
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(file_uid.as_str())
        .bind(site_uid)
        .bind(owner_resource_uid)
        .bind(&safe_filename)
        .bind(mime_type.trim())
        .bind(bytes.len() as i64)
        .bind(&sha256_hex)
        .bind(&rel_path)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": file_uid.as_str(),
            "owner_resource_uid": owner_resource_uid,
            "file_name": safe_filename,
            "mime_type": mime_type.trim(),
            "byte_size": bytes.len(),
            "sha256_hex": sha256_hex,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Platform,
                    action: "ATTACHMENT_STORE",
                    resource_type: "Attachment",
                    resource_id: file_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;

        Self::get_metadata(db, file_uid.as_str(), site_uid).await
    }

    /// Reads an attachment from the sandboxed directory, enforcing site scope,
    /// path confinement, and SHA-256 integrity verification.
    pub async fn read_attachment(
        &self,
        db: &Database,
        attachment_uid: &str,
        site_uid: &str,
    ) -> AppResult<(StoredAttachment, Vec<u8>)> {
        let meta = Self::get_metadata(db, attachment_uid, site_uid).await?;
        let candidate = self.sandbox_root.join(&meta.storage_rel_path);
        let canonical = tokio::fs::canonicalize(&candidate).await?;

        if !canonical.starts_with(&self.sandbox_root) {
            return Err(AppError::Forbidden(
                "requested attachment path escaped sandbox boundary".to_string(),
            ));
        }

        let bytes = tokio::fs::read(&canonical).await?;
        let actual_sha256 = compute_sha256_hex(&bytes);
        if actual_sha256 != meta.sha256_hex {
            return Err(AppError::Crypto(format!(
                "attachment '{}' failed SHA-256 integrity check",
                attachment_uid
            )));
        }

        Ok((meta, bytes))
    }

    pub async fn get_metadata(
        db: &Database,
        attachment_uid: &str,
        site_uid: &str,
    ) -> AppResult<StoredAttachment> {
        CanonicalUid::parse(attachment_uid)?;
        CanonicalUid::parse(site_uid)?;

        sqlx::query_as(
            r#"
            SELECT uid, site_uid, owner_resource_uid, file_name, mime_type,
                   byte_size, sha256_hex, storage_rel_path, created_at
            FROM attachments
            WHERE uid = ?1 AND site_uid = ?2
            "#,
        )
        .bind(attachment_uid)
        .bind(site_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "attachment '{attachment_uid}' not found at site '{site_uid}'"
            ))
        })
    }

    pub async fn list_attachments_for_resource(
        db: &Database,
        site_uid: &str,
        owner_resource_uid: &str,
    ) -> AppResult<Vec<StoredAttachment>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(owner_resource_uid)?;

        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, owner_resource_uid, file_name, mime_type,
                   byte_size, sha256_hex, storage_rel_path, created_at
            FROM attachments
            WHERE site_uid = ?1 AND owner_resource_uid = ?2
            ORDER BY created_at DESC
            "#,
        )
        .bind(site_uid)
        .bind(owner_resource_uid)
        .fetch_all(db.pool())
        .await?;

        Ok(rows)
    }
}

fn sanitize_filename(raw: &str) -> AppResult<String> {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::Validation("invalid attachment filename".to_string()))?;

    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();

    if cleaned.is_empty() || cleaned == "." || cleaned == ".." || cleaned.starts_with('.') {
        return Err(AppError::Validation(
            "sanitized filename is empty or hidden".to_string(),
        ));
    }

    Ok(cleaned)
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

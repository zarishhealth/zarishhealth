use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use chrono::Utc;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::{info, warn};
use uuid::Uuid;

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::platform::audit::AuditService;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

const OUTER_MAGIC: &[u8; 8] = b"ZHGDRV1\0";
const INNER_MAGIC: &[u8; 8] = b"ZHBND01\0";
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupAttachmentMeta {
    pub rel_path: String,
    pub byte_size: u64,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupBundleInnerManifest {
    pub format_version: u32,
    pub site_uid: String,
    pub created_at: String,
    pub db_byte_size: u64,
    pub db_sha256_hex: String,
    pub attachments: Vec<BackupAttachmentMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZeroKnowledgeBackupReport {
    pub backup_id: String,
    pub site_uid: String,
    pub file_name: String,
    pub local_archive_path: String,
    pub gdrive_file_id: Option<String>,
    pub db_sha256_hex: String,
    pub archive_sha256_hex: String,
    pub attachment_count: usize,
    pub encrypted_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisasterRecoveryResult {
    pub site_uid: String,
    pub restored_db_path: String,
    pub db_bytes: u64,
    pub db_sha256_hex: String,
    pub restored_attachments: usize,
    pub archive_sha256_hex: String,
}

#[derive(Debug, Clone)]
pub struct GdriveBackupConfig {
    pub site_uid: String,
    pub actor_uid: String,
    pub attachments_dir: PathBuf,
    pub local_staging_dir: PathBuf,
    pub interval_secs: u64,
    pub access_token: Option<String>,
    pub passphrase: Option<String>,
    pub folder_id: Option<String>,
}

/// Zero-knowledge backup and disaster-recovery agent:
/// - Online SQLite `VACUUM INTO` snapshot + clinical attachments bundling
/// - Gzip compression + Argon2id / AES-256-GCM client-side encryption
/// - Google Drive API v3 TLS 1.3 multipart upload
/// - Full download, AES-256-GCM decryption, and SHA-256 integrity verification
pub struct GdriveBackupWorker;

impl GdriveBackupWorker {
    /// Collects `VACUUM INTO` snapshot + all site attachment files into a compressed,
    /// AES-256-GCM encrypted archive and verifies/computes SHA-256 digests.
    pub async fn create_encrypted_snapshot_bundle(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        attachments_root: &Path,
        passphrase: &str,
        out_archive_path: &Path,
    ) -> AppResult<ZeroKnowledgeBackupReport> {
        CanonicalUid::parse(site_uid)?;
        if passphrase.len() < 8 {
            return Err(AppError::Validation(
                "clinic backup passphrase must be at least 8 characters".to_string(),
            ));
        }

        if let Some(parent) = out_archive_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        let temp_db = std::env::temp_dir().join(format!(
            "zarish_snap_{}_{}.db",
            site_uid,
            Uuid::new_v4()
        ));
        let temp_db_str = temp_db.to_string_lossy().into_owned();

        if db.is_encrypted_at_rest() {
            // Export a clean portable SQLite snapshot (key='') immediately before AES-256-GCM
            // outer encryption so disaster recovery succeeds on replacement hardware without
            // requiring the destroyed device's OS keyring master key.
            let mut conn = db.pool().acquire().await?;
            sqlx::query("ATTACH DATABASE ?1 AS plaintext KEY ''")
                .bind(&temp_db_str)
                .execute(&mut *conn)
                .await?;
            let export_res = sqlx::query("SELECT sqlcipher_export('plaintext')")
                .execute(&mut *conn)
                .await;
            let _ = sqlx::query("DETACH DATABASE plaintext")
                .execute(&mut *conn)
                .await;
            export_res?;
        } else {
            sqlx::query("VACUUM INTO ?1")
                .bind(&temp_db_str)
                .execute(db.pool())
                .await?;
        }

        let db_bytes = tokio::fs::read(&temp_db).await?;
        let _ = tokio::fs::remove_file(&temp_db).await;

        let attachment_pairs = collect_attachments(attachments_root).await?;
        let (encrypted, manifest, archive_sha256_hex) =
            pack_and_encrypt_bundle(site_uid, &db_bytes, &attachment_pairs, passphrase)?;

        tokio::fs::write(out_archive_path, &encrypted).await?;

        let backup_id = Uuid::new_v4().to_string();
        let file_name = out_archive_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("zarish_backup.zhbak")
            .to_string();

        AuditService::log_system_event(
            db,
            site_uid,
            actor_uid,
            DomainKind::Platform,
            "BACKUP_ZERO_KNOWLEDGE_BUNDLE",
            "BackupBundle",
            site_uid,
            serde_json::json!({
                "backup_id": backup_id,
                "archive_sha256": archive_sha256_hex,
                "db_sha256": manifest.db_sha256_hex,
                "attachment_count": manifest.attachments.len(),
                "encrypted_bytes": encrypted.len(),
            }),
        )
        .await?;

        Ok(ZeroKnowledgeBackupReport {
            backup_id,
            site_uid: site_uid.to_string(),
            file_name,
            local_archive_path: out_archive_path.to_string_lossy().into_owned(),
            gdrive_file_id: None,
            db_sha256_hex: manifest.db_sha256_hex,
            archive_sha256_hex,
            attachment_count: manifest.attachments.len(),
            encrypted_bytes: encrypted.len() as u64,
            created_at: manifest.created_at,
        })
    }

    /// Uploads an AES-256-GCM encrypted archive to Google Drive API v3 using multipart upload
    /// and attaches `zarishSha256` & `zarishSiteUid` appProperties for disaster-recovery verification.
    pub async fn upload_to_gdrive(
        access_token: &str,
        encrypted_file: &Path,
        site_uid: &str,
        archive_sha256_hex: &str,
        folder_id: Option<&str>,
    ) -> AppResult<String> {
        CanonicalUid::parse(site_uid)?;
        let bytes = tokio::fs::read(encrypted_file).await?;
        let actual_sha256 = sha256_hex(&bytes);
        if actual_sha256 != archive_sha256_hex {
            return Err(AppError::Crypto(
                "local encrypted archive failed SHA-256 check prior to Google Drive upload".to_string(),
            ));
        }

        let file_name = encrypted_file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("zarish_backup.zhbak")
            .to_string();

        let mut meta = serde_json::json!({
            "name": file_name,
            "mimeType": "application/octet-stream",
            "appProperties": {
                "zarishSiteUid": site_uid,
                "zarishSha256": archive_sha256_hex,
                "zarishCipher": "AES-256-GCM-ARGON2ID"
            }
        });

        if let Some(fid) = folder_id.filter(|s| !s.trim().is_empty()) {
            meta["parents"] = serde_json::json!([fid]);
        }

        let meta_part = Part::text(meta.to_string())
            .mime_str("application/json")
            .map_err(|e| AppError::Transport(format!("Drive multipart metadata error: {e}")))?;
        let media_part = Part::bytes(bytes)
            .file_name(file_name)
            .mime_str("application/octet-stream")
            .map_err(|e| AppError::Transport(format!("Drive multipart payload error: {e}")))?;

        let form = Form::new()
            .part("metadata", meta_part)
            .part("file", media_part);

        let client = build_drive_tls_client()?;
        let resp = client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
            .bearer_auth(access_token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| AppError::Transport(format!("Google Drive upload failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(AppError::Transport(format!(
                "Google Drive upload returned {status}: {body}"
            )));
        }

        let parsed: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Transport(format!("invalid Google Drive response: {e}")))?;

        parsed
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| AppError::Transport("Google Drive upload missing file id".to_string()))
    }

    /// Downloads an encrypted archive from Google Drive API v3, verifies outer `SHA-256`,
    /// decrypts via AES-256-GCM, verifies SQLite + every attachment `SHA-256`, and restores to disk.
    pub async fn download_and_restore_from_gdrive(
        access_token: &str,
        gdrive_file_id: &str,
        expected_archive_sha256: Option<&str>,
        passphrase: &str,
        target_db_path: &Path,
        target_attachments_dir: &Path,
    ) -> AppResult<DisasterRecoveryResult> {
        let client = build_drive_tls_client()?;

        let expected_from_drive = if expected_archive_sha256.is_none() {
            let meta_url = format!(
                "https://www.googleapis.com/drive/v3/files/{gdrive_file_id}?fields=id,name,appProperties"
            );
            let meta_resp = client
                .get(&meta_url)
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|e| AppError::Transport(format!("Drive metadata lookup failed: {e}")))?;
            if meta_resp.status().is_success() {
                let meta_json: serde_json::Value = meta_resp.json().await.unwrap_or_default();
                meta_json
                    .get("appProperties")
                    .and_then(|p| p.get("zarishSha256"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        } else {
            expected_archive_sha256.map(|s| s.to_string())
        };

        let media_url =
            format!("https://www.googleapis.com/drive/v3/files/{gdrive_file_id}?alt=media");
        let resp = client
            .get(&media_url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| AppError::Transport(format!("Drive download failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::Transport(format!(
                "Drive download returned {status}: {err_body}"
            )));
        }

        let encrypted_bytes = resp
            .bytes()
            .await
            .map_err(|e| AppError::Transport(format!("failed reading Drive stream: {e}")))?;

        restore_encrypted_bytes_to_disk(
            &encrypted_bytes,
            expected_from_drive.as_deref(),
            passphrase,
            target_db_path,
            target_attachments_dir,
        )
        .await
    }

    /// Spawns a non-blocking background backup worker loop.
    pub fn spawn(db: Database, config: GdriveBackupConfig) -> (JoinHandle<()>, watch::Sender<bool>) {
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let handle = tokio::spawn(async move {
            let mut interval =
                tokio::time::interval(Duration::from_secs(config.interval_secs.max(60)));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!(site = %config.site_uid, "Google Drive zero-knowledge backup worker started");

            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            info!(site = %config.site_uid, "Google Drive backup worker stopping");
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        let (Some(ref token), Some(ref passphrase)) =
                            (&config.access_token, &config.passphrase)
                        else {
                            continue;
                        };

                        let filename = format!(
                            "zarish_backup_{}_{}.zhbak",
                            config.site_uid,
                            Utc::now().format("%Y%m%dT%H%M%SZ")
                        );
                        let archive_path = config.local_staging_dir.join(filename);

                        match Self::create_encrypted_snapshot_bundle(
                            &db,
                            &config.site_uid,
                            &config.actor_uid,
                            &config.attachments_dir,
                            passphrase,
                            &archive_path,
                        )
                        .await
                        {
                            Ok(report) => {
                                if let Err(err) = Self::upload_to_gdrive(
                                    token,
                                    &archive_path,
                                    &config.site_uid,
                                    &report.archive_sha256_hex,
                                    config.folder_id.as_deref(),
                                )
                                .await
                                {
                                    warn!(error = %err, "Google Drive backup upload failed");
                                }
                            }
                            Err(err) => {
                                warn!(error = %err, "scheduled zero-knowledge backup bundle failed");
                            }
                        }
                    }
                }
            }
        });

        (handle, shutdown_tx)
    }
}

/// Packs SQLite bytes + attachments, compresses with gzip, and encrypts with AES-256-GCM.
pub fn pack_and_encrypt_bundle(
    site_uid: &str,
    db_bytes: &[u8],
    attachments: &[(String, Vec<u8>)],
    passphrase: &str,
) -> AppResult<(Vec<u8>, BackupBundleInnerManifest, String)> {
    if db_bytes.len() < 16 || &db_bytes[..16] != SQLITE_MAGIC {
        return Err(AppError::Validation(
            "snapshot payload is not a valid SQLite 3 database".to_string(),
        ));
    }

    let mut att_metas = Vec::with_capacity(attachments.len());
    let mut att_total_len = 0_usize;
    for (rel_path, bytes) in attachments {
        validate_safe_rel_path(rel_path)?;
        att_total_len += bytes.len();
        att_metas.push(BackupAttachmentMeta {
            rel_path: rel_path.clone(),
            byte_size: bytes.len() as u64,
            sha256_hex: sha256_hex(bytes),
        });
    }

    let manifest = BackupBundleInnerManifest {
        format_version: 1,
        site_uid: site_uid.to_string(),
        created_at: Utc::now().to_rfc3339(),
        db_byte_size: db_bytes.len() as u64,
        db_sha256_hex: sha256_hex(db_bytes),
        attachments: att_metas,
    };

    let manifest_bytes = serde_json::to_vec(&manifest)?;
    let manifest_len = u32::try_from(manifest_bytes.len())
        .map_err(|_| AppError::Validation("backup manifest exceeds 4 GiB".to_string()))?;

    let mut inner =
        Vec::with_capacity(8 + 4 + manifest_bytes.len() + db_bytes.len() + att_total_len);
    inner.extend_from_slice(INNER_MAGIC);
    inner.extend_from_slice(&manifest_len.to_be_bytes());
    inner.extend_from_slice(&manifest_bytes);
    inner.extend_from_slice(db_bytes);
    for (_, bytes) in attachments {
        inner.extend_from_slice(bytes);
    }

    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&inner)?;
    let compressed = gz.finish()?;

    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);

    let key = derive_aes256_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Crypto(format!("AES-256-GCM cipher init error: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, compressed.as_ref())
        .map_err(|e| AppError::Crypto(format!("AES-256-GCM encryption failed: {e}")))?;

    let mut encrypted = Vec::with_capacity(8 + 16 + 12 + ciphertext.len());
    encrypted.extend_from_slice(OUTER_MAGIC);
    encrypted.extend_from_slice(&salt);
    encrypted.extend_from_slice(&nonce_bytes);
    encrypted.extend_from_slice(&ciphertext);

    let archive_sha256_hex = sha256_hex(&encrypted);
    Ok((encrypted, manifest, archive_sha256_hex))
}

/// Verifies archive SHA-256 (if provided), decrypts AES-256-GCM, decompresses, and verifies
/// inner SQLite + attachment SHA-256 digests.
pub fn decrypt_and_unpack_bundle(
    encrypted: &[u8],
    expected_archive_sha256: Option<&str>,
    passphrase: &str,
) -> AppResult<(BackupBundleInnerManifest, Vec<u8>, Vec<(String, Vec<u8>)>, String)> {
    let actual_archive_sha = sha256_hex(encrypted);
    if let Some(expected) = expected_archive_sha256 {
        if !expected.eq_ignore_ascii_case(&actual_archive_sha) {
            return Err(AppError::Crypto(format!(
                "archive SHA-256 mismatch: expected {expected}, got {actual_archive_sha}"
            )));
        }
    }

    if encrypted.len() < 36 || &encrypted[..8] != OUTER_MAGIC {
        return Err(AppError::Crypto(
            "invalid Zarish Health Google Drive archive header".to_string(),
        ));
    }

    let salt = &encrypted[8..24];
    let nonce_bytes = &encrypted[24..36];
    let ciphertext = &encrypted[36..];

    let key = derive_aes256_key(passphrase, salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Crypto(format!("AES-256-GCM cipher init error: {e}")))?;
    let compressed = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| {
            AppError::Crypto(
                "AES-256-GCM decryption failed: wrong passphrase or corrupted archive".to_string(),
            )
        })?;

    let mut decoder = GzDecoder::new(&compressed[..]);
    let mut inner = Vec::new();
    decoder.read_to_end(&mut inner)?;

    if inner.len() < 12 || &inner[..8] != INNER_MAGIC {
        return Err(AppError::Crypto(
            "invalid decrypted inner Zarish backup container".to_string(),
        ));
    }

    let manifest_len = u32::from_be_bytes([inner[8], inner[9], inner[10], inner[11]]) as usize;
    let manifest_end = 12_usize
        .checked_add(manifest_len)
        .ok_or_else(|| AppError::Crypto("corrupted backup manifest length".to_string()))?;
    if inner.len() < manifest_end {
        return Err(AppError::Crypto(
            "truncated decrypted backup manifest".to_string(),
        ));
    }

    let manifest: BackupBundleInnerManifest = serde_json::from_slice(&inner[12..manifest_end])?;
    let db_len = usize::try_from(manifest.db_byte_size)
        .map_err(|_| AppError::Crypto("database size overflow".to_string()))?;
    let db_end = manifest_end
        .checked_add(db_len)
        .ok_or_else(|| AppError::Crypto("corrupted database length".to_string()))?;
    if inner.len() < db_end {
        return Err(AppError::Crypto(
            "truncated decrypted SQLite database payload".to_string(),
        ));
    }

    let db_bytes = inner[manifest_end..db_end].to_vec();
    if db_bytes.len() < 16 || &db_bytes[..16] != SQLITE_MAGIC {
        return Err(AppError::Crypto(
            "decrypted DB payload is not a valid SQLite 3 database".to_string(),
        ));
    }
    if sha256_hex(&db_bytes) != manifest.db_sha256_hex {
        return Err(AppError::Crypto(
            "decrypted SQLite database failed SHA-256 integrity verification".to_string(),
        ));
    }

    let mut cursor = db_end;
    let mut attachments = Vec::with_capacity(manifest.attachments.len());
    for att in &manifest.attachments {
        validate_safe_rel_path(&att.rel_path)?;
        let att_len = usize::try_from(att.byte_size)
            .map_err(|_| AppError::Crypto("attachment size overflow".to_string()))?;
        let att_end = cursor
            .checked_add(att_len)
            .ok_or_else(|| AppError::Crypto("attachment offset overflow".to_string()))?;
        if inner.len() < att_end {
            return Err(AppError::Crypto(format!(
                "truncated attachment '{}' in decrypted backup",
                att.rel_path
            )));
        }

        let att_bytes = inner[cursor..att_end].to_vec();
        if sha256_hex(&att_bytes) != att.sha256_hex {
            return Err(AppError::Crypto(format!(
                "attachment '{}' failed SHA-256 integrity verification",
                att.rel_path
            )));
        }
        attachments.push((att.rel_path.clone(), att_bytes));
        cursor = att_end;
    }

    Ok((manifest, db_bytes, attachments, actual_archive_sha))
}

pub async fn restore_encrypted_bytes_to_disk(
    encrypted_bytes: &[u8],
    expected_archive_sha256: Option<&str>,
    passphrase: &str,
    target_db_path: &Path,
    target_attachments_dir: &Path,
) -> AppResult<DisasterRecoveryResult> {
    let (manifest, db_bytes, attachments, archive_sha256_hex) =
        decrypt_and_unpack_bundle(encrypted_bytes, expected_archive_sha256, passphrase)?;

    if let Some(parent) = target_db_path.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let staging_db = target_db_path.with_extension("db.dr_tmp");
    tokio::fs::write(&staging_db, &db_bytes).await?;
    tokio::fs::rename(&staging_db, target_db_path).await?;

    tokio::fs::create_dir_all(target_attachments_dir).await?;
    let canonical_att_root = tokio::fs::canonicalize(target_attachments_dir).await?;

    for (rel_path, bytes) in &attachments {
        validate_safe_rel_path(rel_path)?;
        let dest = canonical_att_root.join(rel_path);
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if !dest.starts_with(&canonical_att_root) {
            return Err(AppError::Forbidden(
                "backup restore attachment escaped sandbox root".to_string(),
            ));
        }
        tokio::fs::write(&dest, bytes).await?;
    }

    Ok(DisasterRecoveryResult {
        site_uid: manifest.site_uid,
        restored_db_path: target_db_path.to_string_lossy().into_owned(),
        db_bytes: db_bytes.len() as u64,
        db_sha256_hex: manifest.db_sha256_hex,
        restored_attachments: attachments.len(),
        archive_sha256_hex,
    })
}

async fn collect_attachments(root: &Path) -> AppResult<Vec<(String, Vec<u8>)>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let canonical_root = tokio::fs::canonicalize(root).await?;
    let mut stack = vec![canonical_root.clone()];
    let mut out = Vec::new();

    while let Some(dir) = stack.pop() {
        let mut entries = tokio::fs::read_dir(&dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            let meta = entry.metadata().await?;
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let rel = path
                    .strip_prefix(&canonical_root)
                    .map_err(|e| AppError::Forbidden(format!("invalid attachment path: {e}")))?;
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                validate_safe_rel_path(&rel_str)?;
                let bytes = tokio::fs::read(&path).await?;
                out.push((rel_str, bytes));
            }
        }
    }

    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn validate_safe_rel_path(rel_path: &str) -> AppResult<()> {
    let p = Path::new(rel_path);
    if p.is_absolute() {
        return Err(AppError::Forbidden(format!(
            "backup attachment path '{rel_path}' cannot be absolute"
        )));
    }
    for comp in p.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(AppError::Forbidden(format!(
                "unsafe path component in backup attachment '{rel_path}'"
            )));
        }
    }
    Ok(())
}

fn build_drive_tls_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .use_rustls_tls()
        .min_tls_version(reqwest::tls::Version::TLS_1_3)
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| AppError::Transport(format!("failed to initialize Drive TLS client: {e}")))
}

fn derive_aes256_key(passphrase: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AppError::Crypto(format!("Argon2 parameter error: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Crypto(format!("Argon2id key derivation error: {e}")))?;
    Ok(key)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::platform::files::FileService;
    use crate::event_bus::EventBus;

    #[tokio::test]
    async fn aes256_gcm_snapshot_plus_attachments_roundtrip_and_tamper_detection() {
        let db_path = std::env::temp_dir().join(format!("zarish_gdrive_src_{}.db", Uuid::new_v4()));
        let att_dir = std::env::temp_dir().join(format!("zarish_gdrive_att_{}", Uuid::new_v4()));
        let archive_path =
            std::env::temp_dir().join(format!("zarish_gdrive_bak_{}.zhbak", Uuid::new_v4()));
        let restore_db =
            std::env::temp_dir().join(format!("zarish_gdrive_restored_{}.db", Uuid::new_v4()));
        let restore_att_dir =
            std::env::temp_dir().join(format!("zarish_gdrive_rest_att_{}", Uuid::new_v4()));

        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect source db");
        let files = FileService::init(att_dir.clone()).await.expect("init files");

        files
            .store_attachment(
                &db,
                "BD",
                "ZH-BD-SITE-000104",
                "ZH-BD-USER-000001",
                "ZH-BD-PAT-000001",
                "lab_report.pdf",
                "application/pdf",
                b"%PDF-1.7\nZARISH_CLINICAL_LAB_RESULT",
            )
            .await
            .expect("store clinical attachment");

        let passphrase = "CampClinicZeroKnowledge!2026";
        let report = GdriveBackupWorker::create_encrypted_snapshot_bundle(
            &db,
            "ZH-BD-SITE-000104",
            "ZH-BD-USER-000001",
            &att_dir,
            passphrase,
            &archive_path,
        )
        .await
        .expect("create encrypted snapshot bundle");

        assert_eq!(report.attachment_count, 1);
        assert!(report.encrypted_bytes > 40);

        let encrypted_bytes = tokio::fs::read(&archive_path).await.unwrap();

        // Wrong passphrase must fail AES-256-GCM authentication
        let wrong_key = restore_encrypted_bytes_to_disk(
            &encrypted_bytes,
            Some(&report.archive_sha256_hex),
            "WrongPassphrase999",
            &restore_db,
            &restore_att_dir,
        )
        .await;
        assert!(wrong_key.is_err());

        // Tampered ciphertext must fail SHA-256 / GCM verification
        let mut tampered = encrypted_bytes.clone();
        let last_idx = tampered.len() - 1;
        tampered[last_idx] ^= 0xFF;
        assert!(restore_encrypted_bytes_to_disk(
            &tampered,
            Some(&report.archive_sha256_hex),
            passphrase,
            &restore_db,
            &restore_att_dir,
        )
        .await
        .is_err());

        // Valid recovery restores SQLite DB + attachment cleanly with matching SHA-256
        let dr = restore_encrypted_bytes_to_disk(
            &encrypted_bytes,
            Some(&report.archive_sha256_hex),
            passphrase,
            &restore_db,
            &restore_att_dir,
        )
        .await
        .expect("disaster recovery restore succeeds");

        assert_eq!(dr.site_uid, "ZH-BD-SITE-000104");
        assert_eq!(dr.db_sha256_hex, report.db_sha256_hex);
        assert_eq!(dr.restored_attachments, 1);

        let restored_db_bytes = tokio::fs::read(&restore_db).await.unwrap();
        assert_eq!(&restored_db_bytes[..16], b"SQLite format 3\0");

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
        let _ = std::fs::remove_file(&archive_path);
        let _ = std::fs::remove_file(&restore_db);
        let _ = std::fs::remove_dir_all(&att_dir);
        let _ = std::fs::remove_dir_all(&restore_att_dir);
    }
}

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::platform::audit::AuditService;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

const BACKUP_MAGIC: &[u8; 8] = b"ZHBAK02\0";
const SQLITE_HEADER_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub backup_id: String,
    pub site_uid: String,
    pub archive_path: String,
    pub uncompressed_bytes: u64,
    pub encrypted_bytes: u64,
    pub sha256_hex: String,
    pub created_at: DateTime<Utc>,
}

/// Snapshot exporter, AES-256-GCM archive encryptor, disaster-recovery restorer,
/// and Google Drive archive uploader.
pub struct BackupService;

impl BackupService {
    /// Creates an online, consistent SQLite snapshot using `VACUUM INTO`.
    pub async fn create_local_snapshot(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        output_dir: &Path,
    ) -> AppResult<PathBuf> {
        CanonicalUid::parse(site_uid)?;
        tokio::fs::create_dir_all(output_dir).await?;

        let filename = format!(
            "zarish_snapshot_{}_{}.db",
            site_uid,
            Utc::now().format("%Y%m%dT%H%M%SZ")
        );
        let dest = output_dir.join(filename);
        let dest_str = dest.to_string_lossy().into_owned();

        sqlx::query("VACUUM INTO ?1")
            .bind(&dest_str)
            .execute(db.pool())
            .await?;

        AuditService::log_system_event(
            db,
            site_uid,
            actor_uid,
            DomainKind::Platform,
            "BACKUP_LOCAL_SNAPSHOT",
            "DatabaseSnapshot",
            site_uid,
            serde_json::json!({ "snapshot_path": dest_str }),
        )
        .await?;

        Ok(dest)
    }

    /// Compresses and encrypts a raw payload using Argon2id key derivation + AES-256-GCM.
    /// Binary envelope format: `[MAGIC(8) | SALT(16) | NONCE(12) | CIPHERTEXT+TAG]`.
    pub fn encrypt_archive_aes256_gcm(plaintext: &[u8], passphrase: &str) -> AppResult<Vec<u8>> {
        if passphrase.len() < 8 {
            return Err(AppError::Validation(
                "backup encryption passphrase must be at least 8 characters".to_string(),
            ));
        }

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(plaintext)?;
        let compressed = encoder.finish()?;

        let mut salt = [0u8; 16];
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut salt);
        OsRng.fill_bytes(&mut nonce_bytes);

        let key = derive_aes_key(passphrase, &salt)?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| AppError::Crypto(format!("AES-256-GCM init error: {e}")))?;
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, compressed.as_ref())
            .map_err(|e| AppError::Crypto(format!("AES-256-GCM encryption failed: {e}")))?;

        let mut out = Vec::with_capacity(8 + 16 + 12 + ciphertext.len());
        out.extend_from_slice(BACKUP_MAGIC);
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypts and decompresses a Zarish Health AES-256-GCM backup archive.
    pub fn decrypt_archive_aes256_gcm(encrypted: &[u8], passphrase: &str) -> AppResult<Vec<u8>> {
        if encrypted.len() < 36 || &encrypted[..8] != BACKUP_MAGIC {
            return Err(AppError::Crypto(
                "invalid or corrupted Zarish backup archive header".to_string(),
            ));
        }

        let salt = &encrypted[8..24];
        let nonce_bytes = &encrypted[24..36];
        let ciphertext = &encrypted[36..];

        let key = derive_aes_key(passphrase, salt)?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| AppError::Crypto(format!("AES-256-GCM init error: {e}")))?;
        let nonce = Nonce::from_slice(nonce_bytes);

        let compressed = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| AppError::Crypto("backup decryption failed: invalid passphrase or tampered archive".to_string()))?;

        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut plaintext = Vec::new();
        decoder.read_to_end(&mut plaintext)?;
        Ok(plaintext)
    }

    /// Snapshots `zarish.db`, compresses, encrypts with AES-256-GCM, and writes to `out_file`.
    pub async fn export_encrypted_bundle(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        passphrase: &str,
        out_file: &Path,
    ) -> AppResult<BackupManifest> {
        CanonicalUid::parse(site_uid)?;
        if let Some(parent) = out_file.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        let temp_snapshot = std::env::temp_dir().join(format!(
            "zarish_vac_{}_{}.db",
            site_uid,
            Uuid::new_v4()
        ));
        let temp_str = temp_snapshot.to_string_lossy().into_owned();

        sqlx::query("VACUUM INTO ?1")
            .bind(&temp_str)
            .execute(db.pool())
            .await?;

        let raw_db = tokio::fs::read(&temp_snapshot).await?;
        let _ = tokio::fs::remove_file(&temp_snapshot).await;

        let encrypted = Self::encrypt_archive_aes256_gcm(&raw_db, passphrase)?;
        tokio::fs::write(out_file, &encrypted).await?;

        let sha256_hex = sha256_hex(&encrypted);
        let backup_id = Uuid::new_v4().to_string();

        AuditService::log_system_event(
            db,
            site_uid,
            actor_uid,
            DomainKind::Platform,
            "BACKUP_ENCRYPTED_EXPORT",
            "BackupArchive",
            site_uid,
            serde_json::json!({
                "backup_id": backup_id,
                "sha256": sha256_hex,
                "encrypted_bytes": encrypted.len(),
            }),
        )
        .await?;

        Ok(BackupManifest {
            backup_id,
            site_uid: site_uid.to_string(),
            archive_path: out_file.to_string_lossy().into_owned(),
            uncompressed_bytes: raw_db.len() as u64,
            encrypted_bytes: encrypted.len() as u64,
            sha256_hex,
            created_at: Utc::now(),
        })
    }

    /// Restores an encrypted Zarish backup archive into `target_db_path` after verifying SQLite magic bytes.
    pub async fn restore_encrypted_bundle(
        encrypted_file: &Path,
        passphrase: &str,
        target_db_path: &Path,
    ) -> AppResult<u64> {
        let encrypted = tokio::fs::read(encrypted_file).await?;
        let restored = Self::decrypt_archive_aes256_gcm(&encrypted, passphrase)?;

        if restored.len() < 16 || &restored[..16] != SQLITE_HEADER_MAGIC {
            return Err(AppError::Crypto(
                "decrypted backup payload is not a valid SQLite 3 database".to_string(),
            ));
        }

        if let Some(parent) = target_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        let staging = target_db_path.with_extension("db.restore_tmp");
        tokio::fs::write(&staging, &restored).await?;
        tokio::fs::rename(&staging, target_db_path).await?;
        Ok(restored.len() as u64)
    }

    /// Uploads an AES-256-GCM encrypted backup archive to Google Drive v3 via multipart upload.
    pub async fn upload_backup_to_gdrive(
        access_token: &str,
        encrypted_file: &Path,
        folder_id: Option<&str>,
    ) -> AppResult<String> {
        let bytes = tokio::fs::read(encrypted_file).await?;
        let file_name = encrypted_file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("zarish_backup.zhbak")
            .to_string();

        let metadata = match folder_id {
            Some(fid) if !fid.trim().is_empty() => serde_json::json!({
                "name": file_name,
                "parents": [fid],
                "mimeType": "application/octet-stream"
            }),
            _ => serde_json::json!({
                "name": file_name,
                "mimeType": "application/octet-stream"
            }),
        };

        let meta_part = Part::text(metadata.to_string())
            .mime_str("application/json")
            .map_err(|e| AppError::Transport(format!("multipart metadata error: {e}")))?;
        let media_part = Part::bytes(bytes)
            .file_name(file_name)
            .mime_str("application/octet-stream")
            .map_err(|e| AppError::Transport(format!("multipart media error: {e}")))?;

        let form = Form::new()
            .part("metadata", meta_part)
            .part("file", media_part);

        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .build()
            .map_err(|e| AppError::Transport(format!("TLS client error: {e}")))?;

        let resp = client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
            .bearer_auth(access_token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| AppError::Transport(format!("Google Drive upload failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::Transport(format!(
                "Google Drive upload returned {status}: {err_body}"
            )));
        }

        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Transport(format!("invalid Drive API response: {e}")))?;

        body.get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| AppError::Transport("Drive response missing file id".to_string()))
    }
}

fn derive_aes_key(passphrase: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AppError::Crypto(format!("Argon2 parameter error: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Crypto(format!("Argon2 key derivation failed: {e}")))?;
    Ok(key)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, Transaction};

use crate::error::{AppError, AppResult};

/// Canonical Zarish Health Entity UID formatted as `ZH-{CC}-{TYPE}-{NNNNNN}`.
/// Example: `ZH-BD-SITE-000104`, `ZH-BD-PAT-000842`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CanonicalUid {
    raw: String,
    country_code: String,
    entity_type: String,
    sequence: u32,
}

impl CanonicalUid {
    /// Formats and validates a canonical UID from country code, entity type, and 1..=999_999 sequence.
    pub fn new(country_code: &str, entity_type: &str, sequence: u32) -> AppResult<Self> {
        let cc = country_code.trim().to_ascii_uppercase();
        let et = entity_type.trim().to_ascii_uppercase();

        validate_country_code(&cc)?;
        validate_entity_type(&et)?;
        if sequence == 0 || sequence > 999_999 {
            return Err(AppError::InvalidUid(
                format!("ZH-{cc}-{et}-{sequence:06}"),
                "sequence number must be between 1 and 999999".to_string(),
            ));
        }

        let raw = format!("ZH-{cc}-{et}-{sequence:06}");
        Ok(Self {
            raw,
            country_code: cc,
            entity_type: et,
            sequence,
        })
    }

    /// Deterministically derives a canonical UID from an arbitrary seed string using SHA-256.
    /// Useful for idempotent offline seeding and deterministic deduplication keys.
    pub fn deterministic(country_code: &str, entity_type: &str, seed_key: &str) -> AppResult<Self> {
        let cc = country_code.trim().to_ascii_uppercase();
        let et = entity_type.trim().to_ascii_uppercase();
        validate_country_code(&cc)?;
        validate_entity_type(&et)?;

        if seed_key.trim().is_empty() {
            return Err(AppError::InvalidUid(
                String::new(),
                "deterministic seed_key cannot be empty".to_string(),
            ));
        }

        let mut hasher = Sha256::new();
        hasher.update(cc.as_bytes());
        hasher.update(b":");
        hasher.update(et.as_bytes());
        hasher.update(b":");
        hasher.update(seed_key.as_bytes());
        let digest = hasher.finalize();

        let num = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
        let sequence = (num % 999_999) + 1;
        Self::new(&cc, &et, sequence)
    }

    /// Parses and validates an existing canonical UID string.
    pub fn parse(input: &str) -> AppResult<Self> {
        let parts: Vec<&str> = input.split('-').collect();
        if parts.len() != 4 {
            return Err(AppError::InvalidUid(
                input.to_string(),
                "expected 4 hyphen-separated segments: ZH-{CC}-{TYPE}-{NNNNNN}".to_string(),
            ));
        }

        if parts[0] != "ZH" {
            return Err(AppError::InvalidUid(
                input.to_string(),
                "canonical UID must begin with 'ZH'".to_string(),
            ));
        }

        let cc = parts[1];
        let et = parts[2];
        let seq_str = parts[3];

        validate_country_code(cc)?;
        validate_entity_type(et)?;

        if seq_str.len() != 6 || !seq_str.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::InvalidUid(
                input.to_string(),
                "sequence segment must be exactly 6 ASCII digits".to_string(),
            ));
        }

        let sequence: u32 = seq_str.parse().map_err(|_| {
            AppError::InvalidUid(input.to_string(), "invalid sequence integer".to_string())
        })?;

        if sequence == 0 {
            return Err(AppError::InvalidUid(
                input.to_string(),
                "sequence segment cannot be 000000".to_string(),
            ));
        }

        Ok(Self {
            raw: input.to_string(),
            country_code: cc.to_string(),
            entity_type: et.to_string(),
            sequence,
        })
    }

    /// Returns true if the given string conforms to `ZH-{CC}-{TYPE}-{NNNNNN}`.
    pub fn is_valid(input: &str) -> bool {
        Self::parse(input).is_ok()
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    pub fn country_code(&self) -> &str {
        &self.country_code
    }

    pub fn entity_type(&self) -> &str {
        &self.entity_type
    }

    pub fn sequence(&self) -> u32 {
        self.sequence
    }
}

impl fmt::Display for CanonicalUid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl From<CanonicalUid> for String {
    fn from(uid: CanonicalUid) -> Self {
        uid.raw
    }
}

impl TryFrom<String> for CanonicalUid {
    type Error = AppError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

/// Allocates the next monotonic canonical UID inside an active SQLite transaction.
pub async fn next_uid_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    country_code: &str,
    entity_type: &str,
) -> AppResult<CanonicalUid> {
    let cc = country_code.trim().to_ascii_uppercase();
    let et = entity_type.trim().to_ascii_uppercase();
    validate_country_code(&cc)?;
    validate_entity_type(&et)?;

    let next_seq: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO uid_sequences (country_code, entity_type, last_seq)
        VALUES (?1, ?2, 1)
        ON CONFLICT(country_code, entity_type)
        DO UPDATE SET last_seq = last_seq + 1
        RETURNING last_seq
        "#,
    )
    .bind(&cc)
    .bind(&et)
    .fetch_one(&mut **tx)
    .await?;

    let seq_u32 = u32::try_from(next_seq).map_err(|_| {
        AppError::InvalidUid(
            format!("ZH-{cc}-{et}-{next_seq}"),
            "UID sequence overflowed 6-digit capacity".to_string(),
        )
    })?;

    CanonicalUid::new(&cc, &et, seq_u32)
}

fn validate_country_code(cc: &str) -> AppResult<()> {
    if cc.len() != 2 || !cc.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(AppError::InvalidUid(
            cc.to_string(),
            "country code must be 2 uppercase ASCII letters (e.g., BD, KE, GL)".to_string(),
        ));
    }
    Ok(())
}

fn validate_entity_type(et: &str) -> AppResult<()> {
    if et.len() < 2 || et.len() > 6 || !et.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(AppError::InvalidUid(
            et.to_string(),
            "entity type must be 2..6 uppercase ASCII letters (e.g., SITE, PAT, ENC, INV)"
                .to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_uid_formatting_and_parsing() {
        let uid = CanonicalUid::new("bd", "site", 104).expect("valid uid");
        assert_eq!(uid.as_str(), "ZH-BD-SITE-000104");
        assert_eq!(uid.country_code(), "BD");
        assert_eq!(uid.entity_type(), "SITE");
        assert_eq!(uid.sequence(), 104);

        let parsed = CanonicalUid::parse("ZH-BD-SITE-000104").expect("parse valid");
        assert_eq!(parsed, uid);
        assert!(CanonicalUid::is_valid("ZH-BD-PAT-000842"));
    }

    #[test]
    fn deterministic_uid_is_stable_and_valid() {
        let first = CanonicalUid::deterministic("bd", "pat", "ukhiya-camp4-ref-991").unwrap();
        let second = CanonicalUid::deterministic("BD", "PAT", "ukhiya-camp4-ref-991").unwrap();
        let other = CanonicalUid::deterministic("BD", "PAT", "ukhiya-camp4-ref-992").unwrap();

        assert_eq!(first, second);
        assert_ne!(first, other);
        assert!(CanonicalUid::is_valid(first.as_str()));
    }

    #[test]
    fn rejects_malformed_uids() {
        assert!(CanonicalUid::parse("BD-SITE-000104").is_err());
        assert!(CanonicalUid::parse("ZH-BGD-SITE-000104").is_err());
        assert!(CanonicalUid::parse("ZH-BD-SITE-104").is_err());
        assert!(CanonicalUid::parse("ZH-BD-SITE-000000").is_err());
        assert!(CanonicalUid::parse("zh-bd-site-000104").is_err());
        assert!(CanonicalUid::new("BD", "PAT", 1_000_000).is_err());
    }
}

use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ReferenceConcept {
    pub uid: String,
    pub system: String,
    pub code: String,
    pub display_en: String,
    pub display_bn: Option<String>,
    pub category: String,
    pub metadata_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceConceptInput {
    pub country_code: String,
    pub system: String,
    pub code: String,
    pub display_en: String,
    pub display_bn: Option<String>,
    pub category: String,
    pub metadata: Option<serde_json::Value>,
}

/// Manages master code lists, geo-boundaries, and indexed ICD-10 / LOINC / SNOMED concepts.
pub struct ReferenceService;

impl ReferenceService {
    /// Batch-upserts terminology concepts or geo-boundaries deterministically using canonical UIDs.
    pub async fn upsert_concepts_batch(
        db: &Database,
        concepts: Vec<ReferenceConceptInput>,
    ) -> AppResult<usize> {
        let mut tx = db.pool().begin().await?;
        let mut count = 0_usize;

        for item in concepts {
            let seed_key = format!("{}::{}", item.system.trim(), item.code.trim());
            let uid = CanonicalUid::deterministic(&item.country_code, "REF", &seed_key)?;
            let meta_str = item
                .metadata
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;

            sqlx::query(
                r#"
                INSERT INTO reference_concepts (
                    uid, system, code, display_en, display_bn, category, metadata_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(system, code)
                DO UPDATE SET
                    display_en = excluded.display_en,
                    display_bn = excluded.display_bn,
                    category = excluded.category,
                    metadata_json = excluded.metadata_json
                "#,
            )
            .bind(uid.as_str())
            .bind(item.system.trim())
            .bind(item.code.trim())
            .bind(item.display_en.trim())
            .bind(item.display_bn.as_deref())
            .bind(item.category.trim())
            .bind(meta_str)
            .execute(&mut *tx)
            .await?;

            count += 1;
        }

        tx.commit().await?;
        Ok(count)
    }

    pub async fn lookup_by_code(
        db: &Database,
        system: &str,
        code: &str,
    ) -> AppResult<ReferenceConcept> {
        sqlx::query_as(
            r#"
            SELECT uid, system, code, display_en, display_bn, category, metadata_json
            FROM reference_concepts
            WHERE system = ?1 AND code = ?2
            "#,
        )
        .bind(system.trim())
        .bind(code.trim())
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("concept '{system}::{code}' not found")))
    }

    pub async fn search_concepts(
        db: &Database,
        system: Option<&str>,
        query: &str,
        limit: i64,
    ) -> AppResult<Vec<ReferenceConcept>> {
        let like_pattern = format!("%{}%", query.trim());
        let capped_limit = limit.clamp(1, 200);

        let rows = if let Some(sys) = system {
            sqlx::query_as(
                r#"
                SELECT uid, system, code, display_en, display_bn, category, metadata_json
                FROM reference_concepts
                WHERE system = ?1
                  AND (code LIKE ?2 OR display_en LIKE ?2 OR COALESCE(display_bn, '') LIKE ?2)
                ORDER BY code ASC
                LIMIT ?3
                "#,
            )
            .bind(sys.trim())
            .bind(&like_pattern)
            .bind(capped_limit)
            .fetch_all(db.pool())
            .await?
        } else {
            sqlx::query_as(
                r#"
                SELECT uid, system, code, display_en, display_bn, category, metadata_json
                FROM reference_concepts
                WHERE code LIKE ?1 OR display_en LIKE ?1 OR COALESCE(display_bn, '') LIKE ?1
                ORDER BY system ASC, code ASC
                LIMIT ?2
                "#,
            )
            .bind(&like_pattern)
            .bind(capped_limit)
            .fetch_all(db.pool())
            .await?
        };

        Ok(rows)
    }

    pub async fn list_geo_boundaries(
        db: &Database,
        country_code: &str,
    ) -> AppResult<Vec<ReferenceConcept>> {
        let prefix = format!("{}-%", country_code.trim().to_ascii_uppercase());
        let rows = sqlx::query_as(
            r#"
            SELECT uid, system, code, display_en, display_bn, category, metadata_json
            FROM reference_concepts
            WHERE category = 'GEO_BOUNDARY' AND code LIKE ?1
            ORDER BY code ASC
            "#,
        )
        .bind(&prefix)
        .fetch_all(db.pool())
        .await?;

        Ok(rows)
    }

    /// Seeds WHO ICD-11 MMS, SNOMED CT GPS, and LOINC terminology concepts from JSON pack.
    pub async fn seed_terminology_pack_from_json(
        db: &Database,
        country_code: &str,
        pack_json: &str,
    ) -> AppResult<usize> {
        let parsed: TerminologyPackFile = serde_json::from_str(pack_json)?;
        let mut tx = db.pool().begin().await?;
        let mut count = 0_usize;

        for c in parsed.concepts {
            let seed_key = format!("{}::{}", c.system.trim(), c.code.trim());
            let uid = CanonicalUid::deterministic(country_code, "REF", &seed_key)?;
            let meta = serde_json::json!({
                "unit": c.unit,
                "ewarsNotifiable": c.ewars_notifiable,
            })
            .to_string();

            sqlx::query(
                r#"
                INSERT INTO reference_concepts (
                    uid, system, code, display_en, display_bn, category, metadata_json,
                    icd10_crosswalk, foundation_uri
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(system, code)
                DO UPDATE SET
                    display_en = excluded.display_en,
                    display_bn = excluded.display_bn,
                    category = excluded.category,
                    metadata_json = excluded.metadata_json,
                    icd10_crosswalk = excluded.icd10_crosswalk,
                    foundation_uri = excluded.foundation_uri
                "#,
            )
            .bind(uid.as_str())
            .bind(c.system.trim())
            .bind(c.code.trim())
            .bind(c.display_en.trim())
            .bind(c.display_bn.as_deref())
            .bind(c.category.trim())
            .bind(&meta)
            .bind(c.icd10_crosswalk.as_deref())
            .bind(c.foundation_uri.as_deref())
            .execute(&mut *tx)
            .await?;

            count += 1;
        }

        tx.commit().await?;
        Ok(count)
    }
}

#[derive(Debug, Clone, Deserialize)]
struct TerminologyPackFile {
    concepts: Vec<TerminologyPackConcept>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminologyPackConcept {
    code: String,
    system: String,
    category: String,
    display_en: String,
    #[serde(default)]
    display_bn: Option<String>,
    #[serde(default)]
    icd10_crosswalk: Option<String>,
    #[serde(default)]
    foundation_uri: Option<String>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    ewars_notifiable: Option<bool>,
}


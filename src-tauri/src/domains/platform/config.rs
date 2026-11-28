use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMapShell {
    pub id: String,
    pub entry: String,
    pub mount_slot: String,
    pub default_route: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMapModule {
    pub id: String,
    pub domain: String,
    pub entry: String,
    pub route: String,
    pub mount_slot: String,
    pub nav_group: String,
    pub labels: HashMap<String, String>,
    pub allowed_roles: Vec<String>,
    pub required_site_types: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportMapManifest {
    pub version: String,
    pub imports: HashMap<String, String>,
    pub shell: ImportMapShell,
    pub modules: Vec<ImportMapModule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureFlags {
    pub offline_wasm_cache: bool,
    pub fhir_auto_sync: bool,
    pub gdrive_auto_backup: bool,
    pub biometric_unlock: bool,
    pub chw_gps_capture: bool,
}

impl Default for FeatureFlags {
    fn default() -> Self {
        Self {
            offline_wasm_cache: true,
            fhir_auto_sync: true,
            gdrive_auto_backup: false,
            biometric_unlock: true,
            chw_gps_capture: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct FormSchemaRecord {
    pub uid: String,
    pub form_id: String,
    pub version: String,
    pub domain: String,
    pub fhir_resource_type: String,
    pub schema_json: String,
    pub is_active: i64,
    pub updated_at: String,
}

/// Runtime loader and validator for `config/importmap.json`, feature flags,
/// and configuration-first JSON Form Schemas.
pub struct ConfigService;

impl ConfigService {
    pub async fn load_importmap_from_file(path: &Path) -> AppResult<ImportMapManifest> {
        let raw = tokio::fs::read_to_string(path).await?;
        Self::parse_and_validate_importmap(&raw)
    }

    pub fn parse_and_validate_importmap(raw_json: &str) -> AppResult<ImportMapManifest> {
        let manifest: ImportMapManifest = serde_json::from_str(raw_json)?;
        Self::validate_importmap(&manifest)?;
        Ok(manifest)
    }

    pub fn validate_importmap(manifest: &ImportMapManifest) -> AppResult<()> {
        if manifest.shell.id != "zh-mfe-shell" {
            return Err(AppError::Validation(format!(
                "shell id must be 'zh-mfe-shell', found '{}'",
                manifest.shell.id
            )));
        }
        if !manifest.imports.contains_key("zh-mfe-shell") {
            return Err(AppError::Validation(
                "importmap.imports must register 'zh-mfe-shell'".to_string(),
            ));
        }

        for module in &manifest.modules {
            if !module.id.starts_with("zh-mfe-") {
                return Err(AppError::Validation(format!(
                    "module '{}' violates canonical 'zh-mfe-*' prefix",
                    module.id
                )));
            }
            if !module.route.starts_with('/') {
                return Err(AppError::Validation(format!(
                    "module '{}' route '{}' must start with '/'",
                    module.id, module.route
                )));
            }
            if !manifest.imports.contains_key(&module.id) {
                return Err(AppError::Validation(format!(
                    "module '{}' is missing from importmap.imports",
                    module.id
                )));
            }
        }

        Ok(())
    }

    /// Returns enabled MFE modules visible to the user's RBAC role and site type.
    pub fn filter_modules_for_context(
        manifest: &ImportMapManifest,
        role_code: &str,
        site_type: &str,
    ) -> Vec<ImportMapModule> {
        let role_upper = role_code.trim().to_ascii_uppercase();
        let site_upper = site_type.trim().to_ascii_uppercase();

        manifest
            .modules
            .iter()
            .filter(|m| m.enabled)
            .filter(|m| {
                m.allowed_roles
                    .iter()
                    .any(|r| r == "*" || r.eq_ignore_ascii_case(&role_upper))
            })
            .filter(|m| {
                m.required_site_types
                    .iter()
                    .any(|s| s == "*" || s.eq_ignore_ascii_case(&site_upper))
            })
            .cloned()
            .collect()
    }

    /// Validates and persists a configuration-first JSON Form Schema into `zarish.db`.
    pub async fn upsert_form_schema(
        db: &Database,
        country_code: &str,
        site_uid: &str,
        actor_uid: &str,
        schema_json: serde_json::Value,
    ) -> AppResult<FormSchemaRecord> {
        CanonicalUid::parse(site_uid)?;

        let meta = schema_json
            .get("x-zh-form")
            .and_then(|v| v.as_object())
            .ok_or_else(|| {
                AppError::Validation("JSON form schema missing 'x-zh-form' metadata object".to_string())
            })?;

        let form_id = meta
            .get("formId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::Validation("x-zh-form.formId is required".to_string()))?;

        let version = meta
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0.0");

        let domain = meta
            .get("domain")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AppError::Validation("x-zh-form.domain is required".to_string()))?;

        let fhir_resource_type = meta
            .get("fhirResourceType")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                AppError::Validation("x-zh-form.fhirResourceType is required".to_string())
            })?;

        if !schema_json
            .get("properties")
            .is_some_and(|v| v.is_object())
        {
            return Err(AppError::Validation(
                "JSON form schema must define a 'properties' object".to_string(),
            ));
        }

        let uid = CanonicalUid::deterministic(country_code, "FORM", form_id)?;
        let raw_schema = serde_json::to_string(&schema_json)?;

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            INSERT INTO form_schemas (
                uid, form_id, version, domain, fhir_resource_type, schema_json, is_active
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
            ON CONFLICT(form_id) DO UPDATE SET
                version = excluded.version,
                domain = excluded.domain,
                fhir_resource_type = excluded.fhir_resource_type,
                schema_json = excluded.schema_json,
                is_active = 1,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            "#,
        )
        .bind(uid.as_str())
        .bind(form_id)
        .bind(version)
        .bind(domain)
        .bind(fhir_resource_type)
        .bind(&raw_schema)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Platform,
                    action: "FORM_SCHEMA_UPSERT",
                    resource_type: "FormSchema",
                    resource_id: uid.as_str(),
                    operation: SyncOperation::Update,
                    payload_json: &schema_json,
                    audit_details_json: &serde_json::json!({
                        "form_id": form_id,
                        "version": version,
                        "domain": domain,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_form_schema(db, form_id).await
    }

    pub async fn get_form_schema(db: &Database, form_id: &str) -> AppResult<FormSchemaRecord> {
        sqlx::query_as(
            r#"
            SELECT uid, form_id, version, domain, fhir_resource_type, schema_json, is_active, updated_at
            FROM form_schemas
            WHERE form_id = ?1
            "#,
        )
        .bind(form_id)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("form schema '{form_id}' not found")))
    }

    pub async fn list_form_schemas(
        db: &Database,
        domain: Option<&str>,
    ) -> AppResult<Vec<FormSchemaRecord>> {
        let rows = if let Some(d) = domain {
            sqlx::query_as(
                r#"
                SELECT uid, form_id, version, domain, fhir_resource_type, schema_json, is_active, updated_at
                FROM form_schemas
                WHERE domain = ?1 AND is_active = 1
                ORDER BY form_id ASC
                "#,
            )
            .bind(d)
            .fetch_all(db.pool())
            .await?
        } else {
            sqlx::query_as(
                r#"
                SELECT uid, form_id, version, domain, fhir_resource_type, schema_json, is_active, updated_at
                FROM form_schemas
                WHERE is_active = 1
                ORDER BY domain ASC, form_id ASC
                "#,
            )
            .fetch_all(db.pool())
            .await?
        };
        Ok(rows)
    }
}

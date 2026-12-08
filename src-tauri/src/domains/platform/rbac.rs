use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum PermissionAction {
    Read,
    Create,
    Update,
    Delete,
    Approve,
    Export,
}

impl PermissionAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Create => "CREATE",
            Self::Update => "UPDATE",
            Self::Delete => "DELETE",
            Self::Approve => "APPROVE",
            Self::Export => "EXPORT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ScopeLevel {
    Organization,
    Country,
    Project,
    Department,
    Site,
}

impl ScopeLevel {
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "ORGANIZATION" => Ok(Self::Organization),
            "COUNTRY" => Ok(Self::Country),
            "PROJECT" => Ok(Self::Project),
            "DEPARTMENT" => Ok(Self::Department),
            "SITE" => Ok(Self::Site),
            other => Err(AppError::Validation(format!(
                "invalid RBAC scope level '{other}'"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Organization => "ORGANIZATION",
            Self::Country => "COUNTRY",
            Self::Project => "PROJECT",
            Self::Department => "DEPARTMENT",
            Self::Site => "SITE",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct RbacPolicy {
    pub uid: String,
    pub role_code: String,
    pub domain: String,
    pub resource_type: String,
    pub actions_json: String,
    pub scope_level: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertPolicyInput {
    pub country_code: String,
    pub role_code: String,
    pub domain: DomainKind,
    pub resource_type: String,
    pub actions: Vec<PermissionAction>,
    pub scope_level: ScopeLevel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessContext {
    pub user_uid: String,
    pub role_code: String,
    pub site_uid: String,
    pub department_uid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceScope {
    pub site_uid: String,
    pub department_uid: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RbacSeedFile {
    policies: Vec<RbacSeedEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RbacSeedEntry {
    role: String,
    domain: String,
    resource: String,
    action: String,
    scope_tier: String,
    effect: String,
}

/// Role-Based and Attribute-Based Access Control enforcement engine
/// scoped to `site_uid` and `department_uid`.
pub struct RbacService;

impl RbacService {
    /// Idempotently seeds the declarative 11-role RBAC/ABAC matrix from `config/rbac-policies.seed.json`.
    pub async fn seed_from_json(
        db: &Database,
        country_code: &str,
        seed_json: &str,
    ) -> AppResult<usize> {
        let parsed: RbacSeedFile = serde_json::from_str(seed_json)?;
        let mut grouped: std::collections::BTreeMap<(String, String, String), (Vec<String>, ScopeLevel)> =
            std::collections::BTreeMap::new();

        for entry in parsed.policies {
            if !entry.effect.eq_ignore_ascii_case("ALLOW") {
                continue;
            }
            let role = entry.role.trim().to_ascii_uppercase();
            let domain = entry.domain.trim().to_ascii_uppercase();
            let resource = entry.resource.trim().to_string();
            let normalized_scope = match entry.scope_tier.trim().to_ascii_uppercase().as_str() {
                "ORG" => "ORGANIZATION",
                other => other,
            };
            let scope = ScopeLevel::parse(normalized_scope)?;

            let expanded_actions: Vec<&str> = match entry.action.trim().to_ascii_uppercase().as_str() {
                "*" => vec!["*"],
                "READ" => vec!["READ"],
                "WRITE" => vec!["CREATE", "UPDATE"],
                "CREATE" => vec!["CREATE"],
                "UPDATE" => vec!["UPDATE"],
                "DELETE" => vec!["DELETE"],
                "APPROVE" => vec!["APPROVE"],
                "EXPORT" => vec!["EXPORT"],
                _ => continue,
            };

            let bucket = grouped
                .entry((role, domain, resource))
                .or_insert_with(|| (Vec::new(), scope));
            bucket.1 = scope;
            for act in expanded_actions {
                if !bucket.0.iter().any(|existing| existing == act) {
                    bucket.0.push(act.to_string());
                }
            }
        }

        let mut tx = db.pool().begin().await?;
        let mut count = 0_usize;

        for ((role, domain, resource), (actions_upper, scope)) in grouped {
            let actions_json = serde_json::to_string(&actions_upper)?;
            let seed_key = format!("{role}::{domain}::{resource}");
            let uid = CanonicalUid::deterministic(country_code, "RBAC", &seed_key)?;

            sqlx::query(
                r#"
                INSERT INTO rbac_policies (
                    uid, role_code, domain, resource_type, actions_json, scope_level
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(role_code, domain, resource_type)
                DO UPDATE SET
                    actions_json = excluded.actions_json,
                    scope_level = excluded.scope_level,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                "#,
            )
            .bind(uid.as_str())
            .bind(&role)
            .bind(&domain)
            .bind(&resource)
            .bind(&actions_json)
            .bind(scope.as_str())
            .execute(&mut *tx)
            .await?;
            count += 1;
        }

        tx.commit().await?;
        Ok(count)
    }

    pub async fn upsert_policy(
        db: &Database,
        actor_uid: &str,
        site_uid: &str,
        input: UpsertPolicyInput,
    ) -> AppResult<RbacPolicy> {
        CanonicalUid::parse(site_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let policy_uid = mutation.next_uid(&input.country_code, "RBAC").await?;
        let role_code = input.role_code.trim().to_ascii_uppercase();
        let actions_vec: Vec<&'static str> = input.actions.iter().map(|a| a.as_str()).collect();
        let actions_json = serde_json::to_string(&actions_vec)?;
        let scope_str = input.scope_level.as_str();

        sqlx::query(
            r#"
            INSERT INTO rbac_policies (
                uid, role_code, domain, resource_type, actions_json, scope_level
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(role_code, domain, resource_type)
            DO UPDATE SET
                actions_json = excluded.actions_json,
                scope_level = excluded.scope_level,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            "#,
        )
        .bind(policy_uid.as_str())
        .bind(&role_code)
        .bind(input.domain.as_str())
        .bind(&input.resource_type)
        .bind(&actions_json)
        .bind(scope_str)
        .execute(&mut **mutation.tx())
        .await?;

        let stored: RbacPolicy = sqlx::query_as(
            r#"
            SELECT uid, role_code, domain, resource_type, actions_json, scope_level, created_at, updated_at
            FROM rbac_policies
            WHERE role_code = ?1 AND domain = ?2 AND resource_type = ?3
            "#,
        )
        .bind(&role_code)
        .bind(input.domain.as_str())
        .bind(&input.resource_type)
        .fetch_one(&mut **mutation.tx())
        .await?;

        let payload = serde_json::to_value(&stored)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Platform,
                    action: "RBAC_POLICY_UPSERT",
                    resource_type: "RbacPolicy",
                    resource_id: &stored.uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(stored)
    }

    /// Evaluates RBAC role permissions and ABAC `site_uid` / `department_uid` scoping.
    pub async fn authorize(
        db: &Database,
        ctx: &AccessContext,
        domain: DomainKind,
        resource_type: &str,
        action: PermissionAction,
        target: &ResourceScope,
    ) -> AppResult<()> {
        if ctx.role_code.eq_ignore_ascii_case("SUPER_ADMIN") {
            return Ok(());
        }

        let policy: Option<RbacPolicy> = sqlx::query_as(
            r#"
            SELECT uid, role_code, domain, resource_type, actions_json, scope_level, created_at, updated_at
            FROM rbac_policies
            WHERE role_code = ?1 AND domain = ?2 AND (resource_type = ?3 OR resource_type = '*')
            ORDER BY CASE WHEN resource_type = ?3 THEN 0 ELSE 1 END
            LIMIT 1
            "#,
        )
        .bind(ctx.role_code.to_ascii_uppercase())
        .bind(domain.as_str())
        .bind(resource_type)
        .fetch_optional(db.pool())
        .await?;

        let policy = policy.ok_or_else(|| {
            AppError::Forbidden(format!(
                "role '{}' lacks policy for {}::{}",
                ctx.role_code,
                domain.as_str(),
                resource_type
            ))
        })?;

        let allowed_actions: Vec<String> = serde_json::from_str(&policy.actions_json)?;
        let required = action.as_str();
        if !allowed_actions.iter().any(|a| a == "*" || a == required) {
            return Err(AppError::Forbidden(format!(
                "role '{}' is not permitted to perform '{}' on {}::{}",
                ctx.role_code,
                required,
                domain.as_str(),
                resource_type
            )));
        }

        match ScopeLevel::parse(&policy.scope_level)? {
            ScopeLevel::Site => {
                if ctx.site_uid != target.site_uid {
                    return Err(AppError::Forbidden(format!(
                        "cross-site access denied: context site '{}' cannot access '{}'",
                        ctx.site_uid, target.site_uid
                    )));
                }
            }
            ScopeLevel::Department => {
                if ctx.site_uid != target.site_uid {
                    return Err(AppError::Forbidden(
                        "cross-site department access denied".to_string(),
                    ));
                }
                if let Some(target_dept) = &target.department_uid {
                    if &ctx.department_uid != target_dept {
                        return Err(AppError::Forbidden(format!(
                            "cross-department access denied: '{}' vs '{}'",
                            ctx.department_uid, target_dept
                        )));
                    }
                }
            }
            ScopeLevel::Organization | ScopeLevel::Country | ScopeLevel::Project => {}
        }

        Ok(())
    }
}

use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Organization {
    pub uid: String,
    pub code: String,
    pub name: String,
    pub legal_type: String,
    pub headquarters_country: String,
    pub default_locale: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CountryMission {
    pub uid: String,
    pub organization_uid: String,
    pub iso_country_code: String,
    pub name: String,
    pub currency: String,
    pub timezone: String,
    pub supported_locales_json: String,
    pub fhir_hub_endpoint: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOffice {
    pub uid: String,
    pub country_uid: String,
    pub name: String,
    pub grant_code: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Department {
    pub uid: String,
    pub project_uid: String,
    pub code: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub uid: String,
    pub department_uid: String,
    pub name: String,
    pub site_type: String,
    pub offline_sync_scope: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteLineage {
    pub organization: Organization,
    pub country_mission: CountryMission,
    pub project_office: ProjectOffice,
    pub department: Department,
    pub site: Site,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HierarchyTree {
    pub organizations: Vec<Organization>,
    pub country_missions: Vec<CountryMission>,
    pub project_offices: Vec<ProjectOffice>,
    pub departments: Vec<Department>,
    pub sites: Vec<Site>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HierarchySeedFile {
    organization: SeedOrganization,
    country_missions: Vec<SeedCountryMission>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedOrganization {
    uid: String,
    code: String,
    name: String,
    legal_type: String,
    headquarters_country: String,
    default_locale: String,
    status: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedCountryMission {
    uid: String,
    organization_uid: String,
    iso_country_code: String,
    name: String,
    currency: String,
    timezone: String,
    supported_locales: Vec<String>,
    fhir_hub_endpoint: Option<String>,
    status: String,
    project_offices: Vec<SeedProjectOffice>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedProjectOffice {
    uid: String,
    country_uid: String,
    name: String,
    grant_code: Option<String>,
    start_date: String,
    end_date: Option<String>,
    status: String,
    departments: Vec<SeedDepartment>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedDepartment {
    uid: String,
    project_uid: String,
    code: String,
    name: String,
    sites: Vec<SeedSite>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedSite {
    uid: String,
    department_uid: String,
    name: String,
    site_type: String,
    offline_sync_scope: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
    status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HierarchySeedStats {
    pub organizations: usize,
    pub country_missions: usize,
    pub project_offices: usize,
    pub departments: usize,
    pub sites: usize,
}

/// Manages the canonical 5-tier organizational tree:
/// `Organization > Country Mission > Project Office > Department > Site`.
pub struct HierarchyService;

impl HierarchyService {
    /// Seeds the 5-tier hierarchy idempotently from `config/hierarchy.seed.json`.
    pub async fn seed_from_json(db: &Database, seed_json: &str) -> AppResult<HierarchySeedStats> {
        let parsed: HierarchySeedFile = serde_json::from_str(seed_json)?;
        CanonicalUid::parse(&parsed.organization.uid)?;

        let mut tx = db.pool().begin().await?;
        let mut stats = HierarchySeedStats {
            organizations: 1,
            country_missions: 0,
            project_offices: 0,
            departments: 0,
            sites: 0,
        };

        sqlx::query(
            r#"
            INSERT INTO organizations (
                uid, code, name, legal_type, headquarters_country, default_locale, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(uid) DO UPDATE SET
                name = excluded.name,
                status = excluded.status,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            "#,
        )
        .bind(&parsed.organization.uid)
        .bind(&parsed.organization.code)
        .bind(&parsed.organization.name)
        .bind(&parsed.organization.legal_type)
        .bind(&parsed.organization.headquarters_country)
        .bind(&parsed.organization.default_locale)
        .bind(&parsed.organization.status)
        .execute(&mut *tx)
        .await?;

        for country in &parsed.country_missions {
            CanonicalUid::parse(&country.uid)?;
            CanonicalUid::parse(&country.organization_uid)?;
            let locales_json = serde_json::to_string(&country.supported_locales)?;

            sqlx::query(
                r#"
                INSERT INTO country_missions (
                    uid, organization_uid, iso_country_code, name, currency,
                    timezone, supported_locales_json, fhir_hub_endpoint, status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(uid) DO UPDATE SET
                    name = excluded.name,
                    fhir_hub_endpoint = excluded.fhir_hub_endpoint,
                    status = excluded.status,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                "#,
            )
            .bind(&country.uid)
            .bind(&country.organization_uid)
            .bind(&country.iso_country_code)
            .bind(&country.name)
            .bind(&country.currency)
            .bind(&country.timezone)
            .bind(&locales_json)
            .bind(&country.fhir_hub_endpoint)
            .bind(&country.status)
            .execute(&mut *tx)
            .await?;
            stats.country_missions += 1;

            for project in &country.project_offices {
                CanonicalUid::parse(&project.uid)?;
                CanonicalUid::parse(&project.country_uid)?;

                sqlx::query(
                    r#"
                    INSERT INTO project_offices (
                        uid, country_uid, name, grant_code, start_date, end_date, status
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                    ON CONFLICT(uid) DO UPDATE SET
                        name = excluded.name,
                        status = excluded.status,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                    "#,
                )
                .bind(&project.uid)
                .bind(&project.country_uid)
                .bind(&project.name)
                .bind(&project.grant_code)
                .bind(&project.start_date)
                .bind(&project.end_date)
                .bind(&project.status)
                .execute(&mut *tx)
                .await?;
                stats.project_offices += 1;

                for dept in &project.departments {
                    CanonicalUid::parse(&dept.uid)?;
                    CanonicalUid::parse(&dept.project_uid)?;

                    sqlx::query(
                        r#"
                        INSERT INTO departments (uid, project_uid, code, name, status)
                        VALUES (?1, ?2, ?3, ?4, 'ACTIVE')
                        ON CONFLICT(uid) DO UPDATE SET
                            name = excluded.name,
                            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                        "#,
                    )
                    .bind(&dept.uid)
                    .bind(&dept.project_uid)
                    .bind(&dept.code)
                    .bind(&dept.name)
                    .execute(&mut *tx)
                    .await?;
                    stats.departments += 1;

                    for site in &dept.sites {
                        CanonicalUid::parse(&site.uid)?;
                        CanonicalUid::parse(&site.department_uid)?;

                        sqlx::query(
                            r#"
                            INSERT INTO sites (
                                uid, department_uid, name, site_type, offline_sync_scope,
                                latitude, longitude, status
                            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                            ON CONFLICT(uid) DO UPDATE SET
                                name = excluded.name,
                                site_type = excluded.site_type,
                                status = excluded.status,
                                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                            "#,
                        )
                        .bind(&site.uid)
                        .bind(&site.department_uid)
                        .bind(&site.name)
                        .bind(&site.site_type)
                        .bind(if site.offline_sync_scope { 1_i64 } else { 0_i64 })
                        .bind(site.latitude)
                        .bind(site.longitude)
                        .bind(&site.status)
                        .execute(&mut *tx)
                        .await?;
                        stats.sites += 1;
                    }
                }
            }
        }

        tx.commit().await?;
        Ok(stats)
    }

    pub async fn create_organization(db: &Database, org: Organization) -> AppResult<Organization> {
        CanonicalUid::parse(&org.uid)?;
        sqlx::query(
            r#"
            INSERT INTO organizations (
                uid, code, name, legal_type, headquarters_country, default_locale, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )
        .bind(&org.uid)
        .bind(&org.code)
        .bind(&org.name)
        .bind(&org.legal_type)
        .bind(&org.headquarters_country)
        .bind(&org.default_locale)
        .bind(&org.status)
        .execute(db.pool())
        .await?;
        Ok(org)
    }

    pub async fn create_site(db: &Database, site: Site) -> AppResult<Site> {
        CanonicalUid::parse(&site.uid)?;
        CanonicalUid::parse(&site.department_uid)?;
        sqlx::query(
            r#"
            INSERT INTO sites (
                uid, department_uid, name, site_type, offline_sync_scope,
                latitude, longitude, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(&site.uid)
        .bind(&site.department_uid)
        .bind(&site.name)
        .bind(&site.site_type)
        .bind(site.offline_sync_scope)
        .bind(site.latitude)
        .bind(site.longitude)
        .bind(&site.status)
        .execute(db.pool())
        .await?;
        Ok(site)
    }

    /// Traverses upward from a `Site` UID to reconstruct its full 5-tier organizational lineage.
    pub async fn get_site_lineage(db: &Database, site_uid: &str) -> AppResult<SiteLineage> {
        CanonicalUid::parse(site_uid)?;

        let site: Site = sqlx::query_as(
            "SELECT uid, department_uid, name, site_type, offline_sync_scope, latitude, longitude, status FROM sites WHERE uid = ?1",
        )
        .bind(site_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("site '{site_uid}' not found")))?;

        let department: Department = sqlx::query_as(
            "SELECT uid, project_uid, code, name, status FROM departments WHERE uid = ?1",
        )
        .bind(&site.department_uid)
        .fetch_one(db.pool())
        .await?;

        let project_office: ProjectOffice = sqlx::query_as(
            "SELECT uid, country_uid, name, grant_code, start_date, end_date, status FROM project_offices WHERE uid = ?1",
        )
        .bind(&department.project_uid)
        .fetch_one(db.pool())
        .await?;

        let country_mission: CountryMission = sqlx::query_as(
            "SELECT uid, organization_uid, iso_country_code, name, currency, timezone, supported_locales_json, fhir_hub_endpoint, status FROM country_missions WHERE uid = ?1",
        )
        .bind(&project_office.country_uid)
        .fetch_one(db.pool())
        .await?;

        let organization: Organization = sqlx::query_as(
            "SELECT uid, code, name, legal_type, headquarters_country, default_locale, status FROM organizations WHERE uid = ?1",
        )
        .bind(&country_mission.organization_uid)
        .fetch_one(db.pool())
        .await?;

        Ok(SiteLineage {
            organization,
            country_mission,
            project_office,
            department,
            site,
        })
    }

    pub async fn get_full_tree(db: &Database) -> AppResult<HierarchyTree> {
        let organizations = sqlx::query_as(
            "SELECT uid, code, name, legal_type, headquarters_country, default_locale, status FROM organizations ORDER BY name",
        )
        .fetch_all(db.pool())
        .await?;

        let country_missions = sqlx::query_as(
            "SELECT uid, organization_uid, iso_country_code, name, currency, timezone, supported_locales_json, fhir_hub_endpoint, status FROM country_missions ORDER BY name",
        )
        .fetch_all(db.pool())
        .await?;

        let project_offices = sqlx::query_as(
            "SELECT uid, country_uid, name, grant_code, start_date, end_date, status FROM project_offices ORDER BY name",
        )
        .fetch_all(db.pool())
        .await?;

        let departments = sqlx::query_as(
            "SELECT uid, project_uid, code, name, status FROM departments ORDER BY name",
        )
        .fetch_all(db.pool())
        .await?;

        let sites = sqlx::query_as(
            "SELECT uid, department_uid, name, site_type, offline_sync_scope, latitude, longitude, status FROM sites ORDER BY name",
        )
        .fetch_all(db.pool())
        .await?;

        Ok(HierarchyTree {
            organizations,
            country_missions,
            project_offices,
            departments,
            sites,
        })
    }

    /// Seeds conditional deployment profiles from `config/deployment-profiles.json`.
    pub async fn seed_deployment_profiles_from_json(
        db: &Database,
        profiles_json: &str,
    ) -> AppResult<usize> {
        let doc: DeploymentProfilesFile = serde_json::from_str(profiles_json)?;
        let mut tx = db.pool().begin().await?;
        let mut count = 0_usize;

        for (idx, profile) in doc.profiles.iter().enumerate() {
            let uid = format!("ZH-GL-PROF-{:06}", idx + 1);
            let is_active = if profile.profile_id == doc.active_profile_id {
                1_i64
            } else {
                0_i64
            };
            let flags_json = serde_json::to_string(&profile.standards)?;

            sqlx::query(
                r#"
                INSERT INTO deployment_profiles (
                    uid, profile_code, organization_name, country_iso, scale_mode,
                    site_equivalence_level, enable_camp_subhierarchy,
                    enable_bd_core_r4_bridge, enable_dicom_imaging, enable_gs1_logistics,
                    feature_flags_json, is_active
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                ON CONFLICT(profile_code) DO UPDATE SET
                    organization_name = excluded.organization_name,
                    scale_mode = excluded.scale_mode,
                    site_equivalence_level = excluded.site_equivalence_level,
                    enable_camp_subhierarchy = excluded.enable_camp_subhierarchy,
                    enable_bd_core_r4_bridge = excluded.enable_bd_core_r4_bridge,
                    enable_dicom_imaging = excluded.enable_dicom_imaging,
                    enable_gs1_logistics = excluded.enable_gs1_logistics,
                    feature_flags_json = excluded.feature_flags_json,
                    is_active = excluded.is_active,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                "#,
            )
            .bind(&uid)
            .bind(&profile.profile_id)
            .bind(&profile.organization_name)
            .bind(&profile.country_iso)
            .bind(&profile.scale_mode)
            .bind(&profile.site_equivalence_level)
            .bind(if profile.enable_camp_subhierarchy { 1_i64 } else { 0_i64 })
            .bind(if profile.standards.enable_bd_core_r4_bridge { 1_i64 } else { 0_i64 })
            .bind(if profile.standards.enable_dicom_imaging { 1_i64 } else { 0_i64 })
            .bind(if profile.standards.enable_gs1_logistics { 1_i64 } else { 0_i64 })
            .bind(&flags_json)
            .bind(is_active)
            .execute(&mut *tx)
            .await?;
            count += 1;
        }

        tx.commit().await?;
        Ok(count)
    }

    /// Seeds canonical 10-column administrative and humanitarian camp nodes (`hierarchy_nodes`).
    pub async fn seed_hierarchy_nodes_from_json(
        db: &Database,
        nodes_json: &str,
        country_code: &str,
    ) -> AppResult<usize> {
        let doc: HierarchyNodesSeedFile = serde_json::from_str(nodes_json)?;
        let mut tx = db.pool().begin().await?;
        let mut count = 0_usize;

        for node in &doc.nodes {
            let node_kind = match node.level_id.as_str() {
                "CAMP" | "BLOCK" | "SUB_BLOCK" => "HUMANITARIAN_CAMP",
                "SITE" => "FACILITY_SITE",
                _ => "GEO_ADMIN",
            };
            let site_equiv = node
                .mapping
                .as_deref()
                .filter(|m| m.starts_with("ZH-") && m.contains("-SITE-"));

            sqlx::query(
                r#"
                INSERT INTO hierarchy_nodes (
                    uuid, name, description, level_id, parent_level_id, child_level_id,
                    path, url, mapping, reference, node_kind, country_code, p_code,
                    parent_uuid, site_equivalence_uid, is_active
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1)
                ON CONFLICT(uuid) DO UPDATE SET
                    name = excluded.name,
                    description = excluded.description,
                    level_id = excluded.level_id,
                    parent_level_id = excluded.parent_level_id,
                    child_level_id = excluded.child_level_id,
                    path = excluded.path,
                    url = excluded.url,
                    mapping = excluded.mapping,
                    reference = excluded.reference,
                    site_equivalence_uid = excluded.site_equivalence_uid,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                "#,
            )
            .bind(&node.uuid)
            .bind(&node.name)
            .bind(&node.description)
            .bind(&node.level_id)
            .bind(&node.parent_level_id)
            .bind(&node.child_level_id)
            .bind(&node.path)
            .bind(&node.url)
            .bind(&node.mapping)
            .bind(&node.reference)
            .bind(node_kind)
            .bind(country_code)
            .bind(&node.reference)
            .bind(&node.parent_level_id)
            .bind(site_equiv)
            .execute(&mut *tx)
            .await?;
            count += 1;
        }

        tx.commit().await?;
        Ok(count)
    }

    /// Lists direct children of a geographic/humanitarian hierarchy node (or root nodes when `parent_uuid` is `None`).
    pub async fn list_geo_children(
        db: &Database,
        parent_uuid: Option<&str>,
    ) -> AppResult<Vec<HierarchyNode>> {
        let rows = match parent_uuid {
            Some(parent) => {
                sqlx::query_as(
                    r#"
                    SELECT uuid, name, description, level_id, parent_level_id, child_level_id,
                           path, url, mapping, reference, node_kind, country_code, p_code,
                           site_equivalence_uid
                    FROM hierarchy_nodes
                    WHERE parent_uuid = ?1 AND is_active = 1
                    ORDER BY path ASC
                    "#,
                )
                .bind(parent)
                .fetch_all(db.pool())
                .await?
            }
            None => {
                sqlx::query_as(
                    r#"
                    SELECT uuid, name, description, level_id, parent_level_id, child_level_id,
                           path, url, mapping, reference, node_kind, country_code, p_code,
                           site_equivalence_uid
                    FROM hierarchy_nodes
                    WHERE parent_uuid IS NULL AND is_active = 1
                    ORDER BY path ASC
                    "#,
                )
                .fetch_all(db.pool())
                .await?
            }
        };
        Ok(rows)
    }

    /// Resolves the 1:1 Organization Site equivalence for a Camp / Block / Sub-Block node.
    pub async fn get_camp_site_equivalence(
        db: &Database,
        geo_node_uuid: &str,
    ) -> AppResult<Option<SiteLineage>> {
        let site_uid: Option<String> = sqlx::query_scalar(
            "SELECT site_equivalence_uid FROM hierarchy_nodes WHERE uuid = ?1 AND is_active = 1",
        )
        .bind(geo_node_uuid)
        .fetch_optional(db.pool())
        .await?
        .flatten();

        match site_uid {
            Some(uid) => Ok(Some(Self::get_site_lineage(db, &uid).await?)),
            None => Ok(None),
        }
    }

    pub async fn list_deployment_profiles(db: &Database) -> AppResult<Vec<DeploymentProfile>> {
        let rows = sqlx::query_as(
            r#"
            SELECT uid, profile_code, organization_name, country_iso, scale_mode,
                   site_equivalence_level, enable_camp_subhierarchy,
                   enable_bd_core_r4_bridge, enable_dicom_imaging, enable_gs1_logistics,
                   is_active
            FROM deployment_profiles
            ORDER BY is_active DESC, profile_code ASC
            "#,
        )
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct HierarchyNode {
    pub uuid: String,
    pub name: String,
    pub description: String,
    pub level_id: String,
    pub parent_level_id: Option<String>,
    pub child_level_id: Option<String>,
    pub path: String,
    pub url: Option<String>,
    pub mapping: Option<String>,
    pub reference: Option<String>,
    pub node_kind: String,
    pub country_code: String,
    pub p_code: Option<String>,
    pub site_equivalence_uid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentProfile {
    pub uid: String,
    pub profile_code: String,
    pub organization_name: String,
    pub country_iso: String,
    pub scale_mode: String,
    pub site_equivalence_level: String,
    pub enable_camp_subhierarchy: i64,
    pub enable_bd_core_r4_bridge: i64,
    pub enable_dicom_imaging: i64,
    pub enable_gs1_logistics: i64,
    pub is_active: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentProfilesFile {
    active_profile_id: String,
    profiles: Vec<DeploymentProfileSeedItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentProfileSeedItem {
    profile_id: String,
    organization_name: String,
    country_iso: String,
    scale_mode: String,
    site_equivalence_level: String,
    enable_camp_subhierarchy: bool,
    standards: DeploymentProfileStandardsSeed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentProfileStandardsSeed {
    #[serde(default)]
    enable_bd_core_r4_bridge: bool,
    #[serde(default)]
    enable_dicom_imaging: bool,
    #[serde(default)]
    enable_gs1_logistics: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct HierarchyNodesSeedFile {
    nodes: Vec<HierarchyNodeSeedItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct HierarchyNodeSeedItem {
    uuid: String,
    name: String,
    description: String,
    level_id: String,
    parent_level_id: Option<String>,
    child_level_id: Option<String>,
    path: String,
    url: Option<String>,
    mapping: Option<String>,
    reference: Option<String>,
}


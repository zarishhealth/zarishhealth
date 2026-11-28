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
}

pub mod api;
pub mod db;
pub mod domains;
pub mod error;
pub mod event_bus;
pub mod workers;

pub use error::{AppError, AppResult};

use std::path::{Path, PathBuf};

use tauri::{Manager, RunEvent};
use tokio::sync::watch;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::api::{ipc, serve_loopback, AppState};
use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::erp::InventoryService;
use crate::domains::platform::{
    ConfigService, HierarchyService, PlatformServices, RbacService, ReferenceService,
};
use crate::event_bus::EventBus;
use crate::workers::{FhirSyncConfig, FhirSyncWorker, GdriveBackupConfig, GdriveBackupWorker};

struct WorkerShutdownGuards {
    sync_shutdown: watch::Sender<bool>,
    backup_shutdown: watch::Sender<bool>,
}

/// Initializes SQLite WAL persistence, seeds configuration-first hierarchy & schemas,
/// starts background Tokio workers and the `127.0.0.1:8181` Axum loopback server,
/// and launches the Tauri v2 desktop/mobile runtime.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("zarishhealth=info,zarishhealth_lib=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    let result = tauri::Builder::default()
        .setup(|app| {
            let data_dir = resolve_data_dir(app);
            let resource_dir = app.path().resource_dir().ok();

            let (app_state, guards) = tauri::async_runtime::block_on(async move {
                bootstrap_runtime(data_dir, resource_dir).await
            })
            .map_err(|err| -> Box<dyn std::error::Error> { Box::new(err) })?;

            app.manage(app_state.clone());
            app.manage(guards);

            let loopback_addr = std::env::var("ZARISH_LOOPBACK_ADDR")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "127.0.0.1:8181".to_string());

            tauri::async_runtime::spawn(async move {
                if let Err(err) = serve_loopback(app_state, &loopback_addr).await {
                    error!(error = %err, "Zarish Health Axum loopback server terminated");
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // 1..10 Core Platform & Governance
            ipc::ipc_health_check,
            ipc::ipc_auth_login,
            ipc::ipc_auth_logout,
            ipc::ipc_auth_start_oauth_loopback,
            ipc::ipc_identity_create_user,
            ipc::ipc_identity_list_site_users,
            ipc::ipc_hierarchy_seed,
            ipc::ipc_hierarchy_get_tree,
            ipc::ipc_hierarchy_get_site_lineage,
            ipc::ipc_rbac_upsert_policy,
            ipc::ipc_rbac_check_authorize,
            ipc::ipc_reference_upsert_concepts,
            ipc::ipc_reference_search,
            ipc::ipc_config_get_importmap,
            ipc::ipc_config_upsert_form_schema,
            ipc::ipc_config_list_form_schemas,
            ipc::ipc_sync_summary,
            ipc::ipc_sync_list_conflicts,
            ipc::ipc_sync_resolve_conflict,
            ipc::ipc_sync_trigger_now,
            ipc::ipc_backup_export_encrypted,
            ipc::ipc_backup_restore_from_gdrive,
            ipc::ipc_audit_query,
            ipc::ipc_audit_verify_chain,
            ipc::ipc_files_store,
            ipc::ipc_files_list,
            ipc::ipc_files_read,
            // 11..21 EHR & Clinical (HL7 FHIR R5)
            ipc::ipc_ehr_patient_register,
            ipc::ipc_ehr_patient_get,
            ipc::ipc_ehr_patient_search,
            ipc::ipc_ehr_visit_check_in,
            ipc::ipc_ehr_visit_waiting_queue,
            ipc::ipc_ehr_visit_advance_status,
            ipc::ipc_ehr_encounter_record,
            ipc::ipc_ehr_encounter_list_by_patient,
            ipc::ipc_ehr_observation_record,
            ipc::ipc_ehr_observation_list_by_patient,
            ipc::ipc_ehr_condition_record,
            ipc::ipc_ehr_allergy_record,
            ipc::ipc_ehr_condition_list_problems,
            ipc::ipc_ehr_medication_prescribe,
            ipc::ipc_ehr_medication_dispense,
            ipc::ipc_ehr_medication_list_active,
            ipc::ipc_ehr_immunization_record,
            ipc::ipc_ehr_immunization_overdue,
            ipc::ipc_ehr_lab_create_order,
            ipc::ipc_ehr_lab_record_result,
            ipc::ipc_ehr_lab_critical_results,
            ipc::ipc_ehr_imaging_record,
            ipc::ipc_ehr_imaging_list_by_patient,
            ipc::ipc_ehr_program_enroll,
            ipc::ipc_ehr_program_list_cohorts,
            ipc::ipc_ehr_consent_record,
            ipc::ipc_ehr_consent_check,
            // 22..29 Humanitarian ERP
            ipc::ipc_erp_inventory_receive,
            ipc::ipc_erp_inventory_allocate_fefo,
            ipc::ipc_erp_inventory_list_stock,
            ipc::ipc_erp_inventory_alerts,
            ipc::ipc_erp_warehouse_initiate_transfer,
            ipc::ipc_erp_warehouse_confirm_grn,
            ipc::ipc_erp_warehouse_record_cold_chain,
            ipc::ipc_erp_procurement_create_pr,
            ipc::ipc_erp_procurement_advance_rfq,
            ipc::ipc_erp_procurement_issue_po,
            ipc::ipc_erp_procurement_complete_grn,
            ipc::ipc_erp_finance_post_voucher,
            ipc::ipc_erp_finance_burn_rate,
            ipc::ipc_erp_finance_list_ledger,
            ipc::ipc_erp_grant_create,
            ipc::ipc_erp_grant_check_budget,
            ipc::ipc_erp_hr_register_staff,
            ipc::ipc_erp_hr_list_staff,
            ipc::ipc_erp_hr_log_attendance,
            ipc::ipc_erp_hr_approve_leave,
            ipc::ipc_erp_fleet_dispatch,
            ipc::ipc_erp_fleet_complete_trip,
            ipc::ipc_erp_asset_register,
            ipc::ipc_erp_asset_list_calibration_due,
            // 30..34 NGO Beneficiary, Outreach & MEAL
            ipc::ipc_ngo_beneficiary_enroll,
            ipc::ipc_ngo_beneficiary_distribute_aid,
            ipc::ipc_ngo_outreach_log_visit,
            ipc::ipc_ngo_outreach_list_referrals,
            ipc::ipc_ngo_assessment_submit,
            ipc::ipc_ngo_assessment_list,
            ipc::ipc_ngo_meal_aggregate,
            ipc::ipc_ngo_sitrep_generate,
            ipc::ipc_ngo_sitrep_detect_outbreaks,
        ])
        .build(tauri::generate_context!());

    let app = match result {
        Ok(app) => app,
        Err(err) => {
            error!(error = %err, "failed to initialize Zarish Health Tauri v2 application");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(guards) = app_handle.try_state::<WorkerShutdownGuards>() {
                let _ = guards.sync_shutdown.send(true);
                let _ = guards.backup_shutdown.send(true);
            }
        }
    });
}

fn resolve_data_dir(app: &tauri::App) -> PathBuf {
    if let Ok(custom) = std::env::var("ZARISH_DATA_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./zarish-data"))
}

async fn bootstrap_runtime(
    data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
) -> AppResult<(AppState, WorkerShutdownGuards)> {
    tokio::fs::create_dir_all(&data_dir).await?;
    let db_path = data_dir.join("zarish.db");
    let attachments_dir = data_dir.join("attachments");
    let backup_staging_dir = data_dir.join("backups");
    tokio::fs::create_dir_all(&backup_staging_dir).await?;

    let db = Database::connect_path(&db_path, EventBus::default()).await?;

    // Idempotent initial 5-tier organizational hierarchy seeding
    let org_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations")
        .fetch_one(db.pool())
        .await?;
    if org_count == 0 {
        let seed_json = load_config_text(
            resource_dir.as_deref(),
            "hierarchy.seed.json",
            include_str!("../../config/hierarchy.seed.json"),
        )
        .await;
        let stats = HierarchyService::seed_from_json(&db, &seed_json).await?;
        info!(
            organizations = stats.organizations,
            sites = stats.sites,
            "seeded initial Zarish Health 5-tier hierarchy"
        );
    }

    let default_site_uid = resolve_default_site_uid(&db).await?;
    let country_code = CanonicalUid::parse(&default_site_uid)
        .map(|u| u.country_code().to_string())
        .unwrap_or_else(|_| "BD".to_string());

    // Seed conditional deployment profiles, 10-column Admin 0-5 + Camp/Block/Sub-Block hierarchy,
    // 11-role RBAC policies, WHO ICD-11/SNOMED/LOINC terminology, and all 25 JSON form schemas.
    let profiles_json = load_config_text(
        resource_dir.as_deref(),
        "deployment-profiles.json",
        include_str!("../../config/deployment-profiles.json"),
    )
    .await;
    let _ = HierarchyService::seed_deployment_profiles_from_json(&db, &profiles_json).await?;

    let geo_nodes_json = load_config_text(
        resource_dir.as_deref(),
        "geo/bd-cpi-rohingya-hierarchy.json",
        include_str!("../../config/geo/bd-cpi-rohingya-hierarchy.json"),
    )
    .await;
    let _ = HierarchyService::seed_hierarchy_nodes_from_json(&db, &geo_nodes_json, &country_code)
        .await?;

    let rbac_seed_json = load_config_text(
        resource_dir.as_deref(),
        "rbac-policies.seed.json",
        include_str!("../../config/rbac-policies.seed.json"),
    )
    .await;
    let _ = RbacService::seed_from_json(&db, &country_code, &rbac_seed_json).await?;

    let terminology_json = load_config_text(
        resource_dir.as_deref(),
        "terminology/icd11-snomed-loinc.json",
        include_str!("../../config/terminology/icd11-snomed-loinc.json"),
    )
    .await;
    let _ = ReferenceService::seed_terminology_pack_from_json(&db, &country_code, &terminology_json)
        .await?;

    // Idempotent initial JSON Form Schemas seeding (all 25 EHR / ERP / NGO forms)
    seed_default_form_schemas(&db, &country_code, &default_site_uid).await?;

    let importmap_raw = load_config_text(
        resource_dir.as_deref(),
        "importmap.json",
        include_str!("../../config/importmap.json"),
    )
    .await;
    let importmap = ConfigService::parse_and_validate_importmap(&importmap_raw)?;
    let platform = PlatformServices::init(attachments_dir.clone()).await?;

    // Spawn background Tokio domain & sync workers cleanly inside active runtime
    let _dispense_listener =
        InventoryService::spawn_medication_dispense_listener(db.clone(), country_code);

    let mut sync_cfg = FhirSyncConfig::for_site(&default_site_uid);
    sync_cfg.hub_base_url = std::env::var("ZARISH_FHIR_HUB_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let (_sync_handle, sync_shutdown) = FhirSyncWorker::spawn(db.clone(), sync_cfg);

    let backup_cfg = GdriveBackupConfig {
        site_uid: default_site_uid.clone(),
        actor_uid: "SYSTEM".to_string(),
        attachments_dir: attachments_dir.clone(),
        local_staging_dir: backup_staging_dir.clone(),
        interval_secs: 3600,
        access_token: None,
        passphrase: None,
        folder_id: None,
    };
    let (_backup_handle, backup_shutdown) = GdriveBackupWorker::spawn(db.clone(), backup_cfg);

    let app_state = AppState {
        db,
        platform,
        importmap,
        attachments_dir,
        backup_staging_dir,
        default_site_uid,
    };

    Ok((
        app_state,
        WorkerShutdownGuards {
            sync_shutdown,
            backup_shutdown,
        },
    ))
}

async fn resolve_default_site_uid(db: &Database) -> AppResult<String> {
    if let Ok(env_site) = std::env::var("ZARISH_SITE_UID") {
        let trimmed = env_site.trim();
        if !trimmed.is_empty() && CanonicalUid::is_valid(trimmed) {
            return Ok(trimmed.to_string());
        }
    }

    let preferred: Option<String> =
        sqlx::query_scalar("SELECT uid FROM sites WHERE uid = 'ZH-BD-SITE-000104' LIMIT 1")
            .fetch_optional(db.pool())
            .await?;
    if let Some(uid) = preferred {
        return Ok(uid);
    }

    let first_active: Option<String> =
        sqlx::query_scalar("SELECT uid FROM sites WHERE status = 'ACTIVE' ORDER BY uid ASC LIMIT 1")
            .fetch_optional(db.pool())
            .await?;

    Ok(first_active.unwrap_or_else(|| "ZH-BD-SITE-000104".to_string()))
}

async fn seed_default_form_schemas(
    db: &Database,
    country_code: &str,
    site_uid: &str,
) -> AppResult<()> {
    let existing = ConfigService::list_form_schemas(db, None).await?;
    let bundled_forms: [(&str, &str); 25] = [
        ("zh-form-patient-registration", include_str!("../../config/forms/patient-registration.json")),
        ("zh-form-clinical-triage", include_str!("../../config/forms/clinical-triage.json")),
        ("zh-form-vitals-capture", include_str!("../../config/forms/vitals-capture.json")),
        ("zh-form-opd-consultation-soap", include_str!("../../config/forms/opd-consultation-soap.json")),
        ("zh-form-anc-maternal-visit", include_str!("../../config/forms/anc-maternal-visit.json")),
        ("zh-form-pnc-neonatal-check", include_str!("../../config/forms/pnc-neonatal-check.json")),
        ("zh-form-cmam-nutrition-screen", include_str!("../../config/forms/cmam-nutrition-screen.json")),
        ("zh-form-epi-immunization-record", include_str!("../../config/forms/epi-immunization-record.json")),
        ("zh-form-lab-order-requisition", include_str!("../../config/forms/lab-order-requisition.json")),
        ("zh-form-lab-result-verification", include_str!("../../config/forms/lab-result-verification.json")),
        ("zh-form-imaging-study-dicom", include_str!("../../config/forms/imaging-study-dicom.json")),
        ("zh-form-chronic-ncd-tb-hiv-followup", include_str!("../../config/forms/chronic-ncd-tb-hiv-followup.json")),
        ("zh-form-condition-allergy-consent", include_str!("../../config/forms/condition-allergy-consent.json")),
        ("zh-form-erp-gs1-stock-intake-grn", include_str!("../../config/forms/erp-gs1-stock-intake-grn.json")),
        ("zh-form-erp-iehk-kit-breakdown", include_str!("../../config/forms/erp-iehk-kit-breakdown.json")),
        ("zh-form-erp-cold-chain-log", include_str!("../../config/forms/erp-cold-chain-log.json")),
        ("zh-form-erp-warehouse-transfer-waybill", include_str!("../../config/forms/erp-warehouse-transfer-waybill.json")),
        ("zh-form-erp-purchase-requisition", include_str!("../../config/forms/erp-purchase-requisition.json")),
        ("zh-form-erp-petty-cash-voucher", include_str!("../../config/forms/erp-petty-cash-voucher.json")),
        ("zh-form-erp-fleet-asset-dispatch", include_str!("../../config/forms/erp-fleet-asset-dispatch.json")),
        ("zh-form-beneficiary-household-enrollment", include_str!("../../config/forms/beneficiary-household-enrollment.json")),
        ("zh-form-household-assessment", include_str!("../../config/forms/household-assessment.json")),
        ("zh-form-chw-home-visit-referral", include_str!("../../config/forms/chw-home-visit-referral.json")),
        ("zh-form-aid-distribution-log", include_str!("../../config/forms/aid-distribution-log.json")),
        ("zh-form-ewars-surveillance-sitrep", include_str!("../../config/forms/ewars-surveillance-sitrep.json")),
    ];

    for (expected_id, raw_json) in bundled_forms {
        let parsed: serde_json::Value = serde_json::from_str(raw_json)?;
        let form_id = parsed
            .get("x-zh-form")
            .and_then(|m| m.get("formId"))
            .and_then(|v| v.as_str())
            .unwrap_or(expected_id);

        if existing.iter().any(|rec| rec.form_id == form_id) {
            continue;
        }

        if let Err(err) =
            ConfigService::upsert_form_schema(db, country_code, site_uid, "SYSTEM", parsed).await
        {
            warn!(form_id = %form_id, error = %err, "failed to seed bundled form schema");
        }
    }

    Ok(())
}

async fn load_config_text(
    resource_dir: Option<&Path>,
    relative_name: &str,
    embedded_fallback: &str,
) -> String {
    if let Some(dir) = resource_dir {
        let candidate = dir.join("config").join(relative_name);
        if let Ok(contents) = tokio::fs::read_to_string(&candidate).await {
            return contents;
        }
    }
    embedded_fallback.to_string()
}

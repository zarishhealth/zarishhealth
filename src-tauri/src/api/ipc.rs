use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine as _;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::api::{
    enforce_admin_role, enforce_rbac, enforce_site_scope, resolve_confined_backup_path,
    resolve_confined_restore_paths, AppState,
};
use crate::domains::ehr::{
    CareProgramKind, CheckInVisitInput, ConditionService, ConsentService, CreateLabOrderInput,
    EncounterService, EnrollCareProgramInput, FhirAllergyIntolerance, FhirCondition, FhirConsent,
    FhirDiagnosticReport, FhirEncounter, FhirImagingStudy, FhirImmunization,
    FhirMedicationDispense, FhirMedicationRequest, FhirObservation, FhirPatient, FhirServiceRequest,
    ImagingService, ImmunizationService, LabService, MedicationService, ObservationService,
    OverdueImmunizationAlert, PatientService, PrescribeMedicationInput, ProgramEnrollment,
    ProgramService, QueueStatus, RecordAllergyInput, RecordConditionInput, RecordConsentInput,
    RecordEncounterInput, RecordImagingStudyInput, RecordImmunizationInput, RecordLabResultInput,
    RecordObservationInput, RecordedObservationResult, RegisterPatientRequest, VisitQueueItem,
    VisitService, CriticalLabResultAlert, DispenseMedicationCommand,
};
use crate::domains::erp::{
    AssetService, AttendanceLog, BiomedicalAsset, ColdChainLog, ConfirmGrnTransferInput,
    CreateGrantInput, CreatePurchaseRequestInput, DispatchVehicleInput, FefoBatchDeduction,
    FinanceLedgerEntry, FinanceService, FleetDispatchLog, FleetService, GrantAgreement,
    GrantBurnRateReport, GrantBudgetCheck, GrantService, HrService, InitiateTransferInput,
    InventoryBatch, InventoryService, LogAttendanceInput, PostVoucherInput, ProcurementRecord,
    ProcurementService, ReceiveBatchInput, RecordColdChainInput, RegisterAssetInput,
    RegisterStaffInput, StaffMember, StockAlert, WarehouseService, WarehouseTransfer,
};
use crate::domains::ngo::{
    AssessmentService, BeneficiaryRecord, BeneficiaryService, DistributeAidInput,
    EnrollBeneficiaryInput, GenerateSitrepInput, LogOutreachVisitInput, MealKpiSnapshot,
    MealService, OutbreakAlert, OutreachService, OutreachVisit, RapidAssessment, SitrepService,
    SituationReport, SubmitAssessmentInput,
};
use crate::domains::platform::{
    AccessContext, AuditChainReport, AuditEntry, AuditQueryFilter, AuditService, AuthService,
    AuthSession, ConfigService, ConflictResolutionStrategy, CreateUserInput, FileService,
    FormSchemaRecord, HierarchySeedStats, HierarchyService, HierarchyTree, IdentityService,
    ImportMapManifest, OAuthLoopbackInit, PermissionAction, RbacPolicy, RbacService,
    ReferenceConcept, ReferenceConceptInput, ReferenceService, ResourceScope, SiteLineage,
    StoredAttachment, SyncQueueEntry, SyncService, SyncSummary, UpsertPolicyInput, UserProfile,
};
use crate::error::AppError;
use crate::event_bus::DomainKind;
use crate::workers::{
    DisasterRecoveryResult, FhirSyncConfig, FhirSyncCycleReport, FhirSyncWorker,
    GdriveBackupWorker, ZeroKnowledgeBackupReport,
};

fn ipc_err(err: AppError) -> String {
    err.to_string()
}

async fn validate_ipc_session(state: &AppState, token: &str) -> Result<AuthSession, String> {
    state
        .platform
        .auth
        .validate_session(token)
        .await
        .map_err(ipc_err)
}

#[derive(Debug, Deserialize)]
pub struct IpcLoginRequest {
    pub username: String,
    pub secret: String,
    pub site_uid: String,
}

#[derive(Debug, Deserialize)]
pub struct IpcAttachmentInput {
    pub country_code: String,
    pub owner_resource_uid: String,
    pub file_name: String,
    pub mime_type: String,
    pub base64_bytes: String,
}

#[derive(Debug, Serialize)]
pub struct IpcAttachmentRead {
    pub metadata: StoredAttachment,
    pub base64_bytes: String,
}

#[derive(Debug, Deserialize)]
pub struct IpcExportBackupRequest {
    pub passphrase: String,
    pub archive_name: Option<String>,
    pub gdrive_access_token: Option<String>,
    pub gdrive_folder_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct IpcRestoreBackupRequest {
    pub gdrive_access_token: String,
    pub gdrive_file_id: String,
    pub expected_archive_sha256: Option<String>,
    pub passphrase: String,
    pub target_db_path: String,
    pub target_attachments_dir: String,
}

// ----------------------------------------------------------------------------
// 1..10 CORE PLATFORM & GOVERNANCE IPC COMMANDS
// ----------------------------------------------------------------------------

#[tauri::command]
pub async fn ipc_health_check(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let clock = state.db.current_lamport_clock().await.map_err(ipc_err)?;
    Ok(serde_json::json!({
        "status": "OK",
        "siteUid": state.default_site_uid,
        "lamportClock": clock,
    }))
}

#[tauri::command]
pub async fn ipc_auth_login(
    state: State<'_, AppState>,
    payload: IpcLoginRequest,
) -> Result<AuthSession, String> {
    state
        .platform
        .auth
        .authenticate_offline(&state.db, &payload.username, &payload.secret, &payload.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_auth_logout(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<(), String> {
    state
        .platform
        .auth
        .revoke_session(&session_token)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_auth_start_oauth_loopback(
    state: State<'_, AppState>,
    session_token: String,
    client_id: String,
    scopes: Vec<String>,
) -> Result<OAuthLoopbackInit, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    let refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
    let (init, _handle) = AuthService::start_google_oauth_loopback(&client_id, &refs)
        .await
        .map_err(ipc_err)?;
    Ok(init)
}

#[tauri::command]
pub async fn ipc_identity_create_user(
    state: State<'_, AppState>,
    session_token: String,
    input: CreateUserInput,
) -> Result<UserProfile, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "User",
        PermissionAction::Create,
        &input.site_uid,
        Some(&input.department_uid),
    )
    .await
    .map_err(ipc_err)?;

    IdentityService::create_user(&state.db, &session.user_uid, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_identity_list_site_users(
    state: State<'_, AppState>,
    session_token: String,
    site_uid: String,
) -> Result<Vec<UserProfile>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "User",
        PermissionAction::Read,
        &site_uid,
        None,
    )
    .await
    .map_err(ipc_err)?;

    IdentityService::list_users_by_site(&state.db, &site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_hierarchy_seed(
    state: State<'_, AppState>,
    session_token: String,
    seed_json: String,
) -> Result<HierarchySeedStats, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "Hierarchy",
        PermissionAction::Update,
        &session.site_uid,
        None,
    )
    .await
    .map_err(ipc_err)?;

    HierarchyService::seed_from_json(&state.db, &seed_json)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_hierarchy_get_tree(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<HierarchyTree, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    HierarchyService::get_full_tree(&state.db)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_hierarchy_get_site_lineage(
    state: State<'_, AppState>,
    session_token: String,
    site_uid: String,
) -> Result<SiteLineage, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    HierarchyService::get_site_lineage(&state.db, &site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_rbac_upsert_policy(
    state: State<'_, AppState>,
    session_token: String,
    input: UpsertPolicyInput,
) -> Result<RbacPolicy, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "RbacPolicy",
        PermissionAction::Update,
        &session.site_uid,
        None,
    )
    .await
    .map_err(ipc_err)?;

    RbacService::upsert_policy(&state.db, &session.user_uid, &session.site_uid, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_rbac_check_authorize(
    state: State<'_, AppState>,
    session_token: String,
    domain: DomainKind,
    resource_type: String,
    action: PermissionAction,
    target_site_uid: String,
    target_department_uid: Option<String>,
) -> Result<bool, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let ctx = AccessContext {
        user_uid: session.user_uid,
        role_code: session.role_code,
        site_uid: session.site_uid,
        department_uid: session.department_uid,
    };
    RbacService::authorize(
        &state.db,
        &ctx,
        domain,
        &resource_type,
        action,
        &ResourceScope {
            site_uid: target_site_uid,
            department_uid: target_department_uid,
        },
    )
    .await
    .map(|_| true)
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_reference_upsert_concepts(
    state: State<'_, AppState>,
    session_token: String,
    concepts: Vec<ReferenceConceptInput>,
) -> Result<usize, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "ReferenceConcept",
        PermissionAction::Create,
        &session.site_uid,
        None,
    )
    .await
    .map_err(ipc_err)?;

    ReferenceService::upsert_concepts_batch(&state.db, concepts)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_reference_search(
    state: State<'_, AppState>,
    session_token: String,
    system: Option<String>,
    query: String,
    limit: i64,
) -> Result<Vec<ReferenceConcept>, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    ReferenceService::search_concepts(&state.db, system.as_deref(), &query, limit)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_config_get_importmap(
    state: State<'_, AppState>,
) -> Result<ImportMapManifest, String> {
    Ok(state.importmap.clone())
}

#[tauri::command]
pub async fn ipc_config_upsert_form_schema(
    state: State<'_, AppState>,
    session_token: String,
    country_code: String,
    schema_json: serde_json::Value,
) -> Result<FormSchemaRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    ConfigService::upsert_form_schema(
        &state.db,
        &country_code,
        &session.site_uid,
        &session.user_uid,
        schema_json,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_config_list_form_schemas(
    state: State<'_, AppState>,
    session_token: String,
    domain: Option<String>,
) -> Result<Vec<FormSchemaRecord>, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    ConfigService::list_form_schemas(&state.db, domain.as_deref())
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_sync_summary(
    state: State<'_, AppState>,
    session_token: String,
    site_uid: Option<String>,
) -> Result<SyncSummary, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let target = match site_uid {
        Some(uid) => {
            enforce_site_scope(&session, &uid).map_err(ipc_err)?;
            uid
        }
        None => session.site_uid,
    };
    SyncService::get_sync_summary(&state.db, &target)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_sync_list_conflicts(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<SyncQueueEntry>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    SyncService::list_conflicts(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_sync_resolve_conflict(
    state: State<'_, AppState>,
    session_token: String,
    queue_id: String,
    strategy: ConflictResolutionStrategy,
) -> Result<SyncQueueEntry, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    SyncService::resolve_conflict(&state.db, &session.user_uid, &queue_id, strategy)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_sync_trigger_now(
    state: State<'_, AppState>,
    session_token: String,
    hub_base_url: Option<String>,
) -> Result<FhirSyncCycleReport, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let client = FhirSyncWorker::build_tls13_client(20).map_err(ipc_err)?;
    let mut cfg = FhirSyncConfig::for_site(session.site_uid);
    cfg.hub_base_url = hub_base_url;
    FhirSyncWorker::sync_once(&state.db, &client, &cfg)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_backup_export_encrypted(
    state: State<'_, AppState>,
    session_token: String,
    req: IpcExportBackupRequest,
) -> Result<ZeroKnowledgeBackupReport, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_admin_role(&session).map_err(ipc_err)?;
    let out_path =
        resolve_confined_backup_path(&state.backup_staging_dir, req.archive_name, &session.site_uid)
            .map_err(ipc_err)?;
    let mut report = GdriveBackupWorker::create_encrypted_snapshot_bundle(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &state.attachments_dir,
        &req.passphrase,
        &out_path,
    )
    .await
    .map_err(ipc_err)?;

    if let Some(ref token) = req.gdrive_access_token {
        let fid = GdriveBackupWorker::upload_to_gdrive(
            token,
            &out_path,
            &session.site_uid,
            &report.archive_sha256_hex,
            req.gdrive_folder_id.as_deref(),
        )
        .await
        .map_err(ipc_err)?;
        report.gdrive_file_id = Some(fid);
    }

    Ok(report)
}

#[tauri::command]
pub async fn ipc_backup_restore_from_gdrive(
    state: State<'_, AppState>,
    session_token: String,
    req: IpcRestoreBackupRequest,
) -> Result<DisasterRecoveryResult, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_admin_role(&session).map_err(ipc_err)?;
    let (target_db_path, target_attachments_dir) = resolve_confined_restore_paths(
        &state.backup_staging_dir,
        &req.target_db_path,
        &req.target_attachments_dir,
    )
    .map_err(ipc_err)?;
    GdriveBackupWorker::download_and_restore_from_gdrive(
        &req.gdrive_access_token,
        &req.gdrive_file_id,
        req.expected_archive_sha256.as_deref(),
        &req.passphrase,
        &target_db_path,
        &target_attachments_dir,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_audit_query(
    state: State<'_, AppState>,
    session_token: String,
    mut filter: AuditQueryFilter,
) -> Result<Vec<AuditEntry>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    if !session.role_code.eq_ignore_ascii_case("SUPER_ADMIN") {
        filter.site_uid = Some(session.site_uid.clone());
    }
    AuditService::query_logs(&state.db, filter)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_audit_verify_chain(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<AuditChainReport, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    AuditService::verify_hash_chain(&state.db)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_files_store(
    state: State<'_, AppState>,
    session_token: String,
    input: IpcAttachmentInput,
) -> Result<StoredAttachment, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let bytes = BASE64_STD
        .decode(input.base64_bytes.trim())
        .map_err(|e| format!("invalid base64 attachment payload: {e}"))?;
    state
        .platform
        .files
        .store_attachment(
            &state.db,
            &input.country_code,
            &session.site_uid,
            &session.user_uid,
            &input.owner_resource_uid,
            &input.file_name,
            &input.mime_type,
            &bytes,
        )
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_files_list(
    state: State<'_, AppState>,
    session_token: String,
    owner_resource_uid: String,
) -> Result<Vec<StoredAttachment>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    FileService::list_attachments_for_resource(&state.db, &session.site_uid, &owner_resource_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_files_read(
    state: State<'_, AppState>,
    session_token: String,
    attachment_uid: String,
) -> Result<IpcAttachmentRead, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let (metadata, bytes) = state
        .platform
        .files
        .read_attachment(&state.db, &attachment_uid, &session.site_uid)
        .await
        .map_err(ipc_err)?;
    Ok(IpcAttachmentRead {
        metadata,
        base64_bytes: BASE64_STD.encode(bytes),
    })
}

// ----------------------------------------------------------------------------
// 11..21 EHR & CLINICAL (HL7 FHIR R5) IPC COMMANDS
// ----------------------------------------------------------------------------

#[tauri::command]
pub async fn ipc_ehr_patient_register(
    state: State<'_, AppState>,
    session_token: String,
    mut req: RegisterPatientRequest,
) -> Result<FhirPatient, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &req.site_uid).map_err(ipc_err)?;
    req.actor_uid = session.user_uid;
    PatientService::register(&state.db, req)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_patient_get(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<FhirPatient, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    PatientService::get_by_uid(&state.db, &session.site_uid, &session.user_uid, &patient_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_patient_search(
    state: State<'_, AppState>,
    session_token: String,
    query: String,
    limit: i64,
) -> Result<Vec<FhirPatient>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let rows = PatientService::search(&state.db, &session.site_uid, &query, limit)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_PATIENT_SEARCH",
        "Patient",
        &session.site_uid,
        serde_json::json!({ "queryLength": query.len(), "resultCount": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_visit_check_in(
    state: State<'_, AppState>,
    session_token: String,
    mut input: CheckInVisitInput,
) -> Result<VisitQueueItem, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    VisitService::check_in(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_visit_waiting_queue(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<VisitQueueItem>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    VisitService::get_waiting_queue(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_visit_advance_status(
    state: State<'_, AppState>,
    session_token: String,
    visit_uid: String,
    next_status: QueueStatus,
) -> Result<VisitQueueItem, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    VisitService::advance_status(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &visit_uid,
        next_status,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_encounter_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordEncounterInput,
) -> Result<FhirEncounter, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.practitioner_uid = session.user_uid;
    EncounterService::record_completed(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_encounter_list_by_patient(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<Vec<FhirEncounter>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    crate::db::uid::CanonicalUid::parse(&patient_uid).map_err(ipc_err)?;
    let rows = EncounterService::list_by_patient(&state.db, &session.site_uid, &patient_uid)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_ENCOUNTER_LIST",
        "Encounter",
        &patient_uid,
        serde_json::json!({ "patientUid": patient_uid, "count": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_observation_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordObservationInput,
) -> Result<RecordedObservationResult, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ObservationService::record_observation(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_observation_list_by_patient(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<Vec<FhirObservation>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    crate::db::uid::CanonicalUid::parse(&patient_uid).map_err(ipc_err)?;
    let rows = ObservationService::list_by_patient(&state.db, &session.site_uid, &patient_uid)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_OBSERVATION_LIST",
        "Observation",
        &patient_uid,
        serde_json::json!({ "patientUid": patient_uid, "count": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_condition_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordConditionInput,
) -> Result<FhirCondition, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ConditionService::record_condition(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_allergy_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordAllergyInput,
) -> Result<FhirAllergyIntolerance, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ConditionService::record_allergy(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_condition_list_problems(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<Vec<serde_json::Value>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    crate::db::uid::CanonicalUid::parse(&patient_uid).map_err(ipc_err)?;
    let rows = ConditionService::list_problem_list(&state.db, &session.site_uid, &patient_uid)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_PROBLEM_LIST",
        "Condition",
        &patient_uid,
        serde_json::json!({ "patientUid": patient_uid, "count": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_medication_prescribe(
    state: State<'_, AppState>,
    session_token: String,
    mut input: PrescribeMedicationInput,
) -> Result<FhirMedicationRequest, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.prescriber_uid = session.user_uid;
    MedicationService::prescribe(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_medication_dispense(
    state: State<'_, AppState>,
    session_token: String,
    mut cmd: DispenseMedicationCommand,
) -> Result<FhirMedicationDispense, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &cmd.site_uid).map_err(ipc_err)?;
    cmd.dispenser_uid = session.user_uid;
    MedicationService::dispense(&state.db, cmd)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_medication_list_active(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<Vec<FhirMedicationRequest>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    crate::db::uid::CanonicalUid::parse(&patient_uid).map_err(ipc_err)?;
    let rows = MedicationService::list_active_requests(&state.db, &session.site_uid, &patient_uid)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_MEDICATION_LIST",
        "MedicationRequest",
        &patient_uid,
        serde_json::json!({ "patientUid": patient_uid, "count": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_immunization_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordImmunizationInput,
) -> Result<(FhirImmunization, Option<String>), String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ImmunizationService::record_immunization(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_immunization_overdue(
    state: State<'_, AppState>,
    session_token: String,
    as_of_date: Option<String>,
) -> Result<Vec<OverdueImmunizationAlert>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let date = match as_of_date {
        Some(raw) => NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map_err(|e| format!("invalid as_of_date '{raw}': {e}"))?,
        None => chrono::Utc::now().date_naive(),
    };
    ImmunizationService::list_overdue_for_site(&state.db, &session.site_uid, date)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_lab_create_order(
    state: State<'_, AppState>,
    session_token: String,
    mut input: CreateLabOrderInput,
) -> Result<(FhirServiceRequest, String), String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.requester_uid = session.user_uid;
    LabService::create_order(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_lab_record_result(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordLabResultInput,
) -> Result<FhirDiagnosticReport, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.verified_by_uid = session.user_uid;
    LabService::record_result(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_lab_critical_results(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<CriticalLabResultAlert>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    LabService::list_critical_results(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_imaging_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordImagingStudyInput,
) -> Result<FhirImagingStudy, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ImagingService::record_study(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_imaging_list_by_patient(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
) -> Result<Vec<FhirImagingStudy>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    crate::db::uid::CanonicalUid::parse(&patient_uid).map_err(ipc_err)?;
    let rows = ImagingService::list_by_patient(&state.db, &session.site_uid, &patient_uid)
        .await
        .map_err(ipc_err)?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_IMAGING_LIST",
        "ImagingStudy",
        &patient_uid,
        serde_json::json!({ "patientUid": patient_uid, "count": rows.len() }),
    )
    .await
    .map_err(ipc_err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn ipc_ehr_program_enroll(
    state: State<'_, AppState>,
    session_token: String,
    mut input: EnrollCareProgramInput,
) -> Result<ProgramEnrollment, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ProgramService::enroll_patient(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_program_list_cohorts(
    state: State<'_, AppState>,
    session_token: String,
    program_kind: Option<CareProgramKind>,
) -> Result<Vec<ProgramEnrollment>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    ProgramService::list_active_cohorts(&state.db, &session.site_uid, program_kind)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_consent_record(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordConsentInput,
) -> Result<FhirConsent, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ConsentService::record_consent(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ehr_consent_check(
    state: State<'_, AppState>,
    session_token: String,
    patient_uid: String,
    scope: String,
) -> Result<bool, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    ConsentService::check_sharing_permitted(&state.db, &patient_uid, &scope)
        .await
        .map_err(ipc_err)
}

// ----------------------------------------------------------------------------
// 22..29 HUMANITARIAN ERP IPC COMMANDS
// ----------------------------------------------------------------------------

#[tauri::command]
pub async fn ipc_erp_inventory_receive(
    state: State<'_, AppState>,
    session_token: String,
    mut input: ReceiveBatchInput,
) -> Result<InventoryBatch, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    InventoryService::receive_batch(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_inventory_allocate_fefo(
    state: State<'_, AppState>,
    session_token: String,
    country_code: String,
    item_code: String,
    required_qty: i64,
    reference_uid: Option<String>,
) -> Result<Vec<FefoBatchDeduction>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    InventoryService::allocate_fefo(
        &state.db,
        &country_code,
        &session.site_uid,
        &session.user_uid,
        &item_code,
        required_qty,
        reference_uid.as_deref(),
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_inventory_list_stock(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<InventoryBatch>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    InventoryService::list_site_stock(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_inventory_alerts(
    state: State<'_, AppState>,
    session_token: String,
    near_expiry_days: i64,
) -> Result<Vec<StockAlert>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    InventoryService::list_alerts(&state.db, &session.site_uid, near_expiry_days)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_warehouse_initiate_transfer(
    state: State<'_, AppState>,
    session_token: String,
    mut input: InitiateTransferInput,
) -> Result<WarehouseTransfer, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.from_site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    WarehouseService::initiate_transfer(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_warehouse_confirm_grn(
    state: State<'_, AppState>,
    session_token: String,
    mut input: ConfirmGrnTransferInput,
) -> Result<WarehouseTransfer, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.to_site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    WarehouseService::confirm_grn_receipt(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_warehouse_record_cold_chain(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RecordColdChainInput,
) -> Result<ColdChainLog, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    WarehouseService::record_cold_chain_temp(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_procurement_create_pr(
    state: State<'_, AppState>,
    session_token: String,
    mut input: CreatePurchaseRequestInput,
) -> Result<ProcurementRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    ProcurementService::create_purchase_request(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_procurement_advance_rfq(
    state: State<'_, AppState>,
    session_token: String,
    procurement_uid: String,
    vendor_name: String,
) -> Result<ProcurementRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    ProcurementService::advance_to_rfq(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &procurement_uid,
        &vendor_name,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_procurement_issue_po(
    state: State<'_, AppState>,
    session_token: String,
    procurement_uid: String,
) -> Result<ProcurementRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    ProcurementService::issue_purchase_order(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &procurement_uid,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_procurement_complete_grn(
    state: State<'_, AppState>,
    session_token: String,
    country_code: String,
    procurement_uid: String,
    grn_number: String,
) -> Result<ProcurementRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    ProcurementService::complete_grn(
        &state.db,
        &country_code,
        &session.site_uid,
        &session.user_uid,
        &procurement_uid,
        &grn_number,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_finance_post_voucher(
    state: State<'_, AppState>,
    session_token: String,
    mut input: PostVoucherInput,
) -> Result<FinanceLedgerEntry, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    FinanceService::post_voucher(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_finance_burn_rate(
    state: State<'_, AppState>,
    session_token: String,
    grant_uid: String,
    as_of_date: Option<String>,
) -> Result<GrantBurnRateReport, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    let date = match as_of_date {
        Some(raw) => NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map_err(|e| format!("invalid as_of_date '{raw}': {e}"))?,
        None => chrono::Utc::now().date_naive(),
    };
    FinanceService::calculate_grant_burn_rate(&state.db, &grant_uid, date)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_finance_list_ledger(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<FinanceLedgerEntry>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    FinanceService::list_site_ledger(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_grant_create(
    state: State<'_, AppState>,
    session_token: String,
    mut input: CreateGrantInput,
) -> Result<GrantAgreement, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    GrantService::create_grant(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_grant_check_budget(
    state: State<'_, AppState>,
    session_token: String,
    grant_uid: String,
    requested_amount: f64,
    currency: String,
) -> Result<GrantBudgetCheck, String> {
    let _ = validate_ipc_session(&state, &session_token).await?;
    GrantService::check_available_budget(&state.db, &grant_uid, requested_amount, &currency)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_hr_register_staff(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RegisterStaffInput,
) -> Result<StaffMember, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    HrService::register_staff(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_hr_list_staff(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<StaffMember>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    HrService::list_site_staff(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_hr_log_attendance(
    state: State<'_, AppState>,
    session_token: String,
    mut input: LogAttendanceInput,
) -> Result<AttendanceLog, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    HrService::log_attendance(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_hr_approve_leave(
    state: State<'_, AppState>,
    session_token: String,
    staff_uid: String,
    days_requested: i64,
) -> Result<StaffMember, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    HrService::approve_leave(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &staff_uid,
        days_requested,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_fleet_dispatch(
    state: State<'_, AppState>,
    session_token: String,
    mut input: DispatchVehicleInput,
) -> Result<FleetDispatchLog, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    FleetService::dispatch_vehicle(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_fleet_complete_trip(
    state: State<'_, AppState>,
    session_token: String,
    fleet_uid: String,
    odometer_end_km: i64,
    fuel_liters: Option<f64>,
) -> Result<FleetDispatchLog, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    FleetService::complete_trip(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &fleet_uid,
        odometer_end_km,
        fuel_liters,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_asset_register(
    state: State<'_, AppState>,
    session_token: String,
    mut input: RegisterAssetInput,
) -> Result<BiomedicalAsset, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    AssetService::register_asset(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_erp_asset_list_calibration_due(
    state: State<'_, AppState>,
    session_token: String,
    as_of_date: Option<String>,
) -> Result<Vec<BiomedicalAsset>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    let date = match as_of_date {
        Some(raw) => NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map_err(|e| format!("invalid as_of_date '{raw}': {e}"))?,
        None => chrono::Utc::now().date_naive(),
    };
    AssetService::list_calibration_due(&state.db, &session.site_uid, date)
        .await
        .map_err(ipc_err)
}

// ----------------------------------------------------------------------------
// 30..34 NGO BENEFICIARY, OUTREACH & MEAL IPC COMMANDS
// ----------------------------------------------------------------------------

#[tauri::command]
pub async fn ipc_ngo_beneficiary_enroll(
    state: State<'_, AppState>,
    session_token: String,
    mut input: EnrollBeneficiaryInput,
) -> Result<BeneficiaryRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    BeneficiaryService::enroll_beneficiary(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_beneficiary_distribute_aid(
    state: State<'_, AppState>,
    session_token: String,
    mut input: DistributeAidInput,
) -> Result<BeneficiaryRecord, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    BeneficiaryService::record_aid_distribution(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_outreach_log_visit(
    state: State<'_, AppState>,
    session_token: String,
    mut input: LogOutreachVisitInput,
) -> Result<OutreachVisit, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.chw_uid = session.user_uid;
    OutreachService::log_visit_and_referral(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_outreach_list_referrals(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<OutreachVisit>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    OutreachService::list_referrals_to_clinic(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_assessment_submit(
    state: State<'_, AppState>,
    session_token: String,
    mut input: SubmitAssessmentInput,
) -> Result<RapidAssessment, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.assessor_uid = session.user_uid;
    AssessmentService::submit_assessment(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_assessment_list(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<RapidAssessment>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    AssessmentService::list_site_assessments(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_meal_aggregate(
    state: State<'_, AppState>,
    session_token: String,
    country_code: String,
    project_uid: String,
    period_label: String,
) -> Result<MealKpiSnapshot, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    MealService::aggregate_site_kpis(
        &state.db,
        &country_code,
        &project_uid,
        &session.site_uid,
        &period_label,
    )
    .await
    .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_sitrep_generate(
    state: State<'_, AppState>,
    session_token: String,
    mut input: GenerateSitrepInput,
) -> Result<SituationReport, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    enforce_site_scope(&session, &input.site_uid).map_err(ipc_err)?;
    input.actor_uid = session.user_uid;
    SitrepService::generate_sitrep(&state.db, input)
        .await
        .map_err(ipc_err)
}

#[tauri::command]
pub async fn ipc_ngo_sitrep_detect_outbreaks(
    state: State<'_, AppState>,
    session_token: String,
) -> Result<Vec<OutbreakAlert>, String> {
    let session = validate_ipc_session(&state, &session_token).await?;
    SitrepService::detect_outbreak_thresholds(&state.db, &session.site_uid)
        .await
        .map_err(ipc_err)
}

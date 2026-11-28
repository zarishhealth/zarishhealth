pub mod ipc;

use std::path::PathBuf;

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{async_trait, Json, Router};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine as _;
use chrono::NaiveDate;
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use tower_http::cors::CorsLayer;
use tracing::info;

use crate::db::Database;
use crate::domains::ehr::{
    CareProgramKind, CheckInVisitInput, ConditionService, ConsentService, CreateLabOrderInput,
    DispenseMedicationCommand, EncounterService, EnrollCareProgramInput, ImagingService,
    ImmunizationService, LabService, MedicationService, ObservationService, PatientService,
    PrescribeMedicationInput, ProgramService, QueueStatus, RecordAllergyInput,
    RecordConditionInput, RecordConsentInput, RecordEncounterInput, RecordImagingStudyInput,
    RecordImmunizationInput, RecordLabResultInput, RecordObservationInput, RegisterPatientRequest,
    VisitService,
};
use crate::domains::erp::{
    AssetService, ConfirmGrnTransferInput, CreateGrantInput, CreatePurchaseRequestInput,
    DispatchVehicleInput, FinanceService, FleetService, GrantService, HrService,
    InitiateTransferInput, InventoryService, LogAttendanceInput, PostVoucherInput,
    ProcurementService, ReceiveBatchInput, RecordColdChainInput, RegisterAssetInput,
    RegisterStaffInput,
};
use crate::domains::ngo::{
    AssessmentService, BeneficiaryService, DistributeAidInput, EnrollBeneficiaryInput,
    GenerateSitrepInput, LogOutreachVisitInput, MealService, OutreachService, SitrepService,
    SubmitAssessmentInput,
};
use crate::domains::platform::{
    AccessContext, AuditQueryFilter, AuditService, AuthService, AuthSession, ConfigService,
    ConflictResolutionStrategy, CreateUserInput, FileService, HierarchyService, IdentityService,
    ImportMapManifest, PermissionAction, PlatformServices, RbacService, ReferenceConceptInput,
    ReferenceService, ResourceScope, SyncService, UpsertPolicyInput,
};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;
use crate::workers::{FhirSyncConfig, FhirSyncWorker, GdriveBackupWorker};

#[derive(Embed)]
#[folder = "../src-ui/dist"]
#[allow_missing = true]
struct EmbeddedUiAssets;

/// Shared application state injected into both Axum loopback routes and Tauri IPC commands.
#[derive(Debug, Clone)]
pub struct AppState {
    pub db: Database,
    pub platform: PlatformServices,
    pub importmap: ImportMapManifest,
    pub attachments_dir: PathBuf,
    pub backup_staging_dir: PathBuf,
    pub default_site_uid: String,
}

/// Axum HTTP error wrapper mapping `AppError` cleanly without leaking internal traces.
pub struct ApiError(pub AppError);

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        Self(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            AppError::Validation(_) | AppError::InvalidUid(_, _) | AppError::Serialization(_) => {
                StatusCode::BAD_REQUEST
            }
            AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::Transport(_) => StatusCode::BAD_GATEWAY,
            AppError::Database(_)
            | AppError::Migration(_)
            | AppError::Crypto(_)
            | AppError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = serde_json::json!({
            "error": self.0.to_string(),
            "status": status.as_u16(),
        });
        (status, Json(body)).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

/// Axum extractor enforcing a valid `Authorization: Bearer zh_tok_...` local session token.
#[derive(Debug, Clone)]
pub struct BearerSession(pub AuthSession);

#[async_trait]
impl FromRequestParts<AppState> for BearerSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ApiError(AppError::Unauthorized(
                    "missing Authorization bearer header".to_string(),
                ))
            })?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                ApiError(AppError::Unauthorized(
                    "Authorization header must use 'Bearer <token>'".to_string(),
                ))
            })?;

        let session = state.platform.auth.validate_session(token).await?;
        Ok(Self(session))
    }
}

pub async fn enforce_rbac(
    db: &Database,
    session: &AuthSession,
    domain: DomainKind,
    resource_type: &str,
    action: PermissionAction,
    target_site_uid: &str,
    target_department_uid: Option<&str>,
) -> AppResult<()> {
    let ctx = AccessContext {
        user_uid: session.user_uid.clone(),
        role_code: session.role_code.clone(),
        site_uid: session.site_uid.clone(),
        department_uid: session.department_uid.clone(),
    };
    RbacService::authorize(
        db,
        &ctx,
        domain,
        resource_type,
        action,
        &ResourceScope {
            site_uid: target_site_uid.to_string(),
            department_uid: target_department_uid.map(ToString::to_string),
        },
    )
    .await
}

/// Prevents cross-site horizontal escalation by pinning mutations to `session.site_uid`
/// unless the authenticated principal holds the `SUPER_ADMIN` role.
pub fn enforce_site_scope(session: &AuthSession, target_site_uid: &str) -> AppResult<()> {
    if session.role_code.eq_ignore_ascii_case("SUPER_ADMIN") || target_site_uid == session.site_uid
    {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "cross-site access denied: session site '{}' cannot act on site '{}'",
            session.site_uid, target_site_uid
        )))
    }
}

/// Restricts privileged system operations (disaster-recovery backups/restores) to admin roles.
pub fn enforce_admin_role(session: &AuthSession) -> AppResult<()> {
    if session.role_code.eq_ignore_ascii_case("SUPER_ADMIN")
        || session.role_code.eq_ignore_ascii_case("SITE_ADMIN")
        || session.role_code.eq_ignore_ascii_case("ADMIN")
    {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "administrator privileges required (current role '{}')",
            session.role_code
        )))
    }
}

/// Confines backup export archive paths inside `backup_staging_dir`, blocking traversal tokens.
pub fn resolve_confined_backup_path(
    staging_dir: &std::path::Path,
    requested_name: Option<String>,
    site_uid: &str,
) -> AppResult<PathBuf> {
    let default_name = format!(
        "zarish_backup_{}_{}.zhbak",
        site_uid,
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ")
    );
    let raw_name = requested_name.unwrap_or(default_name);
    let trimmed = raw_name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::Validation(
            "archive_name must be a clean basename without path separators or traversal tokens"
                .to_string(),
        ));
    }

    std::fs::create_dir_all(staging_dir)?;
    let canon_base = std::fs::canonicalize(staging_dir)?;
    let target = canon_base.join(trimmed);
    if !target.starts_with(&canon_base) {
        return Err(AppError::Forbidden(
            "backup archive path escapes configured staging directory".to_string(),
        ));
    }
    Ok(target)
}

/// Confines disaster-recovery restore target paths strictly inside `<backup_staging_dir>/restores`.
pub fn resolve_confined_restore_paths(
    staging_dir: &std::path::Path,
    raw_db_path: &str,
    raw_attachments_dir: &str,
) -> AppResult<(PathBuf, PathBuf)> {
    let restores_root = staging_dir.join("restores");
    std::fs::create_dir_all(&restores_root)?;
    let canon_root = std::fs::canonicalize(&restores_root)?;

    let confine_rel = |raw: &str, label: &str| -> AppResult<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(AppError::Validation(format!("{label} cannot be empty")));
        }
        let candidate = std::path::Path::new(trimmed);
        let mut clean = PathBuf::new();
        for comp in candidate.components() {
            match comp {
                std::path::Component::Normal(seg) => clean.push(seg),
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_) => {
                    return Err(AppError::Validation(format!(
                        "{label} must be a relative path confined within backup restores directory"
                    )));
                }
            }
        }
        if clean.as_os_str().is_empty() {
            return Err(AppError::Validation(format!(
                "{label} must reference a concrete file or subdirectory"
            )));
        }
        let resolved = canon_root.join(clean);
        if !resolved.starts_with(&canon_root) {
            return Err(AppError::Forbidden(format!(
                "{label} escapes restore staging directory"
            )));
        }
        Ok(resolved)
    };

    Ok((
        confine_rel(raw_db_path, "target_db_path")?,
        confine_rel(raw_attachments_dir, "target_attachments_dir")?,
    ))
}

/// Builds the complete internal loopback `axum::Router` exposing all 34 domain modules.
pub fn build_router(state: AppState) -> Router {
    let allowed_origins: Vec<HeaderValue> = [
        "http://localhost:5173",
        "http://127.0.0.1:8181",
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
    ]
    .iter()
    .filter_map(|o| o.parse::<HeaderValue>().ok())
    .collect();

    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);

    Router::new()
        .route("/api/health", get(http_health))
        // 1..10 Platform & Governance
        .route("/api/v1/platform/auth/login", post(http_auth_login))
        .route("/api/v1/platform/auth/logout", post(http_auth_logout))
        .route("/api/v1/platform/auth/session", get(http_auth_session))
        .route(
            "/api/v1/platform/auth/oauth/loopback",
            post(http_auth_oauth_loopback),
        )
        .route("/api/v1/platform/identity/users", post(http_identity_create))
        .route(
            "/api/v1/platform/identity/sites/:site_uid/users",
            get(http_identity_list),
        )
        .route("/api/v1/platform/hierarchy/seed", post(http_hierarchy_seed))
        .route("/api/v1/platform/hierarchy/tree", get(http_hierarchy_tree))
        .route(
            "/api/v1/platform/hierarchy/sites/:site_uid/lineage",
            get(http_hierarchy_lineage),
        )
        .route("/api/v1/platform/rbac/policies", post(http_rbac_upsert))
        .route("/api/v1/platform/rbac/authorize", post(http_rbac_authorize))
        .route(
            "/api/v1/platform/reference/concepts",
            post(http_reference_upsert),
        )
        .route(
            "/api/v1/platform/reference/search",
            get(http_reference_search),
        )
        .route(
            "/api/v1/platform/config/importmap",
            get(http_config_importmap),
        )
        .route(
            "/api/v1/platform/config/forms",
            get(http_config_list_forms).post(http_config_upsert_form),
        )
        .route(
            "/api/v1/platform/config/forms/:form_id",
            get(http_config_get_form),
        )
        .route("/api/v1/platform/sync/summary", get(http_sync_summary))
        .route("/api/v1/platform/sync/conflicts", get(http_sync_conflicts))
        .route(
            "/api/v1/platform/sync/conflicts/:queue_id/resolve",
            post(http_sync_resolve_conflict),
        )
        .route("/api/v1/platform/sync/trigger", post(http_sync_trigger))
        .route("/api/v1/platform/backup/export", post(http_backup_export))
        .route("/api/v1/platform/backup/restore", post(http_backup_restore))
        .route("/api/v1/platform/audit/logs", get(http_audit_logs))
        .route("/api/v1/platform/audit/verify", get(http_audit_verify))
        .route(
            "/api/v1/platform/files",
            get(http_files_list).post(http_files_store),
        )
        .route("/api/v1/platform/files/:uid", get(http_files_read))
        // 11..21 EHR & Clinical (HL7 FHIR R5)
        .route(
            "/api/v1/ehr/patients",
            get(http_ehr_patient_search).post(http_ehr_patient_register),
        )
        .route("/api/v1/ehr/patients/:uid", get(http_ehr_patient_get))
        .route("/api/v1/ehr/visits/check-in", post(http_ehr_visit_check_in))
        .route("/api/v1/ehr/visits/queue", get(http_ehr_visit_queue))
        .route(
            "/api/v1/ehr/visits/:uid/status",
            post(http_ehr_visit_advance),
        )
        .route("/api/v1/ehr/encounters", post(http_ehr_encounter_record))
        .route(
            "/api/v1/ehr/patients/:uid/encounters",
            get(http_ehr_encounter_list),
        )
        .route("/api/v1/ehr/observations", post(http_ehr_observation_record))
        .route(
            "/api/v1/ehr/patients/:uid/observations",
            get(http_ehr_observation_list),
        )
        .route("/api/v1/ehr/conditions", post(http_ehr_condition_record))
        .route("/api/v1/ehr/allergies", post(http_ehr_allergy_record))
        .route(
            "/api/v1/ehr/patients/:uid/problems",
            get(http_ehr_problem_list),
        )
        .route(
            "/api/v1/ehr/medications/prescribe",
            post(http_ehr_med_prescribe),
        )
        .route(
            "/api/v1/ehr/medications/dispense",
            post(http_ehr_med_dispense),
        )
        .route(
            "/api/v1/ehr/patients/:uid/medications",
            get(http_ehr_med_list),
        )
        .route(
            "/api/v1/ehr/immunizations",
            post(http_ehr_immunization_record),
        )
        .route(
            "/api/v1/ehr/immunizations/overdue",
            get(http_ehr_immunization_overdue),
        )
        .route("/api/v1/ehr/lab/orders", post(http_ehr_lab_order))
        .route("/api/v1/ehr/lab/results", post(http_ehr_lab_result))
        .route("/api/v1/ehr/lab/critical", get(http_ehr_lab_critical))
        .route("/api/v1/ehr/imaging", post(http_ehr_imaging_record))
        .route(
            "/api/v1/ehr/patients/:uid/imaging",
            get(http_ehr_imaging_list),
        )
        .route("/api/v1/ehr/programs/enroll", post(http_ehr_program_enroll))
        .route("/api/v1/ehr/programs", get(http_ehr_program_list))
        .route("/api/v1/ehr/consents", post(http_ehr_consent_record))
        .route("/api/v1/ehr/consents/check", get(http_ehr_consent_check))
        // 22..29 Humanitarian ERP
        .route(
            "/api/v1/erp/inventory/receive",
            post(http_erp_inventory_receive),
        )
        .route(
            "/api/v1/erp/inventory/allocate",
            post(http_erp_inventory_allocate),
        )
        .route("/api/v1/erp/inventory/stock", get(http_erp_inventory_stock))
        .route(
            "/api/v1/erp/inventory/alerts",
            get(http_erp_inventory_alerts),
        )
        .route(
            "/api/v1/erp/warehouse/transfers",
            post(http_erp_warehouse_transfer),
        )
        .route(
            "/api/v1/erp/warehouse/transfers/grn",
            post(http_erp_warehouse_grn),
        )
        .route(
            "/api/v1/erp/warehouse/cold-chain",
            post(http_erp_warehouse_cold_chain),
        )
        .route("/api/v1/erp/procurement/pr", post(http_erp_procurement_pr))
        .route("/api/v1/erp/procurement/rfq", post(http_erp_procurement_rfq))
        .route("/api/v1/erp/procurement/po", post(http_erp_procurement_po))
        .route("/api/v1/erp/procurement/grn", post(http_erp_procurement_grn))
        .route(
            "/api/v1/erp/finance/vouchers",
            post(http_erp_finance_voucher),
        )
        .route(
            "/api/v1/erp/finance/grants/:uid/burn-rate",
            get(http_erp_finance_burn_rate),
        )
        .route("/api/v1/erp/finance/ledger", get(http_erp_finance_ledger))
        .route("/api/v1/erp/grants", post(http_erp_grant_create))
        .route(
            "/api/v1/erp/grants/check-budget",
            post(http_erp_grant_check_budget),
        )
        .route("/api/v1/erp/grants/:uid", get(http_erp_grant_get))
        .route(
            "/api/v1/erp/hr/staff",
            get(http_erp_hr_list).post(http_erp_hr_register),
        )
        .route("/api/v1/erp/hr/roster", post(http_erp_hr_roster))
        .route("/api/v1/erp/hr/attendance", post(http_erp_hr_attendance))
        .route("/api/v1/erp/hr/leave", post(http_erp_hr_leave))
        .route("/api/v1/erp/fleet/dispatch", post(http_erp_fleet_dispatch))
        .route("/api/v1/erp/fleet/complete", post(http_erp_fleet_complete))
        .route("/api/v1/erp/assets", post(http_erp_asset_register))
        .route(
            "/api/v1/erp/assets/calibration-due",
            get(http_erp_asset_due),
        )
        // 30..34 NGO Beneficiary, Outreach & MEAL
        .route("/api/v1/ngo/beneficiaries", post(http_ngo_ben_enroll))
        .route("/api/v1/ngo/beneficiaries/aid", post(http_ngo_ben_aid))
        .route("/api/v1/ngo/outreach/visits", post(http_ngo_outreach_visit))
        .route(
            "/api/v1/ngo/outreach/referrals",
            get(http_ngo_outreach_referrals),
        )
        .route(
            "/api/v1/ngo/assessments",
            get(http_ngo_assessment_list).post(http_ngo_assessment_submit),
        )
        .route("/api/v1/ngo/meal/aggregate", post(http_ngo_meal_aggregate))
        .route("/api/v1/ngo/sitrep/generate", post(http_ngo_sitrep_generate))
        .route(
            "/api/v1/ngo/sitrep/outbreaks",
            get(http_ngo_sitrep_outbreaks),
        )
        // Embedded Web Standards ESM UI fallback (`rust-embed`)
        .fallback(serve_embedded_ui)
        .layer(cors)
        .with_state(state)
}

/// Starts the embedded loopback HTTP server (typically `127.0.0.1:8181`).
pub async fn serve_loopback(state: AppState, bind_addr: &str) -> AppResult<()> {
    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    info!(address = %bind_addr, "Zarish Health loopback Axum API listening");
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}

async fn serve_embedded_ui(uri: Uri) -> impl IntoResponse {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some(file) = EmbeddedUiAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return (
            [(header::CONTENT_TYPE, mime.as_ref().to_string())],
            file.data.into_owned(),
        )
            .into_response();
    }

    if let Some(index) = EmbeddedUiAssets::get("index.html") {
        return (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
            index.data.into_owned(),
        )
            .into_response();
    }

    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": "route or embedded UI asset not found" })),
    )
        .into_response()
}

// ============================================================================
// HTTP DTOs & HANDLERS (ALL 34 DOMAIN MODULES)
// ============================================================================

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    secret: String,
    site_uid: String,
}

#[derive(Deserialize)]
struct OAuthReq {
    client_id: String,
    scopes: Vec<String>,
}

#[derive(Deserialize)]
struct RbacAuthorizeReq {
    domain: DomainKind,
    resource_type: String,
    action: PermissionAction,
    target_site_uid: String,
    target_department_uid: Option<String>,
}

#[derive(Deserialize)]
struct RefSearchQuery {
    system: Option<String>,
    q: String,
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct FormSchemaUpsertReq {
    country_code: String,
    schema_json: serde_json::Value,
}

#[derive(Deserialize)]
struct DomainFilterQuery {
    domain: Option<String>,
}

#[derive(Deserialize)]
struct SyncTriggerReq {
    hub_base_url: Option<String>,
}

#[derive(Deserialize)]
struct FileListQuery {
    owner_resource_uid: String,
}

#[derive(Deserialize)]
struct FileUploadReq {
    country_code: String,
    owner_resource_uid: String,
    file_name: String,
    mime_type: String,
    base64_bytes: String,
}

#[derive(Deserialize)]
struct PatientSearchQuery {
    q: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct AdvanceVisitReq {
    next_status: QueueStatus,
}

#[derive(Deserialize)]
struct AsOfDateQuery {
    as_of_date: Option<String>,
}

#[derive(Deserialize)]
struct ProgramListQuery {
    program_kind: Option<CareProgramKind>,
}

#[derive(Deserialize)]
struct ConsentCheckQuery {
    patient_uid: String,
    scope: String,
}

#[derive(Deserialize)]
struct FefoAllocateReq {
    country_code: String,
    item_code: String,
    required_qty: i64,
    reference_uid: Option<String>,
}

#[derive(Deserialize)]
struct AlertsQuery {
    near_expiry_days: Option<i64>,
}

#[derive(Deserialize)]
struct RfqAdvanceReq {
    procurement_uid: String,
    vendor_name: String,
}

#[derive(Deserialize)]
struct PoIssueReq {
    procurement_uid: String,
}

#[derive(Deserialize)]
struct GrnCompleteReq {
    country_code: String,
    procurement_uid: String,
    grn_number: String,
}

#[derive(Deserialize)]
struct GrantBudgetCheckReq {
    grant_uid: String,
    requested_amount: f64,
    currency: String,
}

#[derive(Deserialize)]
struct UpdateRosterReq {
    staff_uid: String,
    shifts: serde_json::Value,
}

#[derive(Deserialize)]
struct ApproveLeaveReq {
    staff_uid: String,
    days_requested: i64,
}

#[derive(Deserialize)]
struct FleetCompleteReq {
    fleet_uid: String,
    odometer_end_km: i64,
    fuel_liters: Option<f64>,
}

#[derive(Deserialize)]
struct MealAggregateReq {
    country_code: String,
    project_uid: String,
    period_label: String,
}

#[derive(Serialize)]
struct HealthStatus {
    status: &'static str,
    site_uid: String,
    lamport_clock: i64,
}

async fn http_health(State(state): State<AppState>) -> ApiResult<HealthStatus> {
    let clock = state.db.current_lamport_clock().await?;
    Ok(Json(HealthStatus {
        status: "OK",
        site_uid: state.default_site_uid,
        lamport_clock: clock,
    }))
}

async fn http_auth_login(
    State(state): State<AppState>,
    Json(req): Json<LoginReq>,
) -> ApiResult<AuthSession> {
    let session = state
        .platform
        .auth
        .authenticate_offline(&state.db, &req.username, &req.secret, &req.site_uid)
        .await?;
    Ok(Json(session))
}

async fn http_auth_logout(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    state.platform.auth.revoke_session(&session.token).await?;
    Ok(Json(serde_json::json!({ "revoked": true })))
}

async fn http_auth_session(BearerSession(session): BearerSession) -> ApiResult<AuthSession> {
    Ok(Json(session))
}

async fn http_auth_oauth_loopback(
    BearerSession(_session): BearerSession,
    Json(req): Json<OAuthReq>,
) -> ApiResult<serde_json::Value> {
    let refs: Vec<&str> = req.scopes.iter().map(String::as_str).collect();
    let (init, _handle) = AuthService::start_google_oauth_loopback(&req.client_id, &refs).await?;
    Ok(Json(serde_json::to_value(init).map_err(AppError::from)?))
}

async fn http_identity_create(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(input): Json<CreateUserInput>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "User",
        PermissionAction::Create,
        &input.site_uid,
        Some(&input.department_uid),
    )
    .await?;
    let user = IdentityService::create_user(&state.db, &session.user_uid, input).await?;
    Ok(Json(serde_json::to_value(user).map_err(AppError::from)?))
}

async fn http_identity_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(site_uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "User",
        PermissionAction::Read,
        &site_uid,
        None,
    )
    .await?;
    let users = IdentityService::list_users_by_site(&state.db, &site_uid).await?;
    Ok(Json(serde_json::to_value(users).map_err(AppError::from)?))
}

async fn http_hierarchy_seed(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(seed_val): Json<serde_json::Value>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "Hierarchy",
        PermissionAction::Update,
        &session.site_uid,
        None,
    )
    .await?;
    let raw = serde_json::to_string(&seed_val).map_err(AppError::from)?;
    let stats = HierarchyService::seed_from_json(&state.db, &raw).await?;
    Ok(Json(serde_json::to_value(stats).map_err(AppError::from)?))
}

async fn http_hierarchy_tree(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let tree = HierarchyService::get_full_tree(&state.db).await?;
    Ok(Json(serde_json::to_value(tree).map_err(AppError::from)?))
}

async fn http_hierarchy_lineage(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Path(site_uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    let lineage = HierarchyService::get_site_lineage(&state.db, &site_uid).await?;
    Ok(Json(
        serde_json::to_value(lineage).map_err(AppError::from)?,
    ))
}

async fn http_rbac_upsert(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(input): Json<UpsertPolicyInput>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "RbacPolicy",
        PermissionAction::Update,
        &session.site_uid,
        None,
    )
    .await?;
    let pol =
        RbacService::upsert_policy(&state.db, &session.user_uid, &session.site_uid, input).await?;
    Ok(Json(serde_json::to_value(pol).map_err(AppError::from)?))
}

async fn http_rbac_authorize(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<RbacAuthorizeReq>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        req.domain,
        &req.resource_type,
        req.action,
        &req.target_site_uid,
        req.target_department_uid.as_deref(),
    )
    .await?;
    Ok(Json(serde_json::json!({ "authorized": true })))
}

async fn http_reference_upsert(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(concepts): Json<Vec<ReferenceConceptInput>>,
) -> ApiResult<serde_json::Value> {
    enforce_rbac(
        &state.db,
        &session,
        DomainKind::Platform,
        "ReferenceConcept",
        PermissionAction::Create,
        &session.site_uid,
        None,
    )
    .await?;
    let count = ReferenceService::upsert_concepts_batch(&state.db, concepts).await?;
    Ok(Json(serde_json::json!({ "upserted": count })))
}

async fn http_reference_search(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Query(q): Query<RefSearchQuery>,
) -> ApiResult<serde_json::Value> {
    let rows = ReferenceService::search_concepts(
        &state.db,
        q.system.as_deref(),
        &q.q,
        q.limit.unwrap_or(25),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_config_importmap(State(state): State<AppState>) -> ApiResult<ImportMapManifest> {
    Ok(Json(state.importmap))
}

async fn http_config_upsert_form(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<FormSchemaUpsertReq>,
) -> ApiResult<serde_json::Value> {
    let rec = ConfigService::upsert_form_schema(
        &state.db,
        &req.country_code,
        &session.site_uid,
        &session.user_uid,
        req.schema_json,
    )
    .await?;
    Ok(Json(serde_json::to_value(rec).map_err(AppError::from)?))
}

async fn http_config_list_forms(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Query(q): Query<DomainFilterQuery>,
) -> ApiResult<serde_json::Value> {
    let rows = ConfigService::list_form_schemas(&state.db, q.domain.as_deref()).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_config_get_form(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Path(form_id): Path<String>,
) -> ApiResult<serde_json::Value> {
    let rec = ConfigService::get_form_schema(&state.db, &form_id).await?;
    Ok(Json(serde_json::to_value(rec).map_err(AppError::from)?))
}

async fn http_sync_summary(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let sum = SyncService::get_sync_summary(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(sum).map_err(AppError::from)?))
}

async fn http_sync_conflicts(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = SyncService::list_conflicts(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_sync_resolve_conflict(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(queue_id): Path<String>,
    Json(strategy): Json<ConflictResolutionStrategy>,
) -> ApiResult<serde_json::Value> {
    let entry =
        SyncService::resolve_conflict(&state.db, &session.user_uid, &queue_id, strategy).await?;
    Ok(Json(serde_json::to_value(entry).map_err(AppError::from)?))
}

async fn http_sync_trigger(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<SyncTriggerReq>,
) -> ApiResult<serde_json::Value> {
    let client = FhirSyncWorker::build_tls13_client(20)?;
    let mut cfg = FhirSyncConfig::for_site(session.site_uid);
    cfg.hub_base_url = req.hub_base_url;
    let report = FhirSyncWorker::sync_once(&state.db, &client, &cfg).await?;
    Ok(Json(serde_json::to_value(report).map_err(AppError::from)?))
}

async fn http_backup_export(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<ipc::IpcExportBackupRequest>,
) -> ApiResult<serde_json::Value> {
    enforce_admin_role(&session)?;
    let out_path =
        resolve_confined_backup_path(&state.backup_staging_dir, req.archive_name, &session.site_uid)?;
    let mut report = GdriveBackupWorker::create_encrypted_snapshot_bundle(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &state.attachments_dir,
        &req.passphrase,
        &out_path,
    )
    .await?;
    if let Some(ref token) = req.gdrive_access_token {
        let fid = GdriveBackupWorker::upload_to_gdrive(
            token,
            &out_path,
            &session.site_uid,
            &report.archive_sha256_hex,
            req.gdrive_folder_id.as_deref(),
        )
        .await?;
        report.gdrive_file_id = Some(fid);
    }
    Ok(Json(serde_json::to_value(report).map_err(AppError::from)?))
}

async fn http_backup_restore(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<ipc::IpcRestoreBackupRequest>,
) -> ApiResult<serde_json::Value> {
    enforce_admin_role(&session)?;
    let (target_db_path, target_attachments_dir) = resolve_confined_restore_paths(
        &state.backup_staging_dir,
        &req.target_db_path,
        &req.target_attachments_dir,
    )?;
    let dr = GdriveBackupWorker::download_and_restore_from_gdrive(
        &req.gdrive_access_token,
        &req.gdrive_file_id,
        req.expected_archive_sha256.as_deref(),
        &req.passphrase,
        &target_db_path,
        &target_attachments_dir,
    )
    .await?;
    Ok(Json(serde_json::to_value(dr).map_err(AppError::from)?))
}

async fn http_audit_logs(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(mut filter): Query<AuditQueryFilter>,
) -> ApiResult<serde_json::Value> {
    if !session.role_code.eq_ignore_ascii_case("SUPER_ADMIN") {
        filter.site_uid = Some(session.site_uid.clone());
    }
    let rows = AuditService::query_logs(&state.db, filter).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_audit_verify(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let report = AuditService::verify_hash_chain(&state.db).await?;
    Ok(Json(serde_json::to_value(report).map_err(AppError::from)?))
}

async fn http_files_store(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<FileUploadReq>,
) -> ApiResult<serde_json::Value> {
    let bytes = BASE64_STD
        .decode(req.base64_bytes.trim())
        .map_err(|e| AppError::Validation(format!("invalid base64 attachment: {e}")))?;
    let stored = state
        .platform
        .files
        .store_attachment(
            &state.db,
            &req.country_code,
            &session.site_uid,
            &session.user_uid,
            &req.owner_resource_uid,
            &req.file_name,
            &req.mime_type,
            &bytes,
        )
        .await?;
    Ok(Json(serde_json::to_value(stored).map_err(AppError::from)?))
}

async fn http_files_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<FileListQuery>,
) -> ApiResult<serde_json::Value> {
    let rows = FileService::list_attachments_for_resource(
        &state.db,
        &session.site_uid,
        &q.owner_resource_uid,
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_files_read(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    let (meta, bytes) = state
        .platform
        .files
        .read_attachment(&state.db, &uid, &session.site_uid)
        .await?;
    Ok(Json(serde_json::json!({
        "metadata": meta,
        "base64Bytes": BASE64_STD.encode(bytes),
    })))
}

async fn http_ehr_patient_register(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut req): Json<RegisterPatientRequest>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &req.site_uid)?;
    req.actor_uid = session.user_uid.clone();
    let pat = PatientService::register(&state.db, req).await?;
    Ok(Json(serde_json::to_value(pat).map_err(AppError::from)?))
}

async fn http_ehr_patient_get(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    let pat =
        PatientService::get_by_uid(&state.db, &session.site_uid, &session.user_uid, &uid).await?;
    Ok(Json(serde_json::to_value(pat).map_err(AppError::from)?))
}

async fn http_ehr_patient_search(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<PatientSearchQuery>,
) -> ApiResult<serde_json::Value> {
    let query_str = q.q.as_deref().unwrap_or("");
    let rows = PatientService::search(
        &state.db,
        &session.site_uid,
        query_str,
        q.limit.unwrap_or(25),
    )
    .await?;
    let _ = AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_PATIENT_SEARCH",
        "Patient",
        &session.site_uid,
        serde_json::json!({ "queryLength": query_str.len(), "resultCount": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_visit_check_in(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<CheckInVisitInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let visit = VisitService::check_in(&state.db, input).await?;
    Ok(Json(serde_json::to_value(visit).map_err(AppError::from)?))
}

async fn http_ehr_visit_queue(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let q = VisitService::get_waiting_queue(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(q).map_err(AppError::from)?))
}

async fn http_ehr_visit_advance(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
    Json(req): Json<AdvanceVisitReq>,
) -> ApiResult<serde_json::Value> {
    let v = VisitService::advance_status(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &uid,
        req.next_status,
    )
    .await?;
    Ok(Json(serde_json::to_value(v).map_err(AppError::from)?))
}

async fn http_ehr_encounter_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordEncounterInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.practitioner_uid = session.user_uid.clone();
    let enc = EncounterService::record_completed(&state.db, input).await?;
    Ok(Json(serde_json::to_value(enc).map_err(AppError::from)?))
}

async fn http_ehr_encounter_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    crate::db::uid::CanonicalUid::parse(&uid)?;
    let rows = EncounterService::list_by_patient(&state.db, &session.site_uid, &uid).await?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_ENCOUNTER_LIST",
        "Encounter",
        &uid,
        serde_json::json!({ "patientUid": uid, "count": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_observation_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordObservationInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ObservationService::record_observation(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_observation_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    crate::db::uid::CanonicalUid::parse(&uid)?;
    let rows = ObservationService::list_by_patient(&state.db, &session.site_uid, &uid).await?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_OBSERVATION_LIST",
        "Observation",
        &uid,
        serde_json::json!({ "patientUid": uid, "count": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_condition_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordConditionInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ConditionService::record_condition(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_allergy_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordAllergyInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ConditionService::record_allergy(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_problem_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    crate::db::uid::CanonicalUid::parse(&uid)?;
    let rows = ConditionService::list_problem_list(&state.db, &session.site_uid, &uid).await?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_PROBLEM_LIST",
        "Condition",
        &uid,
        serde_json::json!({ "patientUid": uid, "count": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_med_prescribe(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<PrescribeMedicationInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.prescriber_uid = session.user_uid.clone();
    let rx = MedicationService::prescribe(&state.db, input).await?;
    Ok(Json(serde_json::to_value(rx).map_err(AppError::from)?))
}

async fn http_ehr_med_dispense(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut cmd): Json<DispenseMedicationCommand>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &cmd.site_uid)?;
    cmd.dispenser_uid = session.user_uid.clone();
    let disp = MedicationService::dispense(&state.db, cmd).await?;
    Ok(Json(serde_json::to_value(disp).map_err(AppError::from)?))
}

async fn http_ehr_med_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    crate::db::uid::CanonicalUid::parse(&uid)?;
    let rows = MedicationService::list_active_requests(&state.db, &session.site_uid, &uid).await?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_MEDICATION_LIST",
        "MedicationRequest",
        &uid,
        serde_json::json!({ "patientUid": uid, "count": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_immunization_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordImmunizationInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ImmunizationService::record_immunization(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_immunization_overdue(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<AsOfDateQuery>,
) -> ApiResult<serde_json::Value> {
    let date = parse_optional_date(q.as_of_date.as_deref())?;
    let rows = ImmunizationService::list_overdue_for_site(&state.db, &session.site_uid, date).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_lab_order(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<CreateLabOrderInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.requester_uid = session.user_uid.clone();
    let res = LabService::create_order(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_lab_result(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordLabResultInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.verified_by_uid = session.user_uid.clone();
    let res = LabService::record_result(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_lab_critical(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = LabService::list_critical_results(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_imaging_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordImagingStudyInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ImagingService::record_study(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_imaging_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    crate::db::uid::CanonicalUid::parse(&uid)?;
    let rows = ImagingService::list_by_patient(&state.db, &session.site_uid, &uid).await?;
    AuditService::log_phi_access(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        "PHI_IMAGING_LIST",
        "ImagingStudy",
        &uid,
        serde_json::json!({ "patientUid": uid, "count": rows.len() }),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_program_enroll(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<EnrollCareProgramInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ProgramService::enroll_patient(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_program_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<ProgramListQuery>,
) -> ApiResult<serde_json::Value> {
    let rows =
        ProgramService::list_active_cohorts(&state.db, &session.site_uid, q.program_kind).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ehr_consent_record(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordConsentInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ConsentService::record_consent(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ehr_consent_check(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Query(q): Query<ConsentCheckQuery>,
) -> ApiResult<serde_json::Value> {
    let permitted =
        ConsentService::check_sharing_permitted(&state.db, &q.patient_uid, &q.scope).await?;
    Ok(Json(serde_json::json!({ "permitted": permitted })))
}

async fn http_erp_inventory_receive(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<ReceiveBatchInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = InventoryService::receive_batch(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_inventory_allocate(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<FefoAllocateReq>,
) -> ApiResult<serde_json::Value> {
    let res = InventoryService::allocate_fefo(
        &state.db,
        &req.country_code,
        &session.site_uid,
        &session.user_uid,
        &req.item_code,
        req.required_qty,
        req.reference_uid.as_deref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_inventory_stock(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = InventoryService::list_site_stock(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_erp_inventory_alerts(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<AlertsQuery>,
) -> ApiResult<serde_json::Value> {
    let rows = InventoryService::list_alerts(
        &state.db,
        &session.site_uid,
        q.near_expiry_days.unwrap_or(60),
    )
    .await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_erp_warehouse_transfer(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<InitiateTransferInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.from_site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = WarehouseService::initiate_transfer(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_warehouse_grn(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<ConfirmGrnTransferInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.to_site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = WarehouseService::confirm_grn_receipt(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_warehouse_cold_chain(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RecordColdChainInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = WarehouseService::record_cold_chain_temp(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_procurement_pr(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<CreatePurchaseRequestInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = ProcurementService::create_purchase_request(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_procurement_rfq(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<RfqAdvanceReq>,
) -> ApiResult<serde_json::Value> {
    let res = ProcurementService::advance_to_rfq(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &req.procurement_uid,
        &req.vendor_name,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_procurement_po(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<PoIssueReq>,
) -> ApiResult<serde_json::Value> {
    let res = ProcurementService::issue_purchase_order(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &req.procurement_uid,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_procurement_grn(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<GrnCompleteReq>,
) -> ApiResult<serde_json::Value> {
    let res = ProcurementService::complete_grn(
        &state.db,
        &req.country_code,
        &session.site_uid,
        &session.user_uid,
        &req.procurement_uid,
        &req.grn_number,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_finance_voucher(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<PostVoucherInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = FinanceService::post_voucher(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_finance_burn_rate(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Path(uid): Path<String>,
    Query(q): Query<AsOfDateQuery>,
) -> ApiResult<serde_json::Value> {
    let date = parse_optional_date(q.as_of_date.as_deref())?;
    let res = FinanceService::calculate_grant_burn_rate(&state.db, &uid, date).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_finance_ledger(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = FinanceService::list_site_ledger(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_erp_grant_create(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<CreateGrantInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = GrantService::create_grant(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_grant_check_budget(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Json(req): Json<GrantBudgetCheckReq>,
) -> ApiResult<serde_json::Value> {
    let res = GrantService::check_available_budget(
        &state.db,
        &req.grant_uid,
        req.requested_amount,
        &req.currency,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_grant_get(
    State(state): State<AppState>,
    BearerSession(_session): BearerSession,
    Path(uid): Path<String>,
) -> ApiResult<serde_json::Value> {
    let res = GrantService::get_grant(&state.db, &uid).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_hr_register(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RegisterStaffInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = HrService::register_staff(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_hr_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = HrService::list_site_staff(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_erp_hr_roster(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<UpdateRosterReq>,
) -> ApiResult<serde_json::Value> {
    let res = HrService::update_shift_roster(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &req.staff_uid,
        req.shifts,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_hr_attendance(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<LogAttendanceInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = HrService::log_attendance(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_hr_leave(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<ApproveLeaveReq>,
) -> ApiResult<serde_json::Value> {
    let res = HrService::approve_leave(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &req.staff_uid,
        req.days_requested,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_fleet_dispatch(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<DispatchVehicleInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = FleetService::dispatch_vehicle(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_fleet_complete(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<FleetCompleteReq>,
) -> ApiResult<serde_json::Value> {
    let res = FleetService::complete_trip(
        &state.db,
        &session.site_uid,
        &session.user_uid,
        &req.fleet_uid,
        req.odometer_end_km,
        req.fuel_liters,
    )
    .await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_asset_register(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<RegisterAssetInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = AssetService::register_asset(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_erp_asset_due(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Query(q): Query<AsOfDateQuery>,
) -> ApiResult<serde_json::Value> {
    let date = parse_optional_date(q.as_of_date.as_deref())?;
    let rows = AssetService::list_calibration_due(&state.db, &session.site_uid, date).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ngo_ben_enroll(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<EnrollBeneficiaryInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = BeneficiaryService::enroll_beneficiary(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ngo_ben_aid(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<DistributeAidInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let res = BeneficiaryService::record_aid_distribution(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ngo_outreach_visit(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<LogOutreachVisitInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.chw_uid = session.user_uid.clone();
    let res = OutreachService::log_visit_and_referral(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ngo_outreach_referrals(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = OutreachService::list_referrals_to_clinic(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ngo_assessment_submit(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<SubmitAssessmentInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.assessor_uid = session.user_uid.clone();
    let res = AssessmentService::submit_assessment(&state.db, input).await?;
    Ok(Json(serde_json::to_value(res).map_err(AppError::from)?))
}

async fn http_ngo_assessment_list(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let rows = AssessmentService::list_site_assessments(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(rows).map_err(AppError::from)?))
}

async fn http_ngo_meal_aggregate(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(req): Json<MealAggregateReq>,
) -> ApiResult<serde_json::Value> {
    let snap = MealService::aggregate_site_kpis(
        &state.db,
        &req.country_code,
        &req.project_uid,
        &session.site_uid,
        &req.period_label,
    )
    .await?;
    Ok(Json(serde_json::to_value(snap).map_err(AppError::from)?))
}

async fn http_ngo_sitrep_generate(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
    Json(mut input): Json<GenerateSitrepInput>,
) -> ApiResult<serde_json::Value> {
    enforce_site_scope(&session, &input.site_uid)?;
    input.actor_uid = session.user_uid.clone();
    let rep = SitrepService::generate_sitrep(&state.db, input).await?;
    Ok(Json(serde_json::to_value(rep).map_err(AppError::from)?))
}

async fn http_ngo_sitrep_outbreaks(
    State(state): State<AppState>,
    BearerSession(session): BearerSession,
) -> ApiResult<serde_json::Value> {
    let alerts = SitrepService::detect_outbreak_thresholds(&state.db, &session.site_uid).await?;
    Ok(Json(serde_json::to_value(alerts).map_err(AppError::from)?))
}

fn parse_optional_date(raw: Option<&str>) -> AppResult<NaiveDate> {
    match raw {
        Some(s) if !s.trim().is_empty() => NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
            .map_err(|e| AppError::Validation(format!("invalid YYYY-MM-DD date '{s}': {e}"))),
        _ => Ok(chrono::Utc::now().date_naive()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::platform::{CreateUserInput, IdentityService};
    use crate::event_bus::EventBus;
    use uuid::Uuid;

    #[tokio::test]
    async fn axum_loopback_enforces_bearer_session_authentication() {
        let db_path = std::env::temp_dir().join(format!("zarish_api_{}.db", Uuid::new_v4()));
        let att_dir = std::env::temp_dir().join(format!("zarish_api_att_{}", Uuid::new_v4()));
        let bak_dir = std::env::temp_dir().join(format!("zarish_api_bak_{}", Uuid::new_v4()));

        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .unwrap();
        let platform = PlatformServices::init(att_dir.clone()).await.unwrap();
        let importmap =
            ConfigService::parse_and_validate_importmap(include_str!("../../../config/importmap.json"))
                .unwrap();

        let site = "ZH-BD-SITE-000104";
        IdentityService::create_user(
            &db,
            "SYSTEM",
            CreateUserInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                department_uid: "ZH-BD-DEPT-000021".to_string(),
                username: "nurse.farhana".to_string(),
                full_name: "Farhana Islam".to_string(),
                role_code: "NURSE".to_string(),
                pin_or_password: "FieldClinic#2026".to_string(),
                practitioner_fhir: None,
            },
        )
        .await
        .unwrap();

        let state = AppState {
            db,
            platform,
            importmap,
            attachments_dir: att_dir.clone(),
            backup_staging_dir: bak_dir.clone(),
            default_site_uid: site.to_string(),
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_router(state.clone());
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let queue_url = format!("http://{addr}/api/v1/ehr/visits/queue");

        // Unauthenticated protected route -> 401
        let unauth = client.get(&queue_url).send().await.unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        // Login -> Bearer token -> Protected route -> 200
        let session = state
            .platform
            .auth
            .authenticate_offline(&state.db, "nurse.farhana", "FieldClinic#2026", site)
            .await
            .unwrap();

        let authed = client
            .get(&queue_url)
            .bearer_auth(&session.token)
            .send()
            .await
            .unwrap();
        assert_eq!(authed.status(), reqwest::StatusCode::OK);

        server_handle.abort();
        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
        let _ = std::fs::remove_dir_all(&att_dir);
        let _ = std::fs::remove_dir_all(&bak_dir);
    }
}

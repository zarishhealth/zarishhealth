-- Zarish Health Authoritative Local SQLite Schema (zarish.db)
-- Enforces WAL mode, 5-tier organizational multi-tenancy, immutable audit ledger,
-- atomic sync_event_queue, and cross-domain canonical UID string linking.

PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

-- ============================================================================
-- 1. CORE PLATFORM, 5-TIER HIERARCHY & GOVERNANCE
-- ============================================================================

CREATE TABLE IF NOT EXISTS organizations (
    uid TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    legal_type TEXT NOT NULL,
    headquarters_country TEXT NOT NULL,
    default_locale TEXT NOT NULL DEFAULT 'en',
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS country_missions (
    uid TEXT PRIMARY KEY,
    organization_uid TEXT NOT NULL REFERENCES organizations(uid) ON DELETE RESTRICT,
    iso_country_code TEXT NOT NULL,
    name TEXT NOT NULL,
    currency TEXT NOT NULL,
    timezone TEXT NOT NULL,
    supported_locales_json TEXT NOT NULL DEFAULT '["en"]',
    fhir_hub_endpoint TEXT,
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS project_offices (
    uid TEXT PRIMARY KEY,
    country_uid TEXT NOT NULL REFERENCES country_missions(uid) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    grant_code TEXT,
    start_date TEXT NOT NULL,
    end_date TEXT,
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS departments (
    uid TEXT PRIMARY KEY,
    project_uid TEXT NOT NULL REFERENCES project_offices(uid) ON DELETE RESTRICT,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS sites (
    uid TEXT PRIMARY KEY,
    department_uid TEXT NOT NULL REFERENCES departments(uid) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    site_type TEXT NOT NULL,
    offline_sync_scope INTEGER NOT NULL DEFAULT 1,
    latitude REAL,
    longitude REAL,
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS users (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    department_uid TEXT NOT NULL,
    username TEXT NOT NULL UNIQUE,
    full_name TEXT NOT NULL,
    role_code TEXT NOT NULL,
    pin_hash TEXT NOT NULL,
    practitioner_fhir_json TEXT,
    is_active INTEGER NOT NULL DEFAULT 1,
    last_login_at TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS rbac_policies (
    uid TEXT PRIMARY KEY,
    role_code TEXT NOT NULL,
    domain TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    actions_json TEXT NOT NULL,
    scope_level TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE(role_code, domain, resource_type)
);

CREATE TABLE IF NOT EXISTS reference_concepts (
    uid TEXT PRIMARY KEY,
    system TEXT NOT NULL,
    code TEXT NOT NULL,
    display_en TEXT NOT NULL,
    display_bn TEXT,
    category TEXT NOT NULL,
    metadata_json TEXT,
    UNIQUE(system, code)
);

CREATE TABLE IF NOT EXISTS form_schemas (
    uid TEXT PRIMARY KEY,
    form_id TEXT NOT NULL UNIQUE,
    version TEXT NOT NULL,
    domain TEXT NOT NULL,
    fhir_resource_type TEXT NOT NULL,
    schema_json TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS attachments (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    owner_resource_uid TEXT NOT NULL,
    file_name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    byte_size INTEGER NOT NULL,
    sha256_hex TEXT NOT NULL,
    storage_rel_path TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- Monotonic Lamport Clock & Deterministic UID Sequence Counters
CREATE TABLE IF NOT EXISTS lamport_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    current_clock INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO lamport_state (id, current_clock) VALUES (1, 0);

CREATE TABLE IF NOT EXISTS uid_sequences (
    country_code TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    last_seq INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (country_code, entity_type)
);

-- Cryptographically Chained Append-Only Audit Ledger
CREATE TABLE IF NOT EXISTS audit_ledger (
    seq_id INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    site_uid TEXT NOT NULL,
    actor_uid TEXT NOT NULL,
    domain TEXT NOT NULL,
    action TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    resource_uid TEXT NOT NULL,
    lamport_clock INTEGER NOT NULL,
    prev_hash TEXT NOT NULL,
    entry_hash TEXT NOT NULL,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TRIGGER IF NOT EXISTS trg_audit_ledger_no_update
BEFORE UPDATE ON audit_ledger
BEGIN
    SELECT RAISE(ABORT, 'audit_ledger is append-only: updates are prohibited');
END;

CREATE TRIGGER IF NOT EXISTS trg_audit_ledger_no_delete
BEFORE DELETE ON audit_ledger
BEGIN
    SELECT RAISE(ABORT, 'audit_ledger is append-only: deletions are prohibited');
END;

-- Append-Only Local Sync Transaction Queue
CREATE TABLE IF NOT EXISTS sync_event_queue (
    id TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    domain TEXT NOT NULL CHECK (domain IN ('PLATFORM', 'EHR', 'ERP', 'NGO')),
    resource_type TEXT NOT NULL,
    resource_id TEXT NOT NULL,
    operation TEXT NOT NULL CHECK (operation IN ('CREATE', 'UPDATE', 'DELETE')),
    lamport_clock INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'SYNCED', 'CONFLICT', 'FAILED')),
    conflict_server_json TEXT,
    retry_count INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    synced_at TEXT
);

CREATE TABLE IF NOT EXISTS sync_checkpoints (
    site_uid TEXT PRIMARY KEY,
    last_lamport_clock INTEGER NOT NULL DEFAULT 0,
    last_bundle_id TEXT,
    last_synced_at TEXT
);

-- ============================================================================
-- 2. EHR & CLINICAL DOMAIN TABLES (HL7 FHIR R5, NO CROSS-DOMAIN FKs)
-- ============================================================================

CREATE TABLE IF NOT EXISTS ehr_patients (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    national_or_camp_id TEXT,
    given_name TEXT NOT NULL,
    family_name TEXT NOT NULL,
    phonetic_key TEXT NOT NULL,
    gender TEXT NOT NULL,
    birth_date TEXT NOT NULL,
    phone TEXT,
    biometric_hash TEXT,
    fhir_json TEXT NOT NULL,
    lamport_clock INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS ehr_visits (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    triage_acuity TEXT NOT NULL,
    queue_status TEXT NOT NULL,
    chief_complaint TEXT NOT NULL,
    checked_in_at TEXT NOT NULL,
    completed_at TEXT,
    fhir_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_encounters (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    visit_uid TEXT,
    practitioner_uid TEXT NOT NULL,
    status TEXT NOT NULL,
    encounter_class TEXT NOT NULL,
    soap_notes_json TEXT NOT NULL,
    fhir_json TEXT NOT NULL,
    occurred_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_observations (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    encounter_uid TEXT,
    loinc_code TEXT NOT NULL,
    value_text TEXT NOT NULL,
    value_numeric REAL,
    unit TEXT,
    abnormal_flag TEXT,
    fhir_json TEXT NOT NULL,
    recorded_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_conditions (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    encounter_uid TEXT,
    record_kind TEXT NOT NULL CHECK (record_kind IN ('Condition', 'AllergyIntolerance')),
    icd10_or_snomed_code TEXT NOT NULL,
    clinical_status TEXT NOT NULL,
    severity TEXT,
    fhir_json TEXT NOT NULL,
    recorded_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_medication_requests (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    encounter_uid TEXT NOT NULL,
    prescriber_uid TEXT NOT NULL,
    medication_code TEXT NOT NULL,
    medication_name TEXT NOT NULL,
    quantity_prescribed INTEGER NOT NULL,
    status TEXT NOT NULL,
    fhir_json TEXT NOT NULL,
    authored_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_medication_dispenses (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    medication_request_uid TEXT NOT NULL,
    dispenser_uid TEXT NOT NULL,
    medication_code TEXT NOT NULL,
    batch_uid TEXT NOT NULL,
    quantity_dispensed INTEGER NOT NULL,
    fhir_json TEXT NOT NULL,
    dispensed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_immunizations (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    vaccine_code TEXT NOT NULL,
    dose_number INTEGER NOT NULL,
    lot_number TEXT NOT NULL,
    administered_at TEXT NOT NULL,
    next_due_date TEXT,
    fhir_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_lab_orders (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    encounter_uid TEXT NOT NULL,
    test_loinc_code TEXT NOT NULL,
    specimen_barcode TEXT NOT NULL,
    priority TEXT NOT NULL,
    status TEXT NOT NULL,
    fhir_json TEXT NOT NULL,
    ordered_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_lab_results (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    lab_order_uid TEXT NOT NULL,
    loinc_code TEXT NOT NULL,
    result_value TEXT NOT NULL,
    is_critical INTEGER NOT NULL DEFAULT 0,
    verified_by_uid TEXT NOT NULL,
    fhir_json TEXT NOT NULL,
    issued_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_imaging_studies (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    encounter_uid TEXT,
    modality TEXT NOT NULL,
    attachment_uid TEXT,
    findings_summary TEXT NOT NULL,
    fhir_json TEXT NOT NULL,
    performed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_care_programs (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    program_code TEXT NOT NULL,
    status TEXT NOT NULL,
    enrolled_at TEXT NOT NULL,
    fhir_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ehr_consents (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    patient_uid TEXT NOT NULL,
    scope TEXT NOT NULL,
    status TEXT NOT NULL,
    granted_at TEXT NOT NULL,
    fhir_json TEXT NOT NULL
);

-- ============================================================================
-- 3. HUMANITARIAN ERP & SUPPLY CHAIN TABLES (NO CROSS-DOMAIN FKs)
-- ============================================================================

CREATE TABLE IF NOT EXISTS erp_inventory_batches (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    item_code TEXT NOT NULL,
    item_name TEXT NOT NULL,
    batch_number TEXT NOT NULL,
    expiry_date TEXT NOT NULL,
    quantity_on_hand INTEGER NOT NULL CHECK (quantity_on_hand >= 0),
    reorder_level INTEGER NOT NULL DEFAULT 0,
    unit_cost REAL NOT NULL DEFAULT 0.0,
    currency TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE(site_uid, item_code, batch_number)
);

CREATE TABLE IF NOT EXISTS erp_stock_movements (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    batch_uid TEXT NOT NULL,
    movement_type TEXT NOT NULL,
    quantity_delta INTEGER NOT NULL,
    reference_uid TEXT,
    actor_uid TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS erp_warehouse_transfers (
    uid TEXT PRIMARY KEY,
    from_site_uid TEXT NOT NULL,
    to_site_uid TEXT NOT NULL,
    item_code TEXT NOT NULL,
    batch_uid TEXT NOT NULL,
    quantity INTEGER NOT NULL,
    grn_number TEXT,
    cold_chain_temp_c REAL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    received_at TEXT
);

CREATE TABLE IF NOT EXISTS erp_cold_chain_logs (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    unit_name TEXT NOT NULL,
    temperature_c REAL NOT NULL,
    excursion_alert INTEGER NOT NULL DEFAULT 0,
    recorded_by_uid TEXT NOT NULL,
    recorded_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS erp_grants (
    uid TEXT PRIMARY KEY,
    project_uid TEXT NOT NULL,
    donor_name TEXT NOT NULL,
    grant_code TEXT NOT NULL UNIQUE,
    currency TEXT NOT NULL,
    total_budget REAL NOT NULL,
    committed_amount REAL NOT NULL DEFAULT 0.0,
    expended_amount REAL NOT NULL DEFAULT 0.0,
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    status TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS erp_procurements (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    grant_uid TEXT NOT NULL,
    stage TEXT NOT NULL,
    vendor_name TEXT,
    line_items_json TEXT NOT NULL,
    total_amount REAL NOT NULL,
    currency TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS erp_finance_ledger (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    grant_uid TEXT,
    voucher_type TEXT NOT NULL,
    amount REAL NOT NULL,
    currency TEXT NOT NULL,
    description TEXT NOT NULL,
    actor_uid TEXT NOT NULL,
    posted_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS erp_hr_staff (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    department_uid TEXT NOT NULL,
    full_name TEXT NOT NULL,
    role_title TEXT NOT NULL,
    shift_roster_json TEXT NOT NULL,
    leave_balance_days INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS erp_fleet_logs (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    vehicle_callsign TEXT NOT NULL,
    driver_uid TEXT NOT NULL,
    purpose TEXT NOT NULL,
    odometer_start_km INTEGER NOT NULL,
    odometer_end_km INTEGER,
    fuel_liters REAL,
    status TEXT NOT NULL,
    dispatched_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS erp_assets (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    asset_tag TEXT NOT NULL UNIQUE,
    equipment_name TEXT NOT NULL,
    serial_number TEXT NOT NULL,
    calibration_due_date TEXT,
    condition_status TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- ============================================================================
-- 4. NGO BENEFICIARY, OUTREACH & MEAL TABLES (NO CROSS-DOMAIN FKs)
-- ============================================================================

CREATE TABLE IF NOT EXISTS ngo_beneficiaries (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    household_uid TEXT NOT NULL,
    full_name TEXT NOT NULL,
    gender TEXT NOT NULL,
    age_years INTEGER NOT NULL,
    vulnerability_score INTEGER NOT NULL DEFAULT 0,
    aid_history_json TEXT NOT NULL DEFAULT '[]',
    enrolled_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_outreach_visits (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    chw_uid TEXT NOT NULL,
    beneficiary_uid TEXT NOT NULL,
    visit_notes TEXT NOT NULL,
    referred_to_site_uid TEXT,
    referral_urgency TEXT,
    latitude REAL,
    longitude REAL,
    visited_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_assessments (
    uid TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    form_id TEXT NOT NULL,
    household_uid TEXT,
    assessor_uid TEXT NOT NULL,
    answers_json TEXT NOT NULL,
    vulnerability_score INTEGER NOT NULL DEFAULT 0,
    latitude REAL,
    longitude REAL,
    submitted_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_meal_indicators (
    uid TEXT PRIMARY KEY,
    project_uid TEXT NOT NULL,
    site_uid TEXT NOT NULL,
    indicator_code TEXT NOT NULL,
    indicator_name TEXT NOT NULL,
    target_value REAL NOT NULL,
    actual_value REAL NOT NULL,
    period_label TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS ngo_sitreps (
    uid TEXT PRIMARY KEY,
    project_uid TEXT NOT NULL,
    site_uid TEXT NOT NULL,
    reporting_period TEXT NOT NULL,
    outbreak_alerts_json TEXT NOT NULL,
    summary_markdown TEXT NOT NULL,
    generated_by_uid TEXT NOT NULL,
    generated_at TEXT NOT NULL
);

-- ============================================================================
-- 5. PERFORMANCE INDEXES (< 15ms OFFLINE QUERY TARGET)
-- ============================================================================

CREATE INDEX IF NOT EXISTS idx_sync_queue_status_clock ON sync_event_queue(status, lamport_clock);
CREATE INDEX IF NOT EXISTS idx_sync_queue_site ON sync_event_queue(site_uid, status);
CREATE INDEX IF NOT EXISTS idx_audit_ledger_site_clock ON audit_ledger(site_uid, lamport_clock);
CREATE INDEX IF NOT EXISTS idx_audit_ledger_resource ON audit_ledger(resource_type, resource_uid);

CREATE INDEX IF NOT EXISTS idx_ehr_patients_site_phonetic ON ehr_patients(site_uid, phonetic_key);
CREATE INDEX IF NOT EXISTS idx_ehr_patients_camp_id ON ehr_patients(national_or_camp_id);
CREATE INDEX IF NOT EXISTS idx_ehr_visits_site_status ON ehr_visits(site_uid, queue_status);
CREATE INDEX IF NOT EXISTS idx_ehr_encounters_patient ON ehr_encounters(patient_uid, occurred_at);
CREATE INDEX IF NOT EXISTS idx_ehr_observations_patient ON ehr_observations(patient_uid, loinc_code);
CREATE INDEX IF NOT EXISTS idx_ehr_med_requests_patient ON ehr_medication_requests(patient_uid, status);

CREATE INDEX IF NOT EXISTS idx_erp_inventory_fefo ON erp_inventory_batches(site_uid, item_code, expiry_date);
CREATE INDEX IF NOT EXISTS idx_erp_procurements_grant ON erp_procurements(grant_uid, status);

CREATE INDEX IF NOT EXISTS idx_ngo_beneficiaries_hh ON ngo_beneficiaries(site_uid, household_uid);
CREATE INDEX IF NOT EXISTS idx_ngo_outreach_site ON ngo_outreach_visits(site_uid, visited_at);

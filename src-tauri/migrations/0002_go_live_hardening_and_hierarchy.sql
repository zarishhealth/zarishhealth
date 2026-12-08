-- Zarish Health Migration 0002:
-- 1. Offline authentication brute-force lockout tracking
-- 2. Zero-hardcoding 10-column hierarchical location & organization tree (`hierarchy_nodes`)
-- 3. Conditional deployment profiles (`deployment_profiles`)
-- 4. Standards modernization: WHO ICD-11 MMS, SNOMED CT GPS, DICOM ImagingStudy, GS1 Logistics & Cold-Chain Quarantine

-- ============================================================================
-- 1. OFFLINE AUTHENTICATION LOCKOUT HARDENING
-- ============================================================================

ALTER TABLE users ADD COLUMN failed_login_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN locked_until TEXT;

-- ============================================================================
-- 2. GENERALIZED 10-COLUMN HIERARCHICAL TREE & DEPLOYMENT PROFILES
--    Schema matches canonical multi-tab metadata contract:
--    uuid, name, description, level_id, parent_level_id, child_level_id,
--    path, url, mapping, reference
-- ============================================================================

CREATE TABLE IF NOT EXISTS deployment_profiles (
    uid TEXT PRIMARY KEY,
    profile_code TEXT NOT NULL UNIQUE,
    organization_name TEXT NOT NULL,
    country_iso TEXT NOT NULL,
    scale_mode TEXT NOT NULL CHECK (scale_mode IN ('MINIMAL_CLINIC', 'NATIONAL_PROGRAM', 'HUMANITARIAN_MISSION')),
    site_equivalence_level TEXT NOT NULL DEFAULT 'SITE',
    enable_camp_subhierarchy INTEGER NOT NULL DEFAULT 0,
    enable_bd_core_r4_bridge INTEGER NOT NULL DEFAULT 0,
    enable_dicom_imaging INTEGER NOT NULL DEFAULT 1,
    enable_gs1_logistics INTEGER NOT NULL DEFAULT 1,
    feature_flags_json TEXT NOT NULL DEFAULT '{}',
    is_active INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS hierarchy_nodes (
    uuid TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    level_id TEXT NOT NULL,
    parent_level_id TEXT,
    child_level_id TEXT,
    path TEXT NOT NULL UNIQUE,
    url TEXT,
    mapping TEXT,
    reference TEXT,
    node_kind TEXT NOT NULL CHECK (node_kind IN ('ORGANIZATION', 'GEO_ADMIN', 'HUMANITARIAN_CAMP', 'FACILITY_SITE', 'FORM_REGISTRY', 'LOGISTICS_CATALOG')),
    country_code TEXT NOT NULL,
    p_code TEXT,
    parent_uuid TEXT,
    site_equivalence_uid TEXT,
    latitude REAL,
    longitude REAL,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS idx_hierarchy_nodes_path ON hierarchy_nodes(path);
CREATE INDEX IF NOT EXISTS idx_hierarchy_nodes_parent ON hierarchy_nodes(parent_uuid, level_id);
CREATE INDEX IF NOT EXISTS idx_hierarchy_nodes_country_level ON hierarchy_nodes(country_code, level_id, is_active);
CREATE INDEX IF NOT EXISTS idx_hierarchy_nodes_pcode ON hierarchy_nodes(p_code);
CREATE INDEX IF NOT EXISTS idx_hierarchy_nodes_site_equiv ON hierarchy_nodes(site_equivalence_uid);

-- ============================================================================
-- 3. STANDARDS MODERNIZATION (ICD-11 MMS, SNOMED CT GPS, DICOM, GS1, EWARS)
-- ============================================================================

-- Link patients & beneficiary households to materialized geographic paths (Admin 0-5 + Camp/Block/Sub-Block)
ALTER TABLE ehr_patients ADD COLUMN geo_node_uuid TEXT;
ALTER TABLE ehr_patients ADD COLUMN geo_path TEXT;
ALTER TABLE ehr_patients ADD COLUMN ccds_identifier_type TEXT;

ALTER TABLE ngo_beneficiaries ADD COLUMN geo_node_uuid TEXT;
ALTER TABLE ngo_beneficiaries ADD COLUMN geo_path TEXT;

-- ICD-11 MMS primary code + ICD-10 crosswalk support on conditions & reference concepts
ALTER TABLE ehr_conditions ADD COLUMN coding_system TEXT NOT NULL DEFAULT 'http://id.who.int/icd/release/11/mms';
ALTER TABLE ehr_conditions ADD COLUMN icd10_crosswalk TEXT;

ALTER TABLE reference_concepts ADD COLUMN icd10_crosswalk TEXT;
ALTER TABLE reference_concepts ADD COLUMN foundation_uri TEXT;

-- DICOMweb & Study/Series/SOP UIDs on ImagingStudy
ALTER TABLE ehr_imaging_studies ADD COLUMN study_instance_uid TEXT;
ALTER TABLE ehr_imaging_studies ADD COLUMN series_instance_uid TEXT;
ALTER TABLE ehr_imaging_studies ADD COLUMN sop_instance_uid TEXT;
ALTER TABLE ehr_imaging_studies ADD COLUMN body_site_snomed TEXT;
ALTER TABLE ehr_imaging_studies ADD COLUMN dicomweb_endpoint TEXT;

-- GS1 Global Standards, WHO IEHK kit BOM tracking & Cold-Chain quarantine on ERP Inventory
ALTER TABLE erp_inventory_batches ADD COLUMN gtin TEXT;
ALTER TABLE erp_inventory_batches ADD COLUMN serial_number TEXT;
ALTER TABLE erp_inventory_batches ADD COLUMN kit_bom_code TEXT;
ALTER TABLE erp_inventory_batches ADD COLUMN storage_temp_zone TEXT NOT NULL DEFAULT 'CRT';
ALTER TABLE erp_inventory_batches ADD COLUMN is_quarantined INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_ehr_patients_geo_path ON ehr_patients(geo_path);
CREATE INDEX IF NOT EXISTS idx_ngo_beneficiaries_geo_path ON ngo_beneficiaries(geo_path);
CREATE INDEX IF NOT EXISTS idx_erp_inventory_gtin ON erp_inventory_batches(site_uid, gtin);
CREATE INDEX IF NOT EXISTS idx_erp_inventory_quarantine ON erp_inventory_batches(site_uid, is_quarantined);

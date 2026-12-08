use std::path::PathBuf;
use std::time::Duration;

use uuid::Uuid;
use zarishhealth_lib::api::{build_router, AppState};
use zarishhealth_lib::db::Database;
use zarishhealth_lib::domains::ehr::{
    AbnormalFlag, CheckInVisitInput, DispenseMedicationCommand, EncounterService,
    MedicationService, ObservationService, PatientService, PrescribeMedicationInput, QueueStatus,
    RecordObservationInput, RegisterPatientRequest, SoapNotes, TriageAcuity, VisitService,
    RecordEncounterInput,
};
use zarishhealth_lib::domains::erp::{InventoryService, ReceiveBatchInput};
use zarishhealth_lib::domains::ngo::{
    BeneficiaryService, EnrollBeneficiaryInput, LogOutreachVisitInput, MealService,
    OutreachService, VulnerabilityFactors,
};
use zarishhealth_lib::domains::platform::{
    AccessContext, AuditQueryFilter, AuditService, ConfigService, CreateUserInput, FileService,
    HierarchyService, IdentityService, PermissionAction, PlatformServices, RbacService,
    ResourceScope, SyncService,
};
use zarishhealth_lib::event_bus::{DomainEvent, DomainKind, EventBus};
use zarishhealth_lib::workers::{
    restore_encrypted_bytes_to_disk, FhirSyncWorker, GdriveBackupWorker,
};

struct TempWorkspace {
    root: PathBuf,
    db_path: PathBuf,
    attachments_dir: PathBuf,
    backups_dir: PathBuf,
    restored_db_path: PathBuf,
    restored_attachments_dir: PathBuf,
}

impl TempWorkspace {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("zarish_e2e_{tag}_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("create temp e2e workspace");
        let attachments_dir = root.join("attachments");
        let backups_dir = root.join("backups");
        let restored_attachments_dir = root.join("restored_attachments");
        std::fs::create_dir_all(&attachments_dir).expect("create attachments dir");
        std::fs::create_dir_all(&backups_dir).expect("create backups dir");

        Self {
            db_path: root.join("zarish.db"),
            attachments_dir,
            backups_dir,
            restored_db_path: root.join("zarish_restored.db"),
            restored_attachments_dir,
            root,
        }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn complete_offline_clinic_day_e2e_workflow() {
    let ws = TempWorkspace::new("clinic_day");
    let bus = EventBus::new(256);
    let mut event_rx = bus.subscribe();

    let db = Database::connect_path(&ws.db_path, bus)
        .await
        .expect("connect SQLite WAL zarish.db");

    // ------------------------------------------------------------------------
    // a) Seed 5-tier organizational hierarchy (`ZH-GL-ORG-000001` -> `ZH-BD-SITE-000104`)
    // ------------------------------------------------------------------------
    let seed_json = include_str!("../../config/hierarchy.seed.json");
    let seed_stats = HierarchyService::seed_from_json(&db, seed_json)
        .await
        .expect("seed 5-tier hierarchy");
    assert_eq!(seed_stats.organizations, 1);
    assert!(seed_stats.country_missions >= 1);
    assert!(seed_stats.sites >= 5);

    let site_uid = "ZH-BD-SITE-000104";
    let project_uid = "ZH-BD-PROJ-000011";
    let dept_uid = "ZH-BD-DEPT-000021";

    let lineage = HierarchyService::get_site_lineage(&db, site_uid)
        .await
        .expect("resolve 5-tier site lineage");
    assert_eq!(lineage.organization.uid, "ZH-GL-ORG-000001");
    assert_eq!(lineage.country_mission.uid, "ZH-BD-CTRY-000001");
    assert_eq!(lineage.project_office.uid, project_uid);
    assert_eq!(lineage.department.uid, dept_uid);
    assert_eq!(lineage.site.uid, site_uid);

    // Provision clinician and pharmacist practitioners at Ukhiya Camp 4 Field Clinic
    let doctor = IdentityService::create_user(
        &db,
        "SYSTEM",
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            department_uid: dept_uid.to_string(),
            username: "dr.rahman".to_string(),
            full_name: "Dr. Mizanur Rahman".to_string(),
            role_code: "DOCTOR".to_string(),
            pin_or_password: "ClinicDoctor#2026".to_string(),
            practitioner_fhir: Some(serde_json::json!({
                "resourceType": "Practitioner",
                "active": true
            })),
        },
    )
    .await
    .expect("create doctor user");

    let pharmacist = IdentityService::create_user(
        &db,
        &doctor.uid,
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            department_uid: dept_uid.to_string(),
            username: "pharm.nadia".to_string(),
            full_name: "Nadia Sultana".to_string(),
            role_code: "PHARMACIST".to_string(),
            pin_or_password: "ClinicPharm#2026".to_string(),
            practitioner_fhir: None,
        },
    )
    .await
    .expect("create pharmacist user");

    // Seed two Amoxicillin inventory batches with distinct expiry dates for FEFO verification
    let early_batch = InventoryService::receive_batch(
        &db,
        ReceiveBatchInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: pharmacist.uid.clone(),
            item_code: "AMOX-500-CAP".to_string(),
            item_name: "Amoxicillin 500mg Capsule".to_string(),
            batch_number: "AMX-EXP-2026".to_string(),
            expiry_date: "2026-12-15".to_string(),
            quantity: 50,
            reorder_level: 15,
            unit_cost: 3.5,
            currency: "BDT".to_string(),
            reference_uid: Some("GRN-2026-104".to_string()),
        },
    )
    .await
    .expect("receive earliest expiry batch");

    let later_batch = InventoryService::receive_batch(
        &db,
        ReceiveBatchInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: pharmacist.uid.clone(),
            item_code: "AMOX-500-CAP".to_string(),
            item_name: "Amoxicillin 500mg Capsule".to_string(),
            batch_number: "AMX-EXP-2028".to_string(),
            expiry_date: "2028-09-30".to_string(),
            quantity: 200,
            reorder_level: 15,
            unit_cost: 3.5,
            currency: "BDT".to_string(),
            reference_uid: Some("GRN-2026-105".to_string()),
        },
    )
    .await
    .expect("receive later expiry batch");

    // Start the closed-loop EventBus listener bridging Pharmacy Dispense -> ERP Inventory FEFO
    let dispense_listener =
        InventoryService::spawn_medication_dispense_listener(db.clone(), "BD".to_string());

    // ------------------------------------------------------------------------
    // b) Register patient (`PatientRegistered`), check in, record vitals, encounter & Rx
    // ------------------------------------------------------------------------
    let patient = PatientService::register(
        &db,
        RegisterPatientRequest {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: doctor.uid.clone(),
            national_or_camp_id: Some("FCN-BD-40912".to_string()),
            given_name: "Ayesha".to_string(),
            family_name: "Begum".to_string(),
            gender: "female".to_string(),
            birth_date: "1994-04-12".to_string(),
            phone: Some("+8801711223344".to_string()),
            biometric_hash: Some("sha256:ayesha-thumb-001".to_string()),
            allow_possible_duplicate: false,
        },
    )
    .await
    .expect("register FHIR patient");
    assert_eq!(patient.resource_type, "Patient");

    // Assert PatientRegistered domain event emitted on Tokio EventBus
    let mut saw_patient_registered = false;
    for _ in 0..8 {
        if let Ok(evt) = tokio::time::timeout(Duration::from_millis(100), event_rx.recv()).await {
            if let Ok(DomainEvent::PatientRegistered { patient_uid, .. }) = evt {
                if patient_uid == patient.id {
                    saw_patient_registered = true;
                    break;
                }
            }
        }
    }
    assert!(
        saw_patient_registered,
        "PatientRegistered domain event must broadcast on EventBus"
    );

    // Trigger explicit PHI read to verify PHI_PATIENT_READ audit trail
    let loaded_patient = PatientService::get_by_uid(&db, site_uid, &doctor.uid, &patient.id)
        .await
        .expect("read patient record");
    assert_eq!(loaded_patient.id, patient.id);

    // Check in to triage (RED emergency priority)
    let visit = VisitService::check_in(
        &db,
        CheckInVisitInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: doctor.uid.clone(),
            patient_uid: patient.id.clone(),
            triage_acuity: TriageAcuity::Red,
            chief_complaint: "High fever and productive cough for 4 days".to_string(),
        },
    )
    .await
    .expect("check in patient to triage");
    assert_eq!(visit.triage_acuity, "RED");

    let queue = VisitService::get_waiting_queue(&db, site_uid)
        .await
        .expect("fetch active queue");
    assert!(queue.iter().any(|q| q.uid == visit.uid));

    // Record high-temperature Observation (`Observation` with abnormal range flagging)
    let vital = ObservationService::record_observation(
        &db,
        RecordObservationInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: doctor.uid.clone(),
            patient_uid: patient.id.clone(),
            encounter_uid: None,
            loinc_code: "8310-5".to_string(),
            display: "Body temperature".to_string(),
            value_numeric: Some(39.1),
            value_text: None,
            unit: Some("Cel".to_string()),
        },
    )
    .await
    .expect("record vital temperature observation");
    assert_eq!(vital.observation.resource_type, "Observation");
    assert_eq!(vital.abnormal_flag, AbnormalFlag::High);

    // Complete clinical Encounter and advance visit
    let encounter = EncounterService::record_completed(
        &db,
        RecordEncounterInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            patient_uid: patient.id.clone(),
            visit_uid: Some(visit.uid.clone()),
            practitioner_uid: doctor.uid.clone(),
            encounter_class: "EMER".to_string(),
            soap_notes: SoapNotes {
                subjective: "Productive cough, fever 39.1C".to_string(),
                objective: "Crackles right lower lobe, SpO2 95%".to_string(),
                assessment: "Community-acquired pneumonia (suspected bacterial)".to_string(),
                plan: "Amoxicillin 500mg TID x 7 days; hydration".to_string(),
                icd10_codes: vec!["J18.9".to_string()],
            },
        },
    )
    .await
    .expect("record completed FHIR encounter");
    assert_eq!(encounter.resource_type, "Encounter");

    VisitService::advance_status(&db, site_uid, &doctor.uid, &visit.uid, QueueStatus::Completed)
        .await
        .expect("complete visit");

    // Prescribe MedicationRequest
    let rx = MedicationService::prescribe(
        &db,
        PrescribeMedicationInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            patient_uid: patient.id.clone(),
            encounter_uid: encounter.id.clone(),
            prescriber_uid: doctor.uid.clone(),
            medication_code: "AMOX-500-CAP".to_string(),
            medication_name: "Amoxicillin 500mg Capsule".to_string(),
            dosage_text: "500mg PO TID x 7 days".to_string(),
            route: Some("oral".to_string()),
            quantity_prescribed: 21,
            unit: "capsule".to_string(),
            override_allergy_warning: false,
        },
    )
    .await
    .expect("prescribe Amoxicillin 500mg");
    assert_eq!(rx.resource_type, "MedicationRequest");

    // ------------------------------------------------------------------------
    // c) Dispense in pharmacy & assert automatic FEFO stock deduction via EventBus
    // ------------------------------------------------------------------------
    let dispense = MedicationService::dispense(
        &db,
        DispenseMedicationCommand {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            dispenser_uid: pharmacist.uid.clone(),
            medication_request_uid: rx.id.clone(),
            batch_uid: None, // Auto-select earliest valid FEFO batch
            quantity_dispensed: 21,
            notes: Some("Dispensed at Camp 4 pharmacy counter".to_string()),
        },
    )
    .await
    .expect("dispense prescribed medication");
    assert_eq!(dispense.resource_type, "MedicationDispense");

    // Wait for background EventBus subscriber (`InventoryService::spawn_medication_dispense_listener`)
    let mut early_remaining = 50_i64;
    for _ in 0..40 {
        early_remaining = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1",
        )
        .bind(&early_batch.uid)
        .fetch_one(db.pool())
        .await
        .expect("query early batch quantity");
        if early_remaining == 29 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let later_remaining: i64 = sqlx::query_scalar(
        "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1",
    )
    .bind(&later_batch.uid)
    .fetch_one(db.pool())
    .await
    .expect("query later batch quantity");

    assert_eq!(
        early_remaining, 29,
        "FEFO EventBus listener must automatically deduct 21 units from earliest expiring batch"
    );
    assert_eq!(later_remaining, 200, "later batch must remain untouched");

    let movement_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erp_stock_movements WHERE site_uid = ?1 AND reference_uid = ?2 AND movement_type = 'PHARMACY_DISPENSE'",
    )
    .bind(site_uid)
    .bind(&dispense.id)
    .fetch_one(db.pool())
    .await
    .expect("verify stock movement ledger row");
    assert_eq!(movement_count, 1);
    dispense_listener.abort();

    // ------------------------------------------------------------------------
    // d) Log NGO beneficiary enrollment, CHW community referral, & aggregate MEAL KPIs
    // ------------------------------------------------------------------------
    let beneficiary = BeneficiaryService::enroll_beneficiary(
        &db,
        EnrollBeneficiaryInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            actor_uid: doctor.uid.clone(),
            existing_household_uid: None,
            full_name: "Ayesha Begum Household".to_string(),
            gender: "female".to_string(),
            age_years: 32,
            vulnerability_factors: VulnerabilityFactors {
                single_female_headed: true,
                child_or_elderly_headed: false,
                displaced_or_damaged_shelter: true,
                chronic_illness_or_disability: false,
                pregnant_or_lactating: false,
                acute_malnutrition_in_household: false,
            },
        },
    )
    .await
    .expect("enroll vulnerable household beneficiary");
    assert_eq!(beneficiary.vulnerability_score, 7);

    let outreach_visit = OutreachService::log_visit_and_referral(
        &db,
        LogOutreachVisitInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            chw_uid: doctor.uid.clone(),
            beneficiary_uid: beneficiary.uid.clone(),
            visit_notes: "Persistent fever follow-up; referred to clinic OPD".to_string(),
            referred_to_site_uid: Some(site_uid.to_string()),
            referral_urgency: Some("URGENT".to_string()),
            latitude: Some(21.2014),
            longitude: Some(92.1563),
        },
    )
    .await
    .expect("log CHW home visit and clinical referral");
    assert!(outreach_visit.referred_to_site_uid.is_some());

    let meal = MealService::aggregate_site_kpis(&db, "BD", project_uid, site_uid, "2026-11")
        .await
        .expect("aggregate live MEAL KPIs");
    assert_eq!(meal.outpatient_encounters, 1);
    assert_eq!(meal.beneficiaries_enrolled, 1);
    assert_eq!(meal.chw_outreach_visits, 1);
    assert_eq!(meal.chw_clinical_referrals, 1);
    assert!(!meal.indicators.is_empty());

    // ------------------------------------------------------------------------
    // e) Generate HL7 FHIR R5 Transaction Bundle from `sync_event_queue`
    // ------------------------------------------------------------------------
    let pending_rows = SyncService::list_pending(&db, site_uid, 200)
        .await
        .expect("query pending sync_event_queue rows");
    assert!(
        pending_rows.len() >= 6,
        "expected Patient, Visit, Observation, Encounter, MedicationRequest, MedicationDispense, Beneficiary, OutreachVisit in sync_event_queue"
    );

    let (bundle, queue_ids) = FhirSyncWorker::build_transaction_bundle(site_uid, &pending_rows)
        .expect("build HL7 FHIR R5 transaction bundle");
    assert_eq!(queue_ids.len(), pending_rows.len());

    let bundle_json = serde_json::to_value(&bundle).expect("serialize FHIR R5 bundle");
    assert_eq!(bundle_json["resourceType"], "Bundle");
    assert_eq!(bundle_json["type"], "transaction");
    assert_eq!(bundle_json["meta"]["sourceSiteUid"], site_uid);
    let entries = bundle_json["entry"].as_array().expect("bundle entries array");
    assert_eq!(entries.len(), pending_rows.len());
    for entry in entries {
        assert!(
            entry["fullUrl"].as_str().unwrap_or_default().starts_with("urn:zarish:"),
            "every FHIR bundle entry requires a deterministic fullUrl"
        );
        assert!(
            entry["resource"]["resourceType"].as_str().is_some(),
            "every FHIR bundle entry resource must contain resourceType"
        );
        let method = entry["request"]["method"].as_str().unwrap_or_default();
        assert!(
            matches!(method, "POST" | "PUT" | "DELETE"),
            "FHIR transaction request.method must be valid HTTP verb"
        );
        assert!(
            !entry["request"]["url"].as_str().unwrap_or_default().is_empty(),
            "FHIR transaction request.url must be populated"
        );
    }

    // ------------------------------------------------------------------------
    // f) AES-256-GCM zero-knowledge backup & restore into clean SQLite instance
    // ------------------------------------------------------------------------
    let file_service = FileService::init(ws.attachments_dir.clone())
        .await
        .expect("init attachment sandbox");
    let attachment = file_service
        .store_attachment(
            &db,
            "BD",
            site_uid,
            &doctor.uid,
            &patient.id,
            "chest_xray_report.txt",
            "text/plain",
            b"Right lower lobe opacity noted.",
        )
        .await
        .expect("store patient clinical attachment");

    let archive_path = ws.backups_dir.join("camp4_e2e_backup.zhbak");
    let passphrase = "Camp4MasterRecoveryKey!2026";
    let backup_report = GdriveBackupWorker::create_encrypted_snapshot_bundle(
        &db,
        site_uid,
        &doctor.uid,
        &ws.attachments_dir,
        passphrase,
        &archive_path,
    )
    .await
    .expect("create AES-256-GCM encrypted SQLite + attachment bundle");
    assert!(backup_report.encrypted_bytes > 64);
    assert!(backup_report.attachment_count >= 1);

    let encrypted_bytes = tokio::fs::read(&archive_path)
        .await
        .expect("read encrypted backup bytes");

    // Wrong passphrase must fail AES-GCM authentication tag verification
    let wrong_pw = restore_encrypted_bytes_to_disk(
        &encrypted_bytes,
        Some(&backup_report.archive_sha256_hex),
        "WrongPassphrase!",
        &ws.root.join("should_not_exist.db"),
        &ws.root.join("should_not_exist_att"),
    )
    .await;
    assert!(wrong_pw.is_err(), "AES-256-GCM must reject tampered/wrong passphrase");

    // Correct passphrase + SHA-256 checksum restores cleanly to fresh SQLite database
    let recovery = restore_encrypted_bytes_to_disk(
        &encrypted_bytes,
        Some(&backup_report.archive_sha256_hex),
        passphrase,
        &ws.restored_db_path,
        &ws.restored_attachments_dir,
    )
    .await
    .expect("restore encrypted backup to clean SQLite instance");
    assert_eq!(recovery.site_uid, site_uid);
    assert!(recovery.restored_attachments >= 1);

    let restored_db = Database::connect_path(&ws.restored_db_path, EventBus::default())
        .await
        .expect("open restored clean SQLite instance");

    let restored_patient =
        PatientService::get_by_uid(&restored_db, site_uid, &doctor.uid, &patient.id)
            .await
            .expect("query restored patient");
    assert_eq!(restored_patient.id, patient.id);

    let restored_qty: i64 = sqlx::query_scalar(
        "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1",
    )
    .bind(&early_batch.uid)
    .fetch_one(restored_db.pool())
    .await
    .expect("query restored FEFO batch quantity");
    assert_eq!(restored_qty, 29);

    let restored_att_bytes =
        tokio::fs::read(ws.restored_attachments_dir.join(&attachment.storage_rel_path))
            .await
            .expect("read restored attachment payload");
    assert_eq!(restored_att_bytes, b"Right lower lobe opacity noted.");

    let audit_chain = AuditService::verify_hash_chain(&restored_db)
        .await
        .expect("verify restored cryptographic SHA-256 audit hash chain");
    assert!(audit_chain.valid);
    assert!(audit_chain.total_entries >= 8);
}

#[tokio::test]
async fn api_security_enforces_site_isolation_path_confinement_and_phi_audit() {
    let ws = TempWorkspace::new("security");
    let db = Database::connect_path(&ws.db_path, EventBus::default())
        .await
        .expect("connect security test db");
    let platform = PlatformServices::init(ws.attachments_dir.clone())
        .await
        .expect("init platform services");
    let importmap =
        ConfigService::parse_and_validate_importmap(include_str!("../../config/importmap.json"))
            .expect("parse importmap");

    let clinic_site = "ZH-BD-SITE-000104";
    let other_site = "ZH-BD-SITE-000107";
    let dept = "ZH-BD-DEPT-000021";

    let nurse = IdentityService::create_user(
        &db,
        "SYSTEM",
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: clinic_site.to_string(),
            department_uid: dept.to_string(),
            username: "nurse.camp4".to_string(),
            full_name: "Camp 4 Staff Nurse".to_string(),
            role_code: "NURSE".to_string(),
            pin_or_password: "NursePass#2026".to_string(),
            practitioner_fhir: None,
        },
    )
    .await
    .expect("create nurse");

    let state = AppState {
        db: db.clone(),
        platform,
        importmap,
        attachments_dir: ws.attachments_dir.clone(),
        backup_staging_dir: ws.backups_dir.clone(),
        default_site_uid: clinic_site.to_string(),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test loopback listener");
    let addr = listener.local_addr().unwrap();
    let app = build_router(state.clone());
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let client = reqwest::Client::new();
    let session = state
        .platform
        .auth
        .authenticate_offline(&state.db, "nurse.camp4", "NursePass#2026", clinic_site)
        .await
        .expect("login nurse");

    // 1. Cross-site patient registration attempt -> 403 Forbidden
    let cross_site_res = client
        .post(format!("http://{addr}/api/v1/ehr/patients"))
        .bearer_auth(&session.token)
        .json(&serde_json::json!({
            "country_code": "BD",
            "site_uid": other_site,
            "actor_uid": "ZH-BD-USER-999999",
            "national_or_camp_id": null,
            "given_name": "Cross",
            "family_name": "Tenant",
            "gender": "female",
            "birth_date": "1990-01-01",
            "phone": null,
            "biometric_hash": null,
            "allow_possible_duplicate": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(cross_site_res.status(), reqwest::StatusCode::FORBIDDEN);

    // 2. Same-site patient registration with spoofed actor_uid -> pinned to session.user_uid
    let valid_res = client
        .post(format!("http://{addr}/api/v1/ehr/patients"))
        .bearer_auth(&session.token)
        .json(&serde_json::json!({
            "country_code": "BD",
            "site_uid": clinic_site,
            "actor_uid": "ZH-BD-USER-999999",
            "national_or_camp_id": null,
            "given_name": "Jahanara",
            "family_name": "Akter",
            "gender": "female",
            "birth_date": "1992-05-10",
            "phone": null,
            "biometric_hash": null,
            "allow_possible_duplicate": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(valid_res.status(), reqwest::StatusCode::OK);
    let created_patient: serde_json::Value = valid_res.json().await.unwrap();
    let patient_uid = created_patient["id"].as_str().unwrap().to_string();

    // Verify audit_ledger attributed action to session nurse (`nurse.uid`), NOT spoofed actor
    let audit_rows = AuditService::query_logs(
        &db,
        AuditQueryFilter {
            resource_uid: Some(patient_uid.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(audit_rows[0].actor_uid, nurse.uid);

    // 3. Patient encounter list triggers PHI read audit event
    let enc_list_res = client
        .get(format!("http://{addr}/api/v1/ehr/patients/{patient_uid}/encounters"))
        .bearer_auth(&session.token)
        .send()
        .await
        .unwrap();
    assert_eq!(enc_list_res.status(), reqwest::StatusCode::OK);

    let phi_reads = AuditService::query_logs(
        &db,
        AuditQueryFilter {
            actor_uid: Some(nurse.uid.clone()),
            resource_uid: Some(patient_uid.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(phi_reads.iter().any(|e| e.action == "PHI_ENCOUNTER_LIST"));

    // 4. Non-admin role attempting encrypted backup export -> 403 Forbidden
    let non_admin_bak = client
        .post(format!("http://{addr}/api/v1/platform/backup/export"))
        .bearer_auth(&session.token)
        .json(&serde_json::json!({
            "passphrase": "StrongPassword#2026",
            "archive_name": "../escape.zhbak",
            "gdrive_access_token": null,
            "gdrive_folder_id": null
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(non_admin_bak.status(), reqwest::StatusCode::FORBIDDEN);

    // 5. Admin user attempting backup path traversal -> 400 Bad Request
    let admin = IdentityService::create_user(
        &db,
        "SYSTEM",
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: clinic_site.to_string(),
            department_uid: dept.to_string(),
            username: "admin.camp4".to_string(),
            full_name: "Camp 4 Admin".to_string(),
            role_code: "SITE_ADMIN".to_string(),
            pin_or_password: "AdminPass#2026".to_string(),
            practitioner_fhir: None,
        },
    )
    .await
    .unwrap();
    let admin_session = state
        .platform
        .auth
        .authenticate_offline(&state.db, &admin.username, "AdminPass#2026", clinic_site)
        .await
        .unwrap();

    let traversal_bak = client
        .post(format!("http://{addr}/api/v1/platform/backup/export"))
        .bearer_auth(&admin_session.token)
        .json(&serde_json::json!({
            "passphrase": "StrongPassword#2026",
            "archive_name": "../../escape.zhbak",
            "gdrive_access_token": null,
            "gdrive_folder_id": null
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(traversal_bak.status(), reqwest::StatusCode::BAD_REQUEST);

    server.abort();
}

#[tokio::test]
async fn security_enforces_lockout_rbac_and_sqlcipher_encryption() {
    let ws = TempWorkspace::new("security_hardening");
    let db = Database::connect_path(&ws.db_path, EventBus::default())
        .await
        .expect("connect SQLCipher-encrypted db");
    let platform = PlatformServices::init(ws.attachments_dir.clone())
        .await
        .expect("init platform services");

    // 1. Verify SQLCipher encryption at rest: raw file must NOT contain plaintext SQLite header
    assert!(
        db.is_encrypted_at_rest(),
        "disk-backed zarish.db must report encrypted_at_rest = true"
    );
    let raw_header = std::fs::read(&ws.db_path).expect("read raw encrypted db bytes");
    assert!(raw_header.len() >= 16);
    assert_ne!(
        &raw_header[..16],
        b"SQLite format 3\0",
        "SQLCipher database file must never start with plaintext SQLite header"
    );

    // 2. Seed declarative 11-role RBAC policy matrix and test positive & negative access
    let rbac_json = include_str!("../../config/rbac-policies.seed.json");
    let seeded_policies = RbacService::seed_from_json(&db, "BD", rbac_json)
        .await
        .expect("seed 11-role RBAC policies");
    assert!(seeded_policies >= 25);

    let site_uid = "ZH-BD-SITE-000104";
    let other_site = "ZH-BD-SITE-000107";
    let dept_uid = "ZH-BD-DEPT-000021";

    let logistician_ctx = AccessContext {
        user_uid: "ZH-BD-USER-000011".to_string(),
        role_code: "LOGISTICIAN".to_string(),
        site_uid: site_uid.to_string(),
        department_uid: dept_uid.to_string(),
    };
    let same_site = ResourceScope {
        site_uid: site_uid.to_string(),
        department_uid: Some(dept_uid.to_string()),
    };
    let cross_site = ResourceScope {
        site_uid: other_site.to_string(),
        department_uid: Some(dept_uid.to_string()),
    };

    // Negative: Logistician cannot read clinical EHR Patient PHI
    assert!(
        RbacService::authorize(
            &db,
            &logistician_ctx,
            DomainKind::Ehr,
            "Patient",
            PermissionAction::Read,
            &same_site,
        )
        .await
        .is_err(),
        "LOGISTICIAN must be denied EHR::Patient READ"
    );

    // Positive: Logistician can create ERP Inventory records at their own site
    assert!(
        RbacService::authorize(
            &db,
            &logistician_ctx,
            DomainKind::Erp,
            "Inventory",
            PermissionAction::Create,
            &same_site,
        )
        .await
        .is_ok(),
        "LOGISTICIAN must be allowed ERP::Inventory CREATE at assigned site"
    );

    // Negative: Site-scoped Logistician cannot mutate inventory at another camp/site
    assert!(
        RbacService::authorize(
            &db,
            &logistician_ctx,
            DomainKind::Erp,
            "Inventory",
            PermissionAction::Create,
            &cross_site,
        )
        .await
        .is_err(),
        "LOGISTICIAN must be denied cross-site ERP write"
    );

    // 3. Enforce credential minimum length (field >= 6, admin >= 10) & 5-attempt lockout
    let short_admin = IdentityService::create_user(
        &db,
        "SYSTEM",
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            department_uid: dept_uid.to_string(),
            username: "weak.admin".to_string(),
            full_name: "Weak Admin".to_string(),
            role_code: "SITE_ADMIN".to_string(),
            pin_or_password: "short89".to_string(),
            practitioner_fhir: None,
        },
    )
    .await;
    assert!(
        short_admin.is_err(),
        "SITE_ADMIN secret shorter than 10 characters must be rejected"
    );

    let field_user = IdentityService::create_user(
        &db,
        "SYSTEM",
        CreateUserInput {
            country_code: "BD".to_string(),
            site_uid: site_uid.to_string(),
            department_uid: dept_uid.to_string(),
            username: "chw.camp4".to_string(),
            full_name: "Camp 4 CHW".to_string(),
            role_code: "CHW".to_string(),
            pin_or_password: "847291".to_string(),
            practitioner_fhir: None,
        },
    )
    .await
    .expect("create field CHW with 6-char PIN");

    // 5 consecutive bad attempts lock the account
    for _ in 0..5 {
        let err = platform
            .auth
            .authenticate_offline(&db, &field_user.username, "000000", site_uid)
            .await
            .expect_err("wrong PIN must fail");
        assert!(err.to_string().contains("invalid") || err.to_string().contains("locked"));
    }

    // 6th attempt with the CORRECT PIN must still fail while locked
    let locked_err = platform
        .auth
        .authenticate_offline(&db, &field_user.username, "847291", site_uid)
        .await
        .expect_err("account must remain locked after 5 failed attempts");
    assert!(
        locked_err.to_string().to_ascii_lowercase().contains("locked"),
        "expected lockout error message, got: {locked_err}"
    );
}

#[tokio::test]
async fn dynamic_cpi_bangladesh_admin0_to_5_and_camp_site_equivalence() {
    let ws = TempWorkspace::new("cpi_bd_geo");
    let db = Database::connect_path(&ws.db_path, EventBus::default())
        .await
        .expect("connect geo hierarchy db");

    // Seed deployment profiles, CPI Bangladesh 5-tier org tree, and 10-column Admin 0-5 + Camp/Block/Sub-Block tree
    let profiles_json = include_str!("../../config/deployment-profiles.json");
    let profile_count = HierarchyService::seed_deployment_profiles_from_json(&db, profiles_json)
        .await
        .expect("seed deployment profiles");
    assert!(profile_count >= 2);

    let active_profiles = HierarchyService::list_deployment_profiles(&db)
        .await
        .expect("list deployment profiles");
    assert_eq!(active_profiles[0].profile_code, "cpi-bangladesh-coxsbazar");
    assert_eq!(active_profiles[0].site_equivalence_level, "CAMP");
    assert_eq!(active_profiles[0].enable_camp_subhierarchy, 1);

    let org_seed_json = include_str!("../../config/hierarchy.seed.json");
    HierarchyService::seed_from_json(&db, org_seed_json)
        .await
        .expect("seed CPI Bangladesh org hierarchy");

    let geo_seed_json = include_str!("../../config/geo/bd-cpi-rohingya-hierarchy.json");
    let geo_count = HierarchyService::seed_hierarchy_nodes_from_json(&db, geo_seed_json, "BD")
        .await
        .expect("seed 10-column BD Admin 0-5 + Rohingya Camp/Block/Sub-Block tree");
    assert!(geo_count >= 20);

    // Traverse Admin 0 -> Admin 1 -> Admin 2 -> Admin 3 -> Admin 4 -> Admin 5 -> Camp -> Block -> Sub-Block
    let admin0 = HierarchyService::list_geo_children(&db, None).await.unwrap();
    assert_eq!(admin0[0].uuid, "geo-bd-admin0-001");
    assert_eq!(admin0[0].level_id, "ADMIN_0");

    let admin1 = HierarchyService::list_geo_children(&db, Some("geo-bd-admin0-001"))
        .await
        .unwrap();
    assert!(admin1.iter().any(|n| n.uuid == "geo-bd-admin1-ctg" && n.level_id == "ADMIN_1"));

    let admin2 = HierarchyService::list_geo_children(&db, Some("geo-bd-admin1-ctg"))
        .await
        .unwrap();
    assert!(admin2.iter().any(|n| n.uuid == "geo-bd-admin2-cxb" && n.level_id == "ADMIN_2"));

    let admin3 = HierarchyService::list_geo_children(&db, Some("geo-bd-admin2-cxb"))
        .await
        .unwrap();
    assert!(admin3.iter().any(|n| n.uuid == "geo-bd-admin3-ukh" && n.level_id == "ADMIN_3"));

    let admin4 = HierarchyService::list_geo_children(&db, Some("geo-bd-admin3-ukh"))
        .await
        .unwrap();
    assert!(admin4.iter().any(|n| n.uuid == "geo-bd-admin4-rajapalong" && n.level_id == "ADMIN_4"));

    let admin5 = HierarchyService::list_geo_children(&db, Some("geo-bd-admin4-rajapalong"))
        .await
        .unwrap();
    assert!(admin5.iter().any(|n| n.uuid == "geo-bd-admin5-raja-w2" && n.level_id == "ADMIN_5"));

    let camps = HierarchyService::list_geo_children(&db, Some("geo-bd-admin5-raja-w2"))
        .await
        .unwrap();
    assert!(camps.iter().any(|n| n.uuid == "geo-bd-camp-04" && n.level_id == "CAMP"));

    let blocks = HierarchyService::list_geo_children(&db, Some("geo-bd-camp-04"))
        .await
        .unwrap();
    assert!(blocks.iter().any(|n| n.uuid == "geo-bd-c4-blk-a" && n.level_id == "BLOCK"));

    let sub_blocks = HierarchyService::list_geo_children(&db, Some("geo-bd-c4-blk-a"))
        .await
        .unwrap();
    assert!(!sub_blocks.is_empty());
    assert_eq!(sub_blocks[0].level_id, "SUB_BLOCK");

    // Verify 1:1 Camp == Organization Site equivalence under Community Partners International (CPI)
    let lineage = HierarchyService::get_camp_site_equivalence(&db, "geo-bd-camp-04")
        .await
        .expect("resolve camp-to-site equivalence")
        .expect("Camp 4 must map 1:1 to an Organization Site");
    assert_eq!(lineage.organization.code, "CPI");
    assert_eq!(lineage.organization.name, "Community Partners International");
    assert_eq!(lineage.country_mission.iso_country_code, "BD");
    assert_eq!(lineage.site.uid, "ZH-BD-SITE-000104");
}


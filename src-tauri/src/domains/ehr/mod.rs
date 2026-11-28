pub mod condition;
pub mod consent;
pub mod encounter;
pub mod fhir_r5;
pub mod imaging;
pub mod immunization;
pub mod lab;
pub mod medication;
pub mod observation;
pub mod patient;
pub mod program;
pub mod visit;

pub use condition::{
    AllergyConflictAlert, ConditionService, FhirAllergyIntolerance, FhirCondition,
    RecordAllergyInput, RecordConditionInput,
};
pub use consent::{ConsentService, FhirConsent, RecordConsentInput};
pub use encounter::{
    EncounterRecord, EncounterService, FhirEncounter, RecordEncounterInput, SoapNotes,
};
pub use imaging::{FhirImagingStudy, ImagingService, RecordImagingStudyInput};
pub use immunization::{
    FhirImmunization, ImmunizationService, OverdueImmunizationAlert, RecordImmunizationInput,
};
pub use lab::{
    CreateLabOrderInput, CriticalLabResultAlert, FhirDiagnosticReport, FhirServiceRequest,
    LabService, RecordLabResultInput,
};
pub use medication::{
    DispenseMedicationCommand, FhirMedicationDispense, FhirMedicationRequest, MedicationService,
    PrescribeMedicationInput,
};
pub use observation::{
    AbnormalFlag, FhirObservation, ObservationService, RecordObservationInput,
    RecordedObservationResult,
};
pub use patient::{DuplicateMatch, FhirPatient, PatientService, RegisterPatientRequest};
pub use program::{
    CareProgramKind, EnrollCareProgramInput, FhirCarePlan, FhirEpisodeOfCare, ProgramEnrollment,
    ProgramService,
};
pub use visit::{
    CheckInVisitInput, FhirVisit, QueueStatus, TriageAcuity, VisitQueueItem, VisitService,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{AdjustStockInput, Database};
    use crate::event_bus::{DomainEvent, EventBus};
    use chrono::NaiveDate;
    use std::path::PathBuf;
    use uuid::Uuid;

    async fn setup_ehr_db(tag: &str) -> (Database, PathBuf) {
        let db_path = std::env::temp_dir().join(format!("zarish_ehr_{tag}_{}.db", Uuid::new_v4()));
        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect ehr db");
        (db, db_path)
    }

    fn cleanup_ehr_db(db_path: &PathBuf) {
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    }

    #[tokio::test]
    async fn fhir_r5_resources_serialize_and_deserialize_cleanly() {
        let (db, db_path) = setup_ehr_db("fhir_serde");
        let site = "ZH-BD-SITE-000104";
        let actor = "ZH-BD-USER-000001";

        let patient = PatientService::register(
            &db,
            RegisterPatientRequest {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                national_or_camp_id: Some("FCN-998877".to_string()),
                given_name: "Salma".to_string(),
                family_name: "Khatun".to_string(),
                gender: "female".to_string(),
                birth_date: "1998-03-14".to_string(),
                phone: Some("+8801800000002".to_string()),
                biometric_hash: Some("sha256:bio9988".to_string()),
                allow_possible_duplicate: false,
            },
        )
        .await
        .expect("register fhir patient");

        let patient_json = serde_json::to_string(&patient).unwrap();
        let patient_rt: FhirPatient = serde_json::from_str(&patient_json).unwrap();
        assert_eq!(patient_rt.resource_type, "Patient");
        assert_eq!(patient_rt, patient);

        // Fuzzy duplicate detection check
        let dupes = PatientService::find_potential_duplicates(
            &db,
            site,
            None,
            "Salmaa",
            "Khatun",
            "1998-03-14",
            None,
        )
        .await
        .expect("find phonetic duplicates");
        assert_eq!(dupes.len(), 1);
        assert_eq!(dupes[0].patient_uid, patient.id);

        // Encounter
        let enc = EncounterService::record_completed(
            &db,
            RecordEncounterInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                patient_uid: patient.id.clone(),
                visit_uid: None,
                practitioner_uid: actor.to_string(),
                encounter_class: "AMB".to_string(),
                soap_notes: SoapNotes {
                    subjective: "Fever for 3 days".to_string(),
                    objective: "Temp 39.2C".to_string(),
                    assessment: "Acute febrile illness".to_string(),
                    plan: "Paracetamol + Malaria RDT".to_string(),
                    icd10_codes: vec!["R50.9".to_string()],
                },
            },
        )
        .await
        .expect("record encounter");
        let enc_rt: FhirEncounter =
            serde_json::from_str(&serde_json::to_string(&enc).unwrap()).unwrap();
        assert_eq!(enc_rt.resource_type, "Encounter");

        // Observation + Abnormal range + BMI
        let bmi = ObservationService::calculate_bmi(54.0, 160.0).unwrap();
        assert_eq!(bmi, 21.1);
        let obs_res = ObservationService::record_observation(
            &db,
            RecordObservationInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                patient_uid: patient.id.clone(),
                encounter_uid: Some(enc.id.clone()),
                loinc_code: "8310-5".to_string(),
                display: "Body temperature".to_string(),
                value_numeric: Some(39.2),
                value_text: None,
                unit: Some("Cel".to_string()),
            },
        )
        .await
        .expect("record fever obs");
        assert_eq!(obs_res.abnormal_flag, AbnormalFlag::High);
        let obs_rt: FhirObservation =
            serde_json::from_str(&serde_json::to_string(&obs_res.observation).unwrap()).unwrap();
        assert_eq!(obs_rt.resource_type, "Observation");

        // Condition & Allergy cross-check
        let allergy = ConditionService::record_allergy(
            &db,
            RecordAllergyInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                patient_uid: patient.id.clone(),
                allergen_code: "764146007".to_string(),
                allergen_name: "Penicillin".to_string(),
                category: "medication".to_string(),
                criticality: "high".to_string(),
            },
        )
        .await
        .expect("record penicillin allergy");
        assert_eq!(allergy.resource_type, "AllergyIntolerance");

        let blocked_rx = MedicationService::prescribe(
            &db,
            PrescribeMedicationInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                patient_uid: patient.id.clone(),
                encounter_uid: enc.id.clone(),
                prescriber_uid: actor.to_string(),
                medication_code: "AMOX-500".to_string(),
                medication_name: "Amoxicillin 500mg".to_string(),
                dosage_text: "500mg TDS x 7d".to_string(),
                route: Some("oral".to_string()),
                quantity_prescribed: 21,
                unit: "capsule".to_string(),
                override_allergy_warning: false,
            },
        )
        .await;
        assert!(blocked_rx.is_err(), "penicillin allergy must block amoxicillin prescription");

        // Immunization, Lab, Program & Consent FHIR R5 roundtrips
        let (imm, next_due) = ImmunizationService::record_immunization(
            &db,
            RecordImmunizationInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                patient_uid: patient.id.clone(),
                vaccine_code: "TT".to_string(),
                vaccine_display: "Tetanus Toxoid".to_string(),
                dose_number: 1,
                lot_number: "TT-2026-88".to_string(),
                administered_date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            },
        )
        .await
        .expect("record immunization");
        assert_eq!(imm.resource_type, "Immunization");
        assert_eq!(next_due.as_deref(), Some("2026-10-29"));

        let (lab_order, barcode) = LabService::create_order(
            &db,
            CreateLabOrderInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                patient_uid: patient.id.clone(),
                encounter_uid: enc.id.clone(),
                requester_uid: actor.to_string(),
                test_loinc_code: "51587-4".to_string(),
                test_display: "Plasmodium falciparum Ag [Presence]".to_string(),
                priority: "urgent".to_string(),
            },
        )
        .await
        .expect("create lab order");
        assert!(barcode.starts_with("ZH-BD-SPEC-"));
        assert_eq!(lab_order.resource_type, "ServiceRequest");

        let report = LabService::record_result(
            &db,
            RecordLabResultInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                lab_order_uid: lab_order.id.clone(),
                verified_by_uid: actor.to_string(),
                result_value: "Positive (High Parasitemia)".to_string(),
                is_critical: true,
                interpretation_note: Some("Notify clinician immediately".to_string()),
            },
        )
        .await
        .expect("record critical lab result");
        assert_eq!(report.resource_type, "DiagnosticReport");

        let prog = ProgramService::enroll_patient(
            &db,
            EnrollCareProgramInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                patient_uid: patient.id.clone(),
                program_kind: CareProgramKind::Mnch,
                care_plan_title: "Antenatal Care Cohort".to_string(),
            },
        )
        .await
        .expect("enroll MNCH");
        assert_eq!(prog.episode_of_care.resource_type, "EpisodeOfCare");
        assert_eq!(prog.care_plan.resource_type, "CarePlan");

        let consent = ConsentService::record_consent(
            &db,
            RecordConsentInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                patient_uid: patient.id.clone(),
                scope: "fhir-sync-project-hub".to_string(),
                decision: "permit".to_string(),
            },
        )
        .await
        .expect("record consent");
        assert_eq!(consent.resource_type, "Consent");
        assert!(
            ConsentService::check_sharing_permitted(&db, &patient.id, "fhir-sync-project-hub")
                .await
                .unwrap()
        );

        cleanup_ehr_db(&db_path);
    }

    #[tokio::test]
    async fn closed_loop_pharmacy_dispense_triggers_fefo_inventory_deduction_via_event_bus() {
        let (db, db_path) = setup_ehr_db("closed_loop_rx");
        let site = "ZH-BD-SITE-000104";
        let doctor = "ZH-BD-USER-000001";
        let pharmacist = "ZH-BD-USER-000002";

        // Seed two inventory batches to verify FEFO picks earliest expiry first
        sqlx::query(
            r#"
            INSERT INTO erp_inventory_batches (
                uid, site_uid, item_code, item_name, batch_number,
                expiry_date, quantity_on_hand, reorder_level, unit_cost, currency
            ) VALUES
            ('ZH-BD-INV-000001', ?1, 'PARA-500', 'Paracetamol 500mg', 'LOT-SOON', '2026-12-31', 40, 10, 1.5, 'BDT'),
            ('ZH-BD-INV-000002', ?1, 'PARA-500', 'Paracetamol 500mg', 'LOT-LATER', '2028-06-30', 200, 10, 1.5, 'BDT')
            "#,
        )
        .bind(site)
        .execute(db.pool())
        .await
        .expect("seed FEFO batches");

        let patient = PatientService::register(
            &db,
            RegisterPatientRequest {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: doctor.to_string(),
                national_or_camp_id: None,
                given_name: "Karim".to_string(),
                family_name: "Mia".to_string(),
                gender: "male".to_string(),
                birth_date: "1985-06-20".to_string(),
                phone: None,
                biometric_hash: None,
                allow_possible_duplicate: false,
            },
        )
        .await
        .unwrap();

        let enc = EncounterService::record_completed(
            &db,
            RecordEncounterInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                patient_uid: patient.id.clone(),
                visit_uid: None,
                practitioner_uid: doctor.to_string(),
                encounter_class: "AMB".to_string(),
                soap_notes: SoapNotes {
                    subjective: "Headache".to_string(),
                    objective: "Afebrile".to_string(),
                    assessment: "Tension headache".to_string(),
                    plan: "Paracetamol 500mg".to_string(),
                    icd10_codes: vec!["R51".to_string()],
                },
            },
        )
        .await
        .unwrap();

        let rx = MedicationService::prescribe(
            &db,
            PrescribeMedicationInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                patient_uid: patient.id.clone(),
                encounter_uid: enc.id.clone(),
                prescriber_uid: doctor.to_string(),
                medication_code: "PARA-500".to_string(),
                medication_name: "Paracetamol 500mg".to_string(),
                dosage_text: "500mg PRN".to_string(),
                route: Some("oral".to_string()),
                quantity_prescribed: 12,
                unit: "tablet".to_string(),
                override_allergy_warning: false,
            },
        )
        .await
        .unwrap();

        // Spawn closed-loop EventBus listener simulating zh_core::erp::inventory subscriber
        let mut bus_rx = db.event_bus().subscribe();
        let db_clone = db.clone();
        let listener = tokio::spawn(async move {
            while let Ok(evt) = bus_rx.recv().await {
                if let DomainEvent::MedicationDispensed {
                    dispense_uid,
                    site_uid,
                    medication_code,
                    batch_uid,
                    quantity,
                    ..
                } = evt
                {
                    db_clone
                        .adjust_stock_atomic(AdjustStockInput {
                            country_code: "BD".to_string(),
                            site_uid,
                            actor_uid: pharmacist.to_string(),
                            batch_uid,
                            item_code: medication_code,
                            movement_type: "PHARMACY_DISPENSE".to_string(),
                            quantity_delta: -quantity,
                            reference_uid: Some(dispense_uid),
                        })
                        .await
                        .expect("deduct inventory on MedicationDispensed");
                    break;
                }
            }
        });

        let dispense = MedicationService::dispense(
            &db,
            DispenseMedicationCommand {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                dispenser_uid: pharmacist.to_string(),
                medication_request_uid: rx.id.clone(),
                batch_uid: None, // Force automatic FEFO selection
                quantity_dispensed: 12,
                notes: Some("Dispensed with counseling".to_string()),
            },
        )
        .await
        .expect("dispense medication");

        assert_eq!(dispense.resource_type, "MedicationDispense");
        listener.await.expect("inventory listener completes");

        let soon_remaining: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = 'ZH-BD-INV-000001'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        let later_remaining: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = 'ZH-BD-INV-000002'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();

        assert_eq!(soon_remaining, 28, "FEFO must deduct earliest-expiring batch first");
        assert_eq!(later_remaining, 200);

        cleanup_ehr_db(&db_path);
    }
}

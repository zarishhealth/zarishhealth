use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::condition::ConditionService;
use crate::domains::ehr::fhir_r5::{
    FhirAnnotation, FhirCodeableConcept, FhirCodeableReference, FhirQuantity, FhirReference,
};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirDosage {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<FhirCodeableConcept>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirDispenseRequest {
    pub quantity: FhirQuantity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirMedicationRequest {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub intent: String,
    pub medication: FhirCodeableReference,
    pub subject: FhirReference,
    pub encounter: FhirReference,
    pub authored_on: String,
    pub requester: FhirReference,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dosage_instruction: Vec<FhirDosage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispense_request: Option<FhirDispenseRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirMedicationDispensePerformer {
    pub actor: FhirReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirMedicationDispense {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub medication: FhirCodeableReference,
    pub subject: FhirReference,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authorizing_prescription: Vec<FhirReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub performer: Vec<FhirMedicationDispensePerformer>,
    pub quantity: FhirQuantity,
    pub when_handed_over: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note: Vec<FhirAnnotation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrescribeMedicationInput {
    pub country_code: String,
    pub site_uid: String,
    pub patient_uid: String,
    pub encounter_uid: String,
    pub prescriber_uid: String,
    pub medication_code: String,
    pub medication_name: String,
    pub dosage_text: String,
    pub route: Option<String>,
    pub quantity_prescribed: i64,
    pub unit: String,
    pub override_allergy_warning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispenseMedicationCommand {
    pub country_code: String,
    pub site_uid: String,
    pub dispenser_uid: String,
    pub medication_request_uid: String,
    pub batch_uid: Option<String>,
    pub quantity_dispensed: i64,
    pub notes: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct MedRequestRow {
    uid: String,
    site_uid: String,
    patient_uid: String,
    medication_code: String,
    medication_name: String,
    quantity_prescribed: i64,
    status: String,
}

/// HL7 FHIR R5 `MedicationRequest` & `MedicationDispense` engine with allergy cross-checking
/// and event-driven closed-loop FEFO pharmacy-to-inventory propagation.
pub struct MedicationService;

impl MedicationService {
    pub async fn prescribe(
        db: &Database,
        input: PrescribeMedicationInput,
    ) -> AppResult<FhirMedicationRequest> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        CanonicalUid::parse(&input.encounter_uid)?;
        CanonicalUid::parse(&input.prescriber_uid)?;

        if input.quantity_prescribed <= 0 {
            return Err(AppError::Validation(
                "quantity_prescribed must be positive".to_string(),
            ));
        }

        if !input.override_allergy_warning {
            let conflicts = ConditionService::check_drug_allergy_conflicts(
                db,
                &input.patient_uid,
                &input.medication_code,
                &input.medication_name,
            )
            .await?;

            if let Some(first) = conflicts.first() {
                return Err(AppError::Conflict(format!(
                    "allergy conflict: patient has '{}' ({}) allergy matching '{}'",
                    first.allergen_display, first.criticality, input.medication_name
                )));
            }
        }

        let mut mutation = db.begin_atomic().await?;
        let req_uid = mutation.next_uid(&input.country_code, "MED").await?;
        let now = Utc::now().to_rfc3339();

        let fhir_req = FhirMedicationRequest {
            resource_type: "MedicationRequest".to_string(),
            id: req_uid.to_string(),
            status: "active".to_string(),
            intent: "order".to_string(),
            medication: FhirCodeableReference {
                concept: Some(FhirCodeableConcept::from_coding(
                    "https://zarishhealth.org/formulary",
                    &input.medication_code,
                    &input.medication_name,
                )),
                reference: None,
            },
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            encounter: FhirReference::new("Encounter", &input.encounter_uid, None),
            authored_on: now.clone(),
            requester: FhirReference::new("Practitioner", &input.prescriber_uid, None),
            dosage_instruction: vec![FhirDosage {
                text: input.dosage_text.clone(),
                route: input.route.as_deref().map(|r| {
                    FhirCodeableConcept::from_coding("http://snomed.info/sct", r, r)
                }),
            }],
            dispense_request: Some(FhirDispenseRequest {
                quantity: FhirQuantity {
                    value: input.quantity_prescribed as f64,
                    unit: input.unit.clone(),
                    system: Some("http://unitsofmeasure.org".to_string()),
                    code: Some(input.unit.clone()),
                },
            }),
        };

        let fhir_val = serde_json::to_value(&fhir_req)?;
        let fhir_str = serde_json::to_string(&fhir_req)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_medication_requests (
                uid, site_uid, patient_uid, encounter_uid, prescriber_uid,
                medication_code, medication_name, quantity_prescribed,
                status, fhir_json, authored_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', ?9, ?10)
            "#,
        )
        .bind(req_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.encounter_uid)
        .bind(&input.prescriber_uid)
        .bind(&input.medication_code)
        .bind(&input.medication_name)
        .bind(input.quantity_prescribed)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.prescriber_uid,
                    domain: DomainKind::Ehr,
                    action: "MEDICATION_PRESCRIBE",
                    resource_type: "MedicationRequest",
                    resource_id: req_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "medication_code": input.medication_code,
                        "quantity_prescribed": input.quantity_prescribed,
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_req)
    }

    /// Dispenses a prescription, automatically selecting the earliest-expiring (FEFO) batch
    /// when `batch_uid` is not specified, and emits `DomainEvent::MedicationDispensed` on the EventBus.
    pub async fn dispense(
        db: &Database,
        cmd: DispenseMedicationCommand,
    ) -> AppResult<FhirMedicationDispense> {
        CanonicalUid::parse(&cmd.site_uid)?;
        CanonicalUid::parse(&cmd.dispenser_uid)?;
        CanonicalUid::parse(&cmd.medication_request_uid)?;

        if cmd.quantity_dispensed <= 0 {
            return Err(AppError::Validation(
                "quantity_dispensed must be positive".to_string(),
            ));
        }

        let med_req: MedRequestRow = sqlx::query_as(
            r#"
            SELECT uid, site_uid, patient_uid, medication_code, medication_name, quantity_prescribed, status
            FROM ehr_medication_requests
            WHERE uid = ?1 AND site_uid = ?2
            "#,
        )
        .bind(&cmd.medication_request_uid)
        .bind(&cmd.site_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "medication request '{}' not found at site '{}'",
                cmd.medication_request_uid, cmd.site_uid
            ))
        })?;

        if med_req.status != "active" {
            return Err(AppError::Conflict(format!(
                "medication request '{}' is in status '{}', expected 'active'",
                med_req.uid, med_req.status
            )));
        }

        let selected_batch_uid = match &cmd.batch_uid {
            Some(uid) => {
                CanonicalUid::parse(uid)?;
                let available: Option<i64> = sqlx::query_scalar(
                    "SELECT quantity_on_hand FROM erp_inventory_batches WHERE uid = ?1 AND site_uid = ?2",
                )
                .bind(uid)
                .bind(&cmd.site_uid)
                .fetch_optional(db.pool())
                .await?;
                match available {
                    Some(q) if q >= cmd.quantity_dispensed => uid.clone(),
                    Some(q) => {
                        return Err(AppError::Conflict(format!(
                            "batch '{uid}' only has {q} units available; requested {}",
                            cmd.quantity_dispensed
                        )))
                    }
                    None => {
                        return Err(AppError::NotFound(format!(
                            "batch '{uid}' not found at site '{}'",
                            cmd.site_uid
                        )))
                    }
                }
            }
            None => {
                // FEFO selection: First-Expired-First-Out with sufficient quantity on hand
                let fefo: Option<String> = sqlx::query_scalar(
                    r#"
                    SELECT uid
                    FROM erp_inventory_batches
                    WHERE site_uid = ?1
                      AND item_code = ?2
                      AND quantity_on_hand >= ?3
                    ORDER BY expiry_date ASC
                    LIMIT 1
                    "#,
                )
                .bind(&cmd.site_uid)
                .bind(&med_req.medication_code)
                .bind(cmd.quantity_dispensed)
                .fetch_optional(db.pool())
                .await?;

                fefo.ok_or_else(|| {
                    AppError::Conflict(format!(
                        "insufficient FEFO stock for '{}' at site '{}'",
                        med_req.medication_code, cmd.site_uid
                    ))
                })?
            }
        };

        let mut mutation = db.begin_atomic().await?;
        let dispense_uid = mutation.next_uid(&cmd.country_code, "DISP").await?;
        let clock = mutation.lamport_clock();
        let now = Utc::now().to_rfc3339();

        let fhir_dispense = FhirMedicationDispense {
            resource_type: "MedicationDispense".to_string(),
            id: dispense_uid.to_string(),
            status: "completed".to_string(),
            medication: FhirCodeableReference {
                concept: Some(FhirCodeableConcept::from_coding(
                    "https://zarishhealth.org/formulary",
                    &med_req.medication_code,
                    &med_req.medication_name,
                )),
                reference: None,
            },
            subject: FhirReference::new("Patient", &med_req.patient_uid, None),
            authorizing_prescription: vec![FhirReference::new(
                "MedicationRequest",
                &med_req.uid,
                None,
            )],
            performer: vec![FhirMedicationDispensePerformer {
                actor: FhirReference::new("Practitioner", &cmd.dispenser_uid, None),
            }],
            quantity: FhirQuantity {
                value: cmd.quantity_dispensed as f64,
                unit: "unit".to_string(),
                system: Some("http://unitsofmeasure.org".to_string()),
                code: Some("1".to_string()),
            },
            when_handed_over: now.clone(),
            note: cmd
                .notes
                .into_iter()
                .map(|t| FhirAnnotation {
                    text: t,
                    time: Some(now.clone()),
                })
                .collect(),
        };

        let fhir_val = serde_json::to_value(&fhir_dispense)?;
        let fhir_str = serde_json::to_string(&fhir_dispense)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_medication_dispenses (
                uid, site_uid, patient_uid, medication_request_uid, dispenser_uid,
                medication_code, batch_uid, quantity_dispensed, fhir_json, dispensed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
        )
        .bind(dispense_uid.as_str())
        .bind(&med_req.site_uid)
        .bind(&med_req.patient_uid)
        .bind(&med_req.uid)
        .bind(&cmd.dispenser_uid)
        .bind(&med_req.medication_code)
        .bind(&selected_batch_uid)
        .bind(cmd.quantity_dispensed)
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        sqlx::query("UPDATE ehr_medication_requests SET status = 'completed' WHERE uid = ?1")
            .bind(&med_req.uid)
            .execute(&mut **mutation.tx())
            .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &med_req.site_uid,
                    actor_uid: &cmd.dispenser_uid,
                    domain: DomainKind::Ehr,
                    action: "MEDICATION_DISPENSE",
                    resource_type: "MedicationDispense",
                    resource_id: dispense_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "medication_code": med_req.medication_code,
                        "batch_uid": selected_batch_uid,
                        "quantity_dispensed": cmd.quantity_dispensed,
                        "quantity_prescribed": med_req.quantity_prescribed,
                    }),
                },
                Some(DomainEvent::MedicationDispensed {
                    dispense_uid: dispense_uid.to_string(),
                    medication_request_uid: med_req.uid,
                    patient_uid: med_req.patient_uid,
                    site_uid: med_req.site_uid,
                    medication_code: med_req.medication_code,
                    batch_uid: selected_batch_uid,
                    quantity: cmd.quantity_dispensed,
                    lamport_clock: clock,
                }),
            )
            .await?;

        mutation.commit().await?;
        Ok(fhir_dispense)
    }

    pub async fn list_active_requests(
        db: &Database,
        site_uid: &str,
        patient_uid: &str,
    ) -> AppResult<Vec<FhirMedicationRequest>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let rows: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT fhir_json
            FROM ehr_medication_requests
            WHERE site_uid = ?1 AND patient_uid = ?2 AND status = 'active'
            ORDER BY authored_at DESC
            "#,
        )
        .bind(site_uid)
        .bind(patient_uid)
        .fetch_all(db.pool())
        .await?;

        rows.into_iter()
            .map(|s| serde_json::from_str(&s).map_err(AppError::from))
            .collect()
    }
}

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::domains::ehr::fhir_r5::{FhirCodeableConcept, FhirQuantity, FhirReference};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AbnormalFlag {
    Normal,
    Low,
    High,
    CriticalLow,
    CriticalHigh,
    ModerateAcuteMalnutrition,
    SevereAcuteMalnutrition,
}

impl AbnormalFlag {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "N",
            Self::Low => "L",
            Self::High => "H",
            Self::CriticalLow => "LL",
            Self::CriticalHigh => "HH",
            Self::ModerateAcuteMalnutrition => "MAM",
            Self::SevereAcuteMalnutrition => "SAM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirObservation {
    pub resource_type: String,
    pub id: String,
    pub status: String,
    pub category: Vec<FhirCodeableConcept>,
    pub code: FhirCodeableConcept,
    pub subject: FhirReference,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<FhirReference>,
    pub effective_date_time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_quantity: Option<FhirQuantity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_string: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interpretation: Vec<FhirCodeableConcept>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordObservationInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub patient_uid: String,
    pub encounter_uid: Option<String>,
    pub loinc_code: String,
    pub display: String,
    pub value_numeric: Option<f64>,
    pub value_text: Option<String>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedObservationResult {
    pub observation: FhirObservation,
    pub abnormal_flag: AbnormalFlag,
}

/// HL7 FHIR R5 `Observation` engine with vital signs, BMI/MUAC calculations, and abnormal range flagging.
pub struct ObservationService;

impl ObservationService {
    /// Calculates Body Mass Index (`kg/m^2`) rounded to 1 decimal place.
    pub fn calculate_bmi(weight_kg: f64, height_cm: f64) -> AppResult<f64> {
        if weight_kg <= 0.0 || height_cm <= 0.0 {
            return Err(AppError::Validation(
                "weight_kg and height_cm must be positive numbers".to_string(),
            ));
        }
        let height_m = height_cm / 100.0;
        let bmi = weight_kg / (height_m * height_m);
        Ok((bmi * 10.0).round() / 10.0)
    }

    /// Evaluates Mid-Upper Arm Circumference (MUAC in mm) for pediatric CMAM triage (6–59 months).
    pub fn classify_muac_mm(muac_mm: f64) -> AbnormalFlag {
        if muac_mm < 115.0 {
            AbnormalFlag::SevereAcuteMalnutrition
        } else if muac_mm < 125.0 {
            AbnormalFlag::ModerateAcuteMalnutrition
        } else {
            AbnormalFlag::Normal
        }
    }

    /// Evaluates LOINC-coded vital signs against point-of-care clinical safety thresholds.
    pub fn evaluate_vital_range(loinc_code: &str, value: f64) -> AbnormalFlag {
        match loinc_code {
            // Body temperature (°C)
            "8310-5" => {
                if value < 35.0 {
                    AbnormalFlag::CriticalLow
                } else if value < 35.5 {
                    AbnormalFlag::Low
                } else if value >= 40.0 {
                    AbnormalFlag::CriticalHigh
                } else if value > 38.0 {
                    AbnormalFlag::High
                } else {
                    AbnormalFlag::Normal
                }
            }
            // Heart rate (bpm)
            "8867-4" => {
                if value < 40.0 {
                    AbnormalFlag::CriticalLow
                } else if value < 50.0 {
                    AbnormalFlag::Low
                } else if value > 140.0 {
                    AbnormalFlag::CriticalHigh
                } else if value > 110.0 {
                    AbnormalFlag::High
                } else {
                    AbnormalFlag::Normal
                }
            }
            // Oxygen saturation SpO2 (%)
            "2708-6" => {
                if value < 90.0 {
                    AbnormalFlag::CriticalLow
                } else if value < 94.0 {
                    AbnormalFlag::Low
                } else {
                    AbnormalFlag::Normal
                }
            }
            // Systolic blood pressure (mmHg)
            "8480-6" => {
                if value < 85.0 {
                    AbnormalFlag::CriticalLow
                } else if value < 90.0 {
                    AbnormalFlag::Low
                } else if value >= 180.0 {
                    AbnormalFlag::CriticalHigh
                } else if value >= 140.0 {
                    AbnormalFlag::High
                } else {
                    AbnormalFlag::Normal
                }
            }
            // MUAC (mm)
            "56072-2" => Self::classify_muac_mm(value),
            _ => AbnormalFlag::Normal,
        }
    }

    pub async fn record_observation(
        db: &Database,
        input: RecordObservationInput,
    ) -> AppResult<RecordedObservationResult> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.patient_uid)?;
        if let Some(ref enc_uid) = input.encounter_uid {
            CanonicalUid::parse(enc_uid)?;
        }

        let flag = input
            .value_numeric
            .map(|v| Self::evaluate_vital_range(&input.loinc_code, v))
            .unwrap_or(AbnormalFlag::Normal);

        let mut mutation = db.begin_atomic().await?;
        let obs_uid = mutation.next_uid(&input.country_code, "OBS").await?;
        let now = Utc::now().to_rfc3339();

        let value_text = match (&input.value_text, input.value_numeric, &input.unit) {
            (Some(t), _, _) => t.clone(),
            (None, Some(v), Some(u)) => format!("{v} {u}"),
            (None, Some(v), None) => v.to_string(),
            (None, None, _) => {
                return Err(AppError::Validation(
                    "either value_numeric or value_text must be provided".to_string(),
                ))
            }
        };

        let value_quantity = input.value_numeric.map(|v| FhirQuantity {
            value: v,
            unit: input.unit.clone().unwrap_or_default(),
            system: Some("http://unitsofmeasure.org".to_string()),
            code: input.unit.clone(),
        });

        let interpretation = if flag != AbnormalFlag::Normal {
            vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/v3-ObservationInterpretation",
                flag.as_str(),
                flag.as_str(),
            )]
        } else {
            vec![]
        };

        let fhir_obs = FhirObservation {
            resource_type: "Observation".to_string(),
            id: obs_uid.to_string(),
            status: "final".to_string(),
            category: vec![FhirCodeableConcept::from_coding(
                "http://terminology.hl7.org/CodeSystem/observation-category",
                "vital-signs",
                "Vital Signs",
            )],
            code: FhirCodeableConcept::from_coding(
                "http://loinc.org",
                &input.loinc_code,
                &input.display,
            ),
            subject: FhirReference::new("Patient", &input.patient_uid, None),
            encounter: input
                .encounter_uid
                .as_deref()
                .map(|e| FhirReference::new("Encounter", e, None)),
            effective_date_time: now.clone(),
            value_quantity,
            value_string: if input.value_numeric.is_none() {
                Some(value_text.clone())
            } else {
                None
            },
            interpretation,
        };

        let fhir_val = serde_json::to_value(&fhir_obs)?;
        let fhir_str = serde_json::to_string(&fhir_obs)?;

        sqlx::query(
            r#"
            INSERT INTO ehr_observations (
                uid, site_uid, patient_uid, encounter_uid, loinc_code,
                value_text, value_numeric, unit, abnormal_flag, fhir_json, recorded_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            "#,
        )
        .bind(obs_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.patient_uid)
        .bind(&input.encounter_uid)
        .bind(&input.loinc_code)
        .bind(&value_text)
        .bind(input.value_numeric)
        .bind(&input.unit)
        .bind(flag.as_str())
        .bind(&fhir_str)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Ehr,
                    action: "OBSERVATION_RECORD",
                    resource_type: "Observation",
                    resource_id: obs_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &fhir_val,
                    audit_details_json: &serde_json::json!({
                        "loinc_code": input.loinc_code,
                        "abnormal_flag": flag.as_str(),
                    }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(RecordedObservationResult {
            observation: fhir_obs,
            abnormal_flag: flag,
        })
    }

    pub async fn list_by_patient(
        db: &Database,
        site_uid: &str,
        patient_uid: &str,
    ) -> AppResult<Vec<FhirObservation>> {
        CanonicalUid::parse(site_uid)?;
        CanonicalUid::parse(patient_uid)?;

        let rows: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT fhir_json
            FROM ehr_observations
            WHERE site_uid = ?1 AND patient_uid = ?2
            ORDER BY recorded_at DESC
            "#,
        )
        .bind(site_uid)
        .bind(patient_uid)
        .fetch_all(db.pool())
        .await?;

        rows.into_iter()
            .map(|r| serde_json::from_str(&r).map_err(AppError::from))
            .collect()
    }
}

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct FleetDispatchLog {
    pub uid: String,
    pub site_uid: String,
    pub vehicle_callsign: String,
    pub driver_uid: String,
    pub purpose: String,
    pub odometer_start_km: i64,
    pub odometer_end_km: Option<i64>,
    pub fuel_liters: Option<f64>,
    pub status: String,
    pub dispatched_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispatchVehicleInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub vehicle_callsign: String,
    pub driver_uid: String,
    pub purpose: String,
    pub odometer_start_km: i64,
}

/// Ambulance and field vehicle dispatch logs, odometer/fuel tracking, and maintenance schedules.
pub struct FleetService;

impl FleetService {
    pub async fn dispatch_vehicle(
        db: &Database,
        input: DispatchVehicleInput,
    ) -> AppResult<FleetDispatchLog> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.driver_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let fleet_uid = mutation.next_uid(&input.country_code, "FLT").await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            r#"
            INSERT INTO erp_fleet_logs (
                uid, site_uid, vehicle_callsign, driver_uid, purpose,
                odometer_start_km, status, dispatched_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'DISPATCHED', ?7)
            "#,
        )
        .bind(fleet_uid.as_str())
        .bind(&input.site_uid)
        .bind(input.vehicle_callsign.trim())
        .bind(&input.driver_uid)
        .bind(input.purpose.trim())
        .bind(input.odometer_start_km)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": fleet_uid.as_str(),
            "vehicle_callsign": input.vehicle_callsign.trim(),
            "odometer_start_km": input.odometer_start_km,
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "FLEET_DISPATCH",
                    resource_type: "FleetDispatch",
                    resource_id: fleet_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_log(db, fleet_uid.as_str()).await
    }

    pub async fn complete_trip(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        fleet_uid: &str,
        odometer_end_km: i64,
        fuel_liters: Option<f64>,
    ) -> AppResult<FleetDispatchLog> {
        let log = Self::get_log(db, fleet_uid).await?;
        if log.site_uid != site_uid {
            return Err(AppError::Forbidden("fleet log belongs to another site".to_string()));
        }
        if odometer_end_km < log.odometer_start_km {
            return Err(AppError::Validation(
                "odometer_end_km cannot be less than odometer_start_km".to_string(),
            ));
        }

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            UPDATE erp_fleet_logs
            SET odometer_end_km = ?1,
                fuel_liters = ?2,
                status = 'RETURNED'
            WHERE uid = ?3
            "#,
        )
        .bind(odometer_end_km)
        .bind(fuel_liters)
        .bind(fleet_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "fleet_uid": fleet_uid,
            "distance_km": odometer_end_km - log.odometer_start_km,
            "fuel_liters": fuel_liters,
        });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "FLEET_TRIP_COMPLETE",
                    resource_type: "FleetDispatch",
                    resource_id: fleet_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_log(db, fleet_uid).await
    }

    pub async fn get_log(db: &Database, fleet_uid: &str) -> AppResult<FleetDispatchLog> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, vehicle_callsign, driver_uid, purpose,
                   odometer_start_km, odometer_end_km, fuel_liters, status, dispatched_at
            FROM erp_fleet_logs
            WHERE uid = ?1
            "#,
        )
        .bind(fleet_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("fleet log '{fleet_uid}' not found")))
    }
}

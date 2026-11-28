use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct BiomedicalAsset {
    pub uid: String,
    pub site_uid: String,
    pub asset_tag: String,
    pub equipment_name: String,
    pub serial_number: String,
    pub calibration_due_date: Option<String>,
    pub condition_status: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterAssetInput {
    pub country_code: String,
    pub site_uid: String,
    pub actor_uid: String,
    pub asset_tag: String,
    pub equipment_name: String,
    pub serial_number: String,
    pub calibration_due_date: Option<String>,
}

/// Biomedical equipment registry, serial tracking, and calibration schedules.
pub struct AssetService;

impl AssetService {
    pub async fn register_asset(
        db: &Database,
        input: RegisterAssetInput,
    ) -> AppResult<BiomedicalAsset> {
        CanonicalUid::parse(&input.site_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let asset_uid = mutation.next_uid(&input.country_code, "ASST").await?;

        sqlx::query(
            r#"
            INSERT INTO erp_assets (
                uid, site_uid, asset_tag, equipment_name, serial_number,
                calibration_due_date, condition_status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'OPERATIONAL')
            "#,
        )
        .bind(asset_uid.as_str())
        .bind(&input.site_uid)
        .bind(input.asset_tag.trim())
        .bind(input.equipment_name.trim())
        .bind(input.serial_number.trim())
        .bind(&input.calibration_due_date)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": asset_uid.as_str(),
            "asset_tag": input.asset_tag.trim(),
            "equipment_name": input.equipment_name.trim(),
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "ASSET_REGISTER",
                    resource_type: "BiomedicalAsset",
                    resource_id: asset_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_asset(db, asset_uid.as_str()).await
    }

    pub async fn record_calibration(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        asset_uid: &str,
        next_due_date: &str,
        condition_status: &str,
    ) -> AppResult<BiomedicalAsset> {
        let existing = Self::get_asset(db, asset_uid).await?;
        if existing.site_uid != site_uid {
            return Err(AppError::Forbidden("asset belongs to another site".to_string()));
        }

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            r#"
            UPDATE erp_assets
            SET calibration_due_date = ?1,
                condition_status = ?2,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?3
            "#,
        )
        .bind(next_due_date)
        .bind(condition_status.trim().to_ascii_uppercase())
        .bind(asset_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "asset_uid": asset_uid,
            "calibration_due_date": next_due_date,
            "condition_status": condition_status.trim().to_ascii_uppercase(),
        });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "ASSET_CALIBRATE",
                    resource_type: "BiomedicalAsset",
                    resource_id: asset_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_asset(db, asset_uid).await
    }

    pub async fn list_calibration_due(
        db: &Database,
        site_uid: &str,
        as_of_date: NaiveDate,
    ) -> AppResult<Vec<BiomedicalAsset>> {
        CanonicalUid::parse(site_uid)?;
        let date_str = as_of_date.format("%Y-%m-%d").to_string();

        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, asset_tag, equipment_name, serial_number,
                   calibration_due_date, condition_status, updated_at
            FROM erp_assets
            WHERE site_uid = ?1
              AND calibration_due_date IS NOT NULL
              AND calibration_due_date <= ?2
            ORDER BY calibration_due_date ASC
            "#,
        )
        .bind(site_uid)
        .bind(date_str)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }

    pub async fn get_asset(db: &Database, asset_uid: &str) -> AppResult<BiomedicalAsset> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, asset_tag, equipment_name, serial_number,
                   calibration_due_date, condition_status, updated_at
            FROM erp_assets
            WHERE uid = ?1
            "#,
        )
        .bind(asset_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("asset '{asset_uid}' not found")))
    }
}

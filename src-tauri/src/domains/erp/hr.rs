use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct StaffMember {
    pub uid: String,
    pub site_uid: String,
    pub department_uid: String,
    pub full_name: String,
    pub role_title: String,
    pub shift_roster_json: String,
    pub leave_balance_days: i64,
    pub status: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterStaffInput {
    pub country_code: String,
    pub site_uid: String,
    pub department_uid: String,
    pub actor_uid: String,
    pub full_name: String,
    pub role_title: String,
    pub leave_balance_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogAttendanceInput {
    pub site_uid: String,
    pub actor_uid: String,
    pub staff_uid: String,
    pub shift_date: String,
    pub attendance_status: String,
    pub check_in_time: Option<String>,
    pub check_out_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttendanceLog {
    pub staff_uid: String,
    pub site_uid: String,
    pub shift_date: String,
    pub attendance_status: String,
    pub check_in_time: Option<String>,
    pub check_out_time: Option<String>,
    pub logged_at: String,
}

/// Field staff directory, shift rosters, attendance logs, and leave approvals.
pub struct HrService;

impl HrService {
    pub async fn register_staff(
        db: &Database,
        input: RegisterStaffInput,
    ) -> AppResult<StaffMember> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.department_uid)?;

        let mut mutation = db.begin_atomic().await?;
        let staff_uid = mutation.next_uid(&input.country_code, "HR").await?;

        sqlx::query(
            r#"
            INSERT INTO erp_hr_staff (
                uid, site_uid, department_uid, full_name, role_title,
                shift_roster_json, leave_balance_days, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, 'ACTIVE')
            "#,
        )
        .bind(staff_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.department_uid)
        .bind(input.full_name.trim())
        .bind(input.role_title.trim())
        .bind(input.leave_balance_days.max(0))
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({
            "uid": staff_uid.as_str(),
            "full_name": input.full_name.trim(),
            "role_title": input.role_title.trim(),
        });

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "HR_STAFF_REGISTER",
                    resource_type: "StaffMember",
                    resource_id: staff_uid.as_str(),
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_staff(db, staff_uid.as_str()).await
    }

    pub async fn update_shift_roster(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        staff_uid: &str,
        shifts: serde_json::Value,
    ) -> AppResult<StaffMember> {
        let staff = Self::get_staff(db, staff_uid).await?;
        if staff.site_uid != site_uid {
            return Err(AppError::Forbidden("staff belongs to another site".to_string()));
        }

        let roster_str = serde_json::to_string(&shifts)?;
        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            "UPDATE erp_hr_staff SET shift_roster_json = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE uid = ?2",
        )
        .bind(&roster_str)
        .bind(staff_uid)
        .execute(&mut **mutation.tx())
        .await?;

        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "HR_ROSTER_UPDATE",
                    resource_type: "StaffMember",
                    resource_id: staff_uid,
                    operation: SyncOperation::Update,
                    payload_json: &shifts,
                    audit_details_json: &serde_json::json!({ "staff_uid": staff_uid }),
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_staff(db, staff_uid).await
    }

    pub async fn approve_leave(
        db: &Database,
        site_uid: &str,
        actor_uid: &str,
        staff_uid: &str,
        days_requested: i64,
    ) -> AppResult<StaffMember> {
        if days_requested <= 0 {
            return Err(AppError::Validation(
                "days_requested must be positive".to_string(),
            ));
        }

        let staff = Self::get_staff(db, staff_uid).await?;
        if staff.site_uid != site_uid {
            return Err(AppError::Forbidden("staff belongs to another site".to_string()));
        }
        if staff.leave_balance_days < days_requested {
            return Err(AppError::Conflict(format!(
                "insufficient leave balance ({} days) for request ({days_requested} days)",
                staff.leave_balance_days
            )));
        }

        let mut mutation = db.begin_atomic().await?;
        sqlx::query(
            "UPDATE erp_hr_staff SET leave_balance_days = leave_balance_days - ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE uid = ?2",
        )
        .bind(days_requested)
        .bind(staff_uid)
        .execute(&mut **mutation.tx())
        .await?;

        let payload = serde_json::json!({ "staff_uid": staff_uid, "days_approved": days_requested });
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid,
                    actor_uid,
                    domain: DomainKind::Erp,
                    action: "HR_LEAVE_APPROVE",
                    resource_type: "StaffMember",
                    resource_id: staff_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Self::get_staff(db, staff_uid).await
    }

    pub async fn log_attendance(
        db: &Database,
        input: LogAttendanceInput,
    ) -> AppResult<AttendanceLog> {
        let staff = Self::get_staff(db, &input.staff_uid).await?;
        if staff.site_uid != input.site_uid {
            return Err(AppError::Forbidden(
                "staff belongs to another site".to_string(),
            ));
        }

        let status = input.attendance_status.trim().to_ascii_uppercase();
        if !matches!(status.as_str(), "PRESENT" | "LATE" | "ABSENT" | "ON_LEAVE") {
            return Err(AppError::Validation(format!(
                "invalid attendance_status '{}'",
                input.attendance_status
            )));
        }

        let entry = AttendanceLog {
            staff_uid: input.staff_uid.clone(),
            site_uid: input.site_uid.clone(),
            shift_date: input.shift_date.trim().to_string(),
            attendance_status: status,
            check_in_time: input.check_in_time,
            check_out_time: input.check_out_time,
            logged_at: Utc::now().to_rfc3339(),
        };

        let payload = serde_json::to_value(&entry)?;
        let mut mutation = db.begin_atomic().await?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.actor_uid,
                    domain: DomainKind::Erp,
                    action: "HR_ATTENDANCE_LOG",
                    resource_type: "StaffAttendance",
                    resource_id: &input.staff_uid,
                    operation: SyncOperation::Update,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;
        mutation.commit().await?;

        Ok(entry)
    }

    pub async fn get_staff(db: &Database, staff_uid: &str) -> AppResult<StaffMember> {
        sqlx::query_as(
            r#"
            SELECT uid, site_uid, department_uid, full_name, role_title,
                   shift_roster_json, leave_balance_days, status, updated_at
            FROM erp_hr_staff
            WHERE uid = ?1
            "#,
        )
        .bind(staff_uid)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("staff '{staff_uid}' not found")))
    }

    pub async fn list_site_staff(db: &Database, site_uid: &str) -> AppResult<Vec<StaffMember>> {
        CanonicalUid::parse(site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, department_uid, full_name, role_title,
                   shift_roster_json, leave_balance_days, status, updated_at
            FROM erp_hr_staff
            WHERE site_uid = ?1
            ORDER BY full_name ASC
            "#,
        )
        .bind(site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

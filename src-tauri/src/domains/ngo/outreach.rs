use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::uid::CanonicalUid;
use crate::db::{Database, MutationRecord, SyncOperation};
use crate::error::AppResult;
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct OutreachVisit {
    pub uid: String,
    pub site_uid: String,
    pub chw_uid: String,
    pub beneficiary_uid: String,
    pub visit_notes: String,
    pub referred_to_site_uid: Option<String>,
    pub referral_urgency: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub visited_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogOutreachVisitInput {
    pub country_code: String,
    pub site_uid: String,
    pub chw_uid: String,
    pub beneficiary_uid: String,
    pub visit_notes: String,
    pub referred_to_site_uid: Option<String>,
    pub referral_urgency: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// Community Health Worker (CHW) mobile home-visit logs and `Site`-scoped electronic clinical referrals.
pub struct OutreachService;

impl OutreachService {
    pub async fn log_visit_and_referral(
        db: &Database,
        input: LogOutreachVisitInput,
    ) -> AppResult<OutreachVisit> {
        CanonicalUid::parse(&input.site_uid)?;
        CanonicalUid::parse(&input.chw_uid)?;
        CanonicalUid::parse(&input.beneficiary_uid)?;
        if let Some(ref target_site) = input.referred_to_site_uid {
            CanonicalUid::parse(target_site)?;
        }

        let mut mutation = db.begin_atomic().await?;
        let visit_uid = mutation.next_uid(&input.country_code, "OUT").await?;
        let now = Utc::now().to_rfc3339();
        let urgency = input
            .referral_urgency
            .as_ref()
            .map(|u| u.trim().to_ascii_uppercase());

        sqlx::query(
            r#"
            INSERT INTO ngo_outreach_visits (
                uid, site_uid, chw_uid, beneficiary_uid, visit_notes,
                referred_to_site_uid, referral_urgency, latitude, longitude, visited_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
        )
        .bind(visit_uid.as_str())
        .bind(&input.site_uid)
        .bind(&input.chw_uid)
        .bind(&input.beneficiary_uid)
        .bind(input.visit_notes.trim())
        .bind(&input.referred_to_site_uid)
        .bind(&urgency)
        .bind(input.latitude)
        .bind(input.longitude)
        .bind(&now)
        .execute(&mut **mutation.tx())
        .await?;

        let visit = OutreachVisit {
            uid: visit_uid.to_string(),
            site_uid: input.site_uid.clone(),
            chw_uid: input.chw_uid.clone(),
            beneficiary_uid: input.beneficiary_uid,
            visit_notes: input.visit_notes.trim().to_string(),
            referred_to_site_uid: input.referred_to_site_uid,
            referral_urgency: urgency,
            latitude: input.latitude,
            longitude: input.longitude,
            visited_at: now,
        };

        let payload = serde_json::to_value(&visit)?;
        mutation
            .record_mutation(
                MutationRecord {
                    site_uid: &input.site_uid,
                    actor_uid: &input.chw_uid,
                    domain: DomainKind::Ngo,
                    action: if visit.referred_to_site_uid.is_some() {
                        "CHW_CLINICAL_REFERRAL"
                    } else {
                        "CHW_HOME_VISIT"
                    },
                    resource_type: "OutreachVisit",
                    resource_id: &visit.uid,
                    operation: SyncOperation::Create,
                    payload_json: &payload,
                    audit_details_json: &payload,
                },
                None,
            )
            .await?;

        mutation.commit().await?;
        Ok(visit)
    }

    pub async fn list_referrals_to_clinic(
        db: &Database,
        clinic_site_uid: &str,
    ) -> AppResult<Vec<OutreachVisit>> {
        CanonicalUid::parse(clinic_site_uid)?;
        let rows = sqlx::query_as(
            r#"
            SELECT uid, site_uid, chw_uid, beneficiary_uid, visit_notes,
                   referred_to_site_uid, referral_urgency, latitude, longitude, visited_at
            FROM ngo_outreach_visits
            WHERE referred_to_site_uid = ?1
            ORDER BY visited_at DESC
            "#,
        )
        .bind(clinic_site_uid)
        .fetch_all(db.pool())
        .await?;
        Ok(rows)
    }
}

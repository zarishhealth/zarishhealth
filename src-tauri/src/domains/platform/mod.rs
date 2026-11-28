pub mod audit;
pub mod auth;
pub mod backup;
pub mod config;
pub mod files;
pub mod hierarchy;
pub mod identity;
pub mod rbac;
pub mod reference;
pub mod sync;

use std::path::PathBuf;

use crate::error::AppResult;

pub use audit::{AuditChainReport, AuditEntry, AuditQueryFilter, AuditService};
pub use auth::{AuthService, AuthSession, OAuthCallbackResult, OAuthLoopbackInit, OAuthTokenResponse};
pub use backup::{BackupManifest, BackupService};
pub use config::{ConfigService, FeatureFlags, FormSchemaRecord, ImportMapManifest, ImportMapModule};
pub use files::{FileService, StoredAttachment};
pub use hierarchy::{
    CountryMission, Department, HierarchySeedStats, HierarchyService, HierarchyTree,
    Organization, ProjectOffice, Site, SiteLineage,
};
pub use identity::{CreateUserInput, IdentityService, UserProfile};
pub use rbac::{AccessContext, PermissionAction, RbacPolicy, RbacService, ResourceScope, ScopeLevel, UpsertPolicyInput};
pub use reference::{ReferenceConcept, ReferenceConceptInput, ReferenceService};
pub use sync::{ConflictResolutionStrategy, SyncCheckpoint, SyncQueueEntry, SyncService, SyncSummary};

/// Unified Core Platform & Governance service registry (`zh_core::platform`).
#[derive(Debug, Clone)]
pub struct PlatformServices {
    pub auth: AuthService,
    pub files: FileService,
    pub feature_flags: FeatureFlags,
}

impl PlatformServices {
    pub async fn init(attachments_sandbox_dir: PathBuf) -> AppResult<Self> {
        let files = FileService::init(attachments_sandbox_dir).await?;
        Ok(Self {
            auth: AuthService::default(),
            files,
            feature_flags: FeatureFlags::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::event_bus::{DomainKind, EventBus};
    use uuid::Uuid;

    async fn setup_test_db(tag: &str) -> (Database, PathBuf) {
        let db_path = std::env::temp_dir().join(format!("zarish_plat_{tag}_{}.db", Uuid::new_v4()));
        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect db");
        (db, db_path)
    }

    fn cleanup_db(db_path: &PathBuf) {
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    }

    #[tokio::test]
    async fn platform_identity_auth_rbac_and_audit_chain_workflow() {
        let (db, db_path) = setup_test_db("auth_rbac");

        let seed_json = include_str!("../../../../config/hierarchy.seed.json");
        let stats = HierarchyService::seed_from_json(&db, seed_json)
            .await
            .expect("seed hierarchy");
        assert!(stats.sites >= 5);

        let lineage = HierarchyService::get_site_lineage(&db, "ZH-BD-SITE-000104")
            .await
            .expect("resolve lineage");
        assert_eq!(lineage.country_mission.iso_country_code, "BD");
        assert_eq!(lineage.organization.uid, "ZH-GL-ORG-000001");

        let user = IdentityService::create_user(
            &db,
            "SYSTEM",
            CreateUserInput {
                country_code: "BD".to_string(),
                site_uid: "ZH-BD-SITE-000104".to_string(),
                department_uid: "ZH-BD-DEPT-000021".to_string(),
                username: "dr.elena".to_string(),
                full_name: "Dr. Elena Vance".to_string(),
                role_code: "CLINICIAN".to_string(),
                pin_or_password: "StrongFieldPin#2026".to_string(),
                practitioner_fhir: Some(serde_json::json!({
                    "resourceType": "Practitioner",
                    "active": true
                })),
            },
        )
        .await
        .expect("create clinician");

        let auth = AuthService::new(8);
        let session = auth
            .authenticate_offline(&db, "dr.elena", "StrongFieldPin#2026", "ZH-BD-SITE-000104")
            .await
            .expect("offline login succeeds");
        assert_eq!(session.user_uid, user.uid);

        RbacService::upsert_policy(
            &db,
            &user.uid,
            "ZH-BD-SITE-000104",
            UpsertPolicyInput {
                country_code: "BD".to_string(),
                role_code: "CLINICIAN".to_string(),
                domain: DomainKind::Ehr,
                resource_type: "Patient".to_string(),
                actions: vec![PermissionAction::Read, PermissionAction::Create],
                scope_level: ScopeLevel::Site,
            },
        )
        .await
        .expect("upsert rbac policy");

        let ctx = AccessContext {
            user_uid: session.user_uid.clone(),
            role_code: session.role_code.clone(),
            site_uid: session.site_uid.clone(),
            department_uid: session.department_uid.clone(),
        };

        RbacService::authorize(
            &db,
            &ctx,
            DomainKind::Ehr,
            "Patient",
            PermissionAction::Read,
            &ResourceScope {
                site_uid: "ZH-BD-SITE-000104".to_string(),
                department_uid: None,
            },
        )
        .await
        .expect("same-site read allowed");

        let cross_site = RbacService::authorize(
            &db,
            &ctx,
            DomainKind::Ehr,
            "Patient",
            PermissionAction::Read,
            &ResourceScope {
                site_uid: "ZH-BD-SITE-000107".to_string(),
                department_uid: None,
            },
        )
        .await;
        assert!(cross_site.is_err());

        let report = AuditService::verify_hash_chain(&db)
            .await
            .expect("verify audit chain");
        assert!(report.valid);
        assert!(report.total_entries >= 3);

        cleanup_db(&db_path);
    }

    #[tokio::test]
    async fn platform_sandboxed_files_and_aes256_backup_roundtrip() {
        let (db, db_path) = setup_test_db("files_backup");
        let sandbox_dir = std::env::temp_dir().join(format!("zarish_files_{}", Uuid::new_v4()));
        let files = FileService::init(sandbox_dir.clone())
            .await
            .expect("init file sandbox");

        let stored = files
            .store_attachment(
                &db,
                "BD",
                "ZH-BD-SITE-000104",
                "ZH-BD-USER-000001",
                "ZH-BD-PAT-000001",
                "../../etc/passwd/../chest_xray.png",
                "image/png",
                b"\x89PNG\r\n\x1a\nFAKE_XRAY_BYTES",
            )
            .await
            .expect("store sanitized attachment");

        assert_eq!(stored.file_name, "chest_xray.png");
        let (_meta, read_bytes) = files
            .read_attachment(&db, &stored.uid, "ZH-BD-SITE-000104")
            .await
            .expect("read verified attachment");
        assert_eq!(read_bytes, b"\x89PNG\r\n\x1a\nFAKE_XRAY_BYTES");

        let backup_file = std::env::temp_dir().join(format!("zarish_bak_{}.zhbak", Uuid::new_v4()));
        let restored_db = std::env::temp_dir().join(format!("zarish_restored_{}.db", Uuid::new_v4()));

        let manifest = BackupService::export_encrypted_bundle(
            &db,
            "ZH-BD-SITE-000104",
            "ZH-BD-USER-000001",
            "CampClinicMasterKey!2026",
            &backup_file,
        )
        .await
        .expect("export encrypted backup");
        assert!(manifest.encrypted_bytes > 36);

        let restored_size = BackupService::restore_encrypted_bundle(
            &backup_file,
            "CampClinicMasterKey!2026",
            &restored_db,
        )
        .await
        .expect("restore encrypted backup");
        assert!(restored_size > 0);

        let _ = std::fs::remove_dir_all(&sandbox_dir);
        let _ = std::fs::remove_file(&backup_file);
        let _ = std::fs::remove_file(&restored_db);
        cleanup_db(&db_path);
    }
}

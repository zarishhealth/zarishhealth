pub mod asset;
pub mod finance;
pub mod fleet;
pub mod grant;
pub mod hr;
pub mod inventory;
pub mod procurement;
pub mod warehouse;

pub use asset::{AssetService, BiomedicalAsset, RegisterAssetInput};
pub use finance::{FinanceLedgerEntry, FinanceService, GrantBurnRateReport, PostVoucherInput};
pub use fleet::{DispatchVehicleInput, FleetDispatchLog, FleetService};
pub use grant::{CreateGrantInput, GrantAgreement, GrantBudgetCheck, GrantService};
pub use hr::{AttendanceLog, HrService, LogAttendanceInput, RegisterStaffInput, StaffMember};
pub use inventory::{
    FefoBatchDeduction, InventoryBatch, InventoryService, ReceiveBatchInput, StockAlert,
};
pub use procurement::{CreatePurchaseRequestInput, ProcurementLineItem, ProcurementRecord, ProcurementService};
pub use warehouse::{
    ColdChainLog, ConfirmGrnTransferInput, InitiateTransferInput, RecordColdChainInput,
    WarehouseService, WarehouseTransfer,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::event_bus::EventBus;
    use std::path::PathBuf;
    use uuid::Uuid;

    async fn setup_erp_db(tag: &str) -> (Database, PathBuf) {
        let db_path = std::env::temp_dir().join(format!("zarish_erp_{tag}_{}.db", Uuid::new_v4()));
        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect erp db");
        (db, db_path)
    }

    fn cleanup_erp_db(db_path: &PathBuf) {
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    }

    #[tokio::test]
    async fn grant_to_procurement_enforces_restricted_budget_lifecycle() {
        let (db, db_path) = setup_erp_db("grant_proc");
        let site = "ZH-BD-SITE-000104";
        let actor = "ZH-BD-USER-000005";

        let grant = GrantService::create_grant(
            &db,
            CreateGrantInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                project_uid: "ZH-BD-PROJ-000011".to_string(),
                donor_name: "ECHO Humanitarian Aid".to_string(),
                grant_code: "GRANT-ECHO-2026-01".to_string(),
                currency: "BDT".to_string(),
                total_budget: 100_000.0,
                start_date: "2026-01-01".to_string(),
                end_date: "2026-12-31".to_string(),
            },
        )
        .await
        .expect("create grant");

        // Attempt over-budget PR -> must fail with Conflict
        let over_budget = ProcurementService::create_purchase_request(
            &db,
            CreatePurchaseRequestInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                grant_uid: grant.uid.clone(),
                currency: "BDT".to_string(),
                line_items: vec![ProcurementLineItem {
                    item_code: "RUTF-BOX".to_string(),
                    description: "PlumpyNut Therapeutic Food Cartons".to_string(),
                    quantity: 30,
                    unit_price: 5_000.0, // 150,000 > 100,000
                }],
            },
        )
        .await;
        assert!(over_budget.is_err(), "PR exceeding grant budget must be rejected");

        // Valid PR (60,000 BDT) -> RFQ -> PO (commits 60,000) -> GRN (expends 60,000)
        let pr = ProcurementService::create_purchase_request(
            &db,
            CreatePurchaseRequestInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                grant_uid: grant.uid.clone(),
                currency: "BDT".to_string(),
                line_items: vec![ProcurementLineItem {
                    item_code: "RUTF-BOX".to_string(),
                    description: "PlumpyNut Therapeutic Food Cartons".to_string(),
                    quantity: 12,
                    unit_price: 5_000.0,
                }],
            },
        )
        .await
        .expect("approve within-budget PR");
        assert_eq!(pr.stage, "PR");

        let rfq = ProcurementService::advance_to_rfq(
            &db,
            site,
            actor,
            &pr.uid,
            "Dhaka Medical Supplies Ltd",
        )
        .await
        .expect("advance to RFQ");
        assert_eq!(rfq.stage, "RFQ");

        let po = ProcurementService::issue_purchase_order(&db, site, actor, &rfq.uid)
            .await
            .expect("issue PO");
        assert_eq!(po.stage, "PO");

        let committed_grant = GrantService::get_grant(&db, &grant.uid).await.unwrap();
        assert_eq!(committed_grant.committed_amount, 60_000.0);
        assert_eq!(committed_grant.expended_amount, 0.0);

        // Second PR of 50,000 BDT must fail because remaining available is 40,000 BDT
        let second_over = ProcurementService::create_purchase_request(
            &db,
            CreatePurchaseRequestInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                grant_uid: grant.uid.clone(),
                currency: "BDT".to_string(),
                line_items: vec![ProcurementLineItem {
                    item_code: "ORS-SACHET".to_string(),
                    description: "Oral Rehydration Salts".to_string(),
                    quantity: 1000,
                    unit_price: 50.0,
                }],
            },
        )
        .await;
        assert!(second_over.is_err(), "committed PO funds must block over-allocation");

        let grn = ProcurementService::complete_grn(&db, "BD", site, actor, &po.uid, "GRN-2026-009")
            .await
            .expect("complete GRN");
        assert_eq!(grn.status, "COMPLETED");

        let settled_grant = GrantService::get_grant(&db, &grant.uid).await.unwrap();
        assert_eq!(settled_grant.committed_amount, 0.0);
        assert_eq!(settled_grant.expended_amount, 60_000.0);

        let ledger = FinanceService::list_site_ledger(&db, site).await.unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].amount, 60_000.0);

        cleanup_erp_db(&db_path);
    }

    #[tokio::test]
    async fn fefo_allocation_skips_expired_and_splits_across_earliest_batches() {
        let (db, db_path) = setup_erp_db("fefo_split");
        let site = "ZH-BD-SITE-000105";
        let actor = "ZH-BD-USER-000006";

        // Expired batch (must be skipped by FEFO)
        InventoryService::receive_batch(
            &db,
            ReceiveBatchInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                item_code: "ORS-ZINC".to_string(),
                item_name: "ORS + Zinc Co-Pack".to_string(),
                batch_number: "LOT-EXPIRED".to_string(),
                expiry_date: "2020-01-01".to_string(),
                quantity: 50,
                reorder_level: 10,
                unit_cost: 12.0,
                currency: "BDT".to_string(),
                reference_uid: None,
            },
        )
        .await
        .unwrap();

        // Earliest valid batch: 25 units
        let batch_early = InventoryService::receive_batch(
            &db,
            ReceiveBatchInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                item_code: "ORS-ZINC".to_string(),
                item_name: "ORS + Zinc Co-Pack".to_string(),
                batch_number: "LOT-2027-JAN".to_string(),
                expiry_date: "2027-01-15".to_string(),
                quantity: 25,
                reorder_level: 10,
                unit_cost: 12.0,
                currency: "BDT".to_string(),
                reference_uid: None,
            },
        )
        .await
        .unwrap();

        // Later valid batch: 100 units
        let batch_late = InventoryService::receive_batch(
            &db,
            ReceiveBatchInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: actor.to_string(),
                item_code: "ORS-ZINC".to_string(),
                item_name: "ORS + Zinc Co-Pack".to_string(),
                batch_number: "LOT-2028-AUG".to_string(),
                expiry_date: "2028-08-30".to_string(),
                quantity: 100,
                reorder_level: 10,
                unit_cost: 12.0,
                currency: "BDT".to_string(),
                reference_uid: None,
            },
        )
        .await
        .unwrap();

        let deductions = InventoryService::allocate_fefo(
            &db,
            "BD",
            site,
            actor,
            "ORS-ZINC",
            40,
            Some("ZH-BD-DISP-000010"),
        )
        .await
        .expect("FEFO allocation succeeds across 2 batches");

        assert_eq!(deductions.len(), 2);
        assert_eq!(deductions[0].batch_uid, batch_early.uid);
        assert_eq!(deductions[0].quantity_deducted, 25);
        assert_eq!(deductions[0].remaining_in_batch, 0);

        assert_eq!(deductions[1].batch_uid, batch_late.uid);
        assert_eq!(deductions[1].quantity_deducted, 15);
        assert_eq!(deductions[1].remaining_in_batch, 85);

        let alerts = InventoryService::list_alerts(&db, site, 60).await.unwrap();
        assert!(alerts.iter().any(|a| a.alert_kind == "EXPIRED"));

        cleanup_erp_db(&db_path);
    }

    #[tokio::test]
    async fn warehouse_cold_chain_hr_fleet_and_asset_operations() {
        let (db, db_path) = setup_erp_db("ops_suite");
        let hub_site = "ZH-BD-SITE-000101";
        let clinic_site = "ZH-BD-SITE-000104";
        let dept = "ZH-BD-DEPT-000010";
        let actor = "ZH-BD-USER-000008";

        let batch = InventoryService::receive_batch(
            &db,
            ReceiveBatchInput {
                country_code: "BD".to_string(),
                site_uid: hub_site.to_string(),
                actor_uid: actor.to_string(),
                item_code: "PENTA-VAC".to_string(),
                item_name: "Pentavalent Vaccine 10-Dose Vial".to_string(),
                batch_number: "VAX-2026-99".to_string(),
                expiry_date: "2027-09-30".to_string(),
                quantity: 100,
                reorder_level: 20,
                unit_cost: 2.5,
                currency: "USD".to_string(),
                reference_uid: None,
            },
        )
        .await
        .unwrap();

        let transfer = WarehouseService::initiate_transfer(
            &db,
            InitiateTransferInput {
                country_code: "BD".to_string(),
                from_site_uid: hub_site.to_string(),
                to_site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                batch_uid: batch.uid.clone(),
                quantity: 40,
                dispatch_temp_c: Some(4.2),
            },
        )
        .await
        .unwrap();
        assert_eq!(transfer.status, "IN_TRANSIT");

        let grn = WarehouseService::confirm_grn_receipt(
            &db,
            ConfirmGrnTransferInput {
                country_code: "BD".to_string(),
                to_site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                transfer_uid: transfer.uid.clone(),
                grn_number: "GRN-WH-104".to_string(),
                arrival_temp_c: Some(5.1),
            },
        )
        .await
        .unwrap();
        assert_eq!(grn.status, "RECEIVED");

        let excursion = WarehouseService::record_cold_chain_temp(
            &db,
            RecordColdChainInput {
                country_code: "BD".to_string(),
                site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                unit_name: "ILR-FRIDGE-01".to_string(),
                temperature_c: 9.4,
            },
        )
        .await
        .unwrap();
        assert_eq!(excursion.excursion_alert, 1);

        let staff = HrService::register_staff(
            &db,
            RegisterStaffInput {
                country_code: "BD".to_string(),
                site_uid: clinic_site.to_string(),
                department_uid: dept.to_string(),
                actor_uid: actor.to_string(),
                full_name: "Dr. Tariq Hasan".to_string(),
                role_title: "Medical Officer".to_string(),
                leave_balance_days: 14,
            },
        )
        .await
        .unwrap();

        let att = HrService::log_attendance(
            &db,
            LogAttendanceInput {
                site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                staff_uid: staff.uid.clone(),
                shift_date: "2026-11-28".to_string(),
                attendance_status: "present".to_string(),
                check_in_time: Some("08:00".to_string()),
                check_out_time: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(att.attendance_status, "PRESENT");

        let fleet = FleetService::dispatch_vehicle(
            &db,
            DispatchVehicleInput {
                country_code: "BD".to_string(),
                site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                vehicle_callsign: "AMB-CXB-02".to_string(),
                driver_uid: actor.to_string(),
                purpose: "Cold-chain vaccine run".to_string(),
                odometer_start_km: 12_400,
            },
        )
        .await
        .unwrap();
        let returned = FleetService::complete_trip(
            &db,
            clinic_site,
            actor,
            &fleet.uid,
            12_448,
            Some(6.5),
        )
        .await
        .unwrap();
        assert_eq!(returned.status, "RETURNED");

        let asset = AssetService::register_asset(
            &db,
            RegisterAssetInput {
                country_code: "BD".to_string(),
                site_uid: clinic_site.to_string(),
                actor_uid: actor.to_string(),
                asset_tag: "BIOMED-CXB-007".to_string(),
                equipment_name: "Mindray Hematology Analyzer".to_string(),
                serial_number: "SN-MR-88412".to_string(),
                calibration_due_date: Some("2026-12-01".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(asset.condition_status, "OPERATIONAL");

        cleanup_erp_db(&db_path);
    }
}

use std::time::Duration;

use chrono::Utc;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::platform::audit::AuditService;
use crate::domains::platform::hierarchy::HierarchyService;
use crate::domains::platform::sync::{SyncQueueEntry, SyncService};
use crate::error::{AppError, AppResult};
use crate::event_bus::{DomainEvent, DomainKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FhirSyncConfig {
    pub site_uid: String,
    pub hub_base_url: Option<String>,
    pub bearer_token: Option<String>,
    pub probe_interval_secs: u64,
    pub batch_size: i64,
    pub request_timeout_secs: u64,
}

impl FhirSyncConfig {
    pub fn for_site(site_uid: impl Into<String>) -> Self {
        Self {
            site_uid: site_uid.into(),
            hub_base_url: None,
            bearer_token: None,
            probe_interval_secs: 15,
            batch_size: 50,
            request_timeout_secs: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirBundleMeta {
    pub last_updated: String,
    pub source_site_uid: String,
    pub max_lamport_clock: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirBundleEntryRequest {
    pub method: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_match: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirBundleEntry {
    pub full_url: String,
    pub resource: serde_json::Value,
    pub request: FhirBundleEntryRequest,
}

/// Strict HL7 FHIR R5 Transaction Bundle (`resourceType: "Bundle"`, `type: "transaction"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FhirTransactionBundle {
    pub resource_type: String,
    pub id: String,
    #[serde(rename = "type")]
    pub bundle_type: String,
    pub timestamp: String,
    pub meta: FhirBundleMeta,
    pub entry: Vec<FhirBundleEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FhirSyncCycleReport {
    pub probed_online: bool,
    pub hub_endpoint: Option<String>,
    pub pending_scanned: usize,
    pub synced_count: usize,
    pub conflict_count: usize,
    pub failed_count: usize,
    pub bundle_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpstreamConflictItem {
    queue_id: Option<String>,
    resource_id: Option<String>,
    server_resource: Option<serde_json::Value>,
    reason: Option<String>,
}

/// Non-blocking Tokio synchronization worker that probes upstream connectivity,
/// packages `PENDING` `sync_event_queue` entries into HL7 FHIR R5 Transaction Bundles,
/// transmits them over TLS 1.3 via `reqwest`, and preserves HTTP 409 conflicts.
pub struct FhirSyncWorker;

impl FhirSyncWorker {
    /// Constructs a `reqwest::Client` pinned to `rustls` with TLS 1.3 enforced.
    pub fn build_tls13_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
        reqwest::Client::builder()
            .use_rustls_tls()
            .min_tls_version(reqwest::tls::Version::TLS_1_3)
            .timeout(Duration::from_secs(timeout_secs.max(3)))
            .build()
            .map_err(|e| AppError::Transport(format!("failed to construct TLS 1.3 client: {e}")))
    }

    /// Packages `PENDING` `sync_event_queue` rows into an HL7 FHIR R5 Transaction Bundle.
    pub fn build_transaction_bundle(
        site_uid: &str,
        entries: &[SyncQueueEntry],
    ) -> AppResult<(FhirTransactionBundle, Vec<String>)> {
        CanonicalUid::parse(site_uid)?;

        let mut bundle_entries = Vec::with_capacity(entries.len());
        let mut queue_ids = Vec::with_capacity(entries.len());
        let mut max_clock = 0_i64;

        for row in entries {
            if row.lamport_clock > max_clock {
                max_clock = row.lamport_clock;
            }

            let parsed_payload: serde_json::Value = serde_json::from_str(&row.payload_json)
                .unwrap_or_else(|_| serde_json::json!({ "rawPayload": row.payload_json }));

            let resource = normalize_to_fhir_resource(row, parsed_payload);
            let method = match row.operation.as_str() {
                "CREATE" => "POST",
                "UPDATE" => "PUT",
                "DELETE" => "DELETE",
                _ => "POST",
            };

            let url = if method == "POST" {
                resource
                    .get("resourceType")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Basic")
                    .to_string()
            } else {
                let rtype = resource
                    .get("resourceType")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Basic");
                format!("{rtype}/{}", row.resource_id)
            };

            bundle_entries.push(FhirBundleEntry {
                full_url: format!("urn:zarish:{}:{}:{}", row.domain, row.resource_type, row.resource_id),
                resource,
                request: FhirBundleEntryRequest {
                    method: method.to_string(),
                    url,
                    if_match: if method == "PUT" {
                        Some(format!("W/\"lamport-{}\"", row.lamport_clock))
                    } else {
                        None
                    },
                },
            });
            queue_ids.push(row.id.clone());
        }

        let now = Utc::now().to_rfc3339();
        let bundle = FhirTransactionBundle {
            resource_type: "Bundle".to_string(),
            id: Uuid::new_v4().to_string(),
            bundle_type: "transaction".to_string(),
            timestamp: now.clone(),
            meta: FhirBundleMeta {
                last_updated: now,
                source_site_uid: site_uid.to_string(),
                max_lamport_clock: max_clock,
            },
            entry: bundle_entries,
        };

        Ok((bundle, queue_ids))
    }

    /// Performs a lightweight connectivity check against the upstream Country/Project FHIR Hub.
    pub async fn probe_hub_connectivity(client: &reqwest::Client, hub_base_url: &str) -> bool {
        let base = hub_base_url.trim_end_matches('/');
        if !base.starts_with("https://") && !base.starts_with("http://127.0.0.1") {
            return false;
        }

        let health_url = format!("{base}/health");
        if let Ok(resp) = client
            .get(&health_url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                return true;
            }
        }

        let metadata_url = format!("{base}/metadata");
        if let Ok(resp) = client
            .get(&metadata_url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            return resp.status().is_success();
        }

        false
    }

    /// Executes one non-blocking synchronization cycle against the configured or hierarchy-resolved hub.
    pub async fn sync_once(
        db: &Database,
        client: &reqwest::Client,
        config: &FhirSyncConfig,
    ) -> AppResult<FhirSyncCycleReport> {
        CanonicalUid::parse(&config.site_uid)?;

        let hub_url = resolve_hub_endpoint(db, config).await;
        let Some(hub_base_url) = hub_url else {
            return Ok(FhirSyncCycleReport {
                probed_online: false,
                hub_endpoint: None,
                pending_scanned: 0,
                synced_count: 0,
                conflict_count: 0,
                failed_count: 0,
                bundle_id: None,
            });
        };

        if !Self::probe_hub_connectivity(client, &hub_base_url).await {
            debug!(site = %config.site_uid, hub = %hub_base_url, "upstream FHIR hub offline; keeping records in local SQLite queue");
            return Ok(FhirSyncCycleReport {
                probed_online: false,
                hub_endpoint: Some(hub_base_url),
                pending_scanned: 0,
                synced_count: 0,
                conflict_count: 0,
                failed_count: 0,
                bundle_id: None,
            });
        }

        let pending = SyncService::list_pending(db, &config.site_uid, config.batch_size).await?;
        if pending.is_empty() {
            return Ok(FhirSyncCycleReport {
                probed_online: true,
                hub_endpoint: Some(hub_base_url),
                pending_scanned: 0,
                synced_count: 0,
                conflict_count: 0,
                failed_count: 0,
                bundle_id: None,
            });
        }

        let pending_count = pending.len();
        let (bundle, queue_ids) = Self::build_transaction_bundle(&config.site_uid, &pending)?;
        let bundle_id = bundle.id.clone();

        let post_url = hub_base_url.trim_end_matches('/').to_string();
        let mut req = client
            .post(&post_url)
            .header("Content-Type", "application/fhir+json")
            .json(&bundle);

        if let Some(ref token) = config.bearer_token {
            req = req.bearer_auth(token);
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(err) => {
                warn!(error = %err, "FHIR Transaction Bundle POST transport failure");
                return Ok(FhirSyncCycleReport {
                    probed_online: false,
                    hub_endpoint: Some(hub_base_url),
                    pending_scanned: pending_count,
                    synced_count: 0,
                    conflict_count: 0,
                    failed_count: 0,
                    bundle_id: Some(bundle_id),
                });
            }
        };

        let status = resp.status();
        if status.is_success() {
            let synced_count =
                SyncService::mark_synced(db, &config.site_uid, &queue_ids, &bundle_id).await?;
            return Ok(FhirSyncCycleReport {
                probed_online: true,
                hub_endpoint: Some(hub_base_url),
                pending_scanned: pending_count,
                synced_count,
                conflict_count: 0,
                failed_count: 0,
                bundle_id: Some(bundle_id),
            });
        }

        if status == StatusCode::CONFLICT {
            let body_json: serde_json::Value = resp
                .json()
                .await
                .unwrap_or_else(|_| serde_json::json!({ "status": 409, "message": "HTTP 409 Conflict" }));
            let conflict_count =
                Self::record_http_409_conflicts(db, &config.site_uid, &pending, &body_json).await?;
            return Ok(FhirSyncCycleReport {
                probed_online: true,
                hub_endpoint: Some(hub_base_url),
                pending_scanned: pending_count,
                synced_count: 0,
                conflict_count,
                failed_count: 0,
                bundle_id: Some(bundle_id),
            });
        }

        let err_body = resp.text().await.unwrap_or_default();
        let msg = format!("upstream returned HTTP {status}: {err_body}");
        for qid in &queue_ids {
            let _ = SyncService::mark_failed(db, qid, &msg).await;
        }

        Ok(FhirSyncCycleReport {
            probed_online: true,
            hub_endpoint: Some(hub_base_url),
            pending_scanned: pending_count,
            synced_count: 0,
            conflict_count: 0,
            failed_count: queue_ids.len(),
            bundle_id: Some(bundle_id),
        })
    }

    /// Preserves both local and server versions when an upstream hub responds with HTTP 409 Conflict.
    pub async fn record_http_409_conflicts(
        db: &Database,
        site_uid: &str,
        pending: &[SyncQueueEntry],
        server_response: &serde_json::Value,
    ) -> AppResult<usize> {
        let mut marked = 0_usize;

        if let Some(items) = server_response.get("conflicts").and_then(|v| v.as_array()) {
            for raw_item in items {
                if let Ok(item) = serde_json::from_value::<UpstreamConflictItem>(raw_item.clone()) {
                    let matched = pending.iter().find(|p| {
                        item.queue_id.as_deref() == Some(p.id.as_str())
                            || item.resource_id.as_deref() == Some(p.resource_id.as_str())
                    });

                    if let Some(entry) = matched {
                        let server_payload = item
                            .server_resource
                            .unwrap_or_else(|| server_response.clone());
                        let reason = item
                            .reason
                            .unwrap_or_else(|| "HTTP 409 version conflict from FHIR hub".to_string());
                        SyncService::mark_conflict(db, &entry.id, server_payload, &reason).await?;
                        marked += 1;
                    }
                }
            }
        }

        if marked == 0 {
            for entry in pending {
                SyncService::mark_conflict(
                    db,
                    &entry.id,
                    server_response.clone(),
                    "HTTP 409 bundle conflict: manual clinical reconciliation required",
                )
                .await?;
                marked += 1;
            }
        }

        AuditService::log_system_event(
            db,
            site_uid,
            "SYSTEM",
            DomainKind::Platform,
            "FHIR_SYNC_CONFLICT_DETECTED",
            "SyncBundle",
            site_uid,
            serde_json::json!({ "conflict_count": marked }),
        )
        .await?;

        Ok(marked)
    }

    /// Spawns the background Tokio synchronization loop reacting to both `DomainEvent::SyncRequired`
    /// notifications and periodic health-probe intervals.
    pub fn spawn(db: Database, config: FhirSyncConfig) -> (JoinHandle<()>, watch::Sender<bool>) {
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let handle = tokio::spawn(async move {
            let client = match Self::build_tls13_client(config.request_timeout_secs) {
                Ok(c) => c,
                Err(err) => {
                    warn!(error = %err, "FHIR sync worker failed to initialize TLS 1.3 HTTP client");
                    return;
                }
            };

            let mut bus_rx = db.event_bus().subscribe();
            let mut interval =
                tokio::time::interval(Duration::from_secs(config.probe_interval_secs.max(5)));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!(site = %config.site_uid, "FHIR R5 background sync worker started");

            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            info!(site = %config.site_uid, "FHIR R5 background sync worker stopping");
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        if let Err(err) = Self::sync_once(&db, &client, &config).await {
                            warn!(error = %err, "periodic FHIR sync cycle error");
                        }
                    }
                    evt = bus_rx.recv() => {
                        match evt {
                            Ok(DomainEvent::SyncRequired { site_uid, .. }) if site_uid == config.site_uid => {
                                if let Err(err) = Self::sync_once(&db, &client, &config).await {
                                    warn!(error = %err, "event-triggered FHIR sync cycle error");
                                }
                            }
                            Ok(_) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                let _ = Self::sync_once(&db, &client, &config).await;
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        });

        (handle, shutdown_tx)
    }

    /// Projects a native HL7 FHIR R5 Patient JSON into a Bangladesh Core FHIR IG (R4 / DGHS CCDS)
    /// compatible Patient resource for national health information exchange bridges.
    pub fn project_to_bd_core_r4_patient(r5_patient: &serde_json::Value) -> serde_json::Value {
        let id = r5_patient
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let gender = r5_patient
            .get("gender")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let birth_date = r5_patient
            .get("birthDate")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let name = r5_patient
            .get("name")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        let identifier = r5_patient
            .get("identifier")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        let telecom = r5_patient
            .get("telecom")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));

        serde_json::json!({
            "resourceType": "Patient",
            "id": id,
            "meta": {
                "profile": ["https://dghs.gov.bd/fhir/StructureDefinition/bd-patient"],
                "tag": [{
                    "system": "https://zarishhealth.org/interop/fhir-bridge",
                    "code": "BD-CORE-R4"
                }]
            },
            "active": true,
            "identifier": identifier,
            "name": name,
            "telecom": telecom,
            "gender": gender,
            "birthDate": birth_date
        })
    }

    /// Generates an HL7 International Patient Summary (IPS) document Bundle for cross-facility
    /// refugee/host-community referrals (Composition + Patient + Conditions/Allergies/Medications).
    pub fn build_ips_summary_bundle(
        patient_resource: serde_json::Value,
        clinical_resources: Vec<serde_json::Value>,
    ) -> serde_json::Value {
        let now = Utc::now().to_rfc3339();
        let pat_id = patient_resource
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let composition = serde_json::json!({
            "resourceType": "Composition",
            "id": format!("ips-{pat_id}"),
            "status": "final",
            "type": {
                "coding": [{
                    "system": "http://loinc.org",
                    "code": "60591-5",
                    "display": "Patient summary Document"
                }]
            },
            "subject": { "reference": format!("Patient/{pat_id}") },
            "date": now,
            "title": "Zarish Health International Patient Summary (IPS)",
            "section": [
                {
                    "title": "Active Problems, Allergies, Medications & Immunizations",
                    "code": {
                        "coding": [{
                            "system": "http://loinc.org",
                            "code": "11450-4",
                            "display": "Problem list - Reported"
                        }]
                    }
                }
            ]
        });

        let mut entries = vec![
            serde_json::json!({ "fullUrl": format!("urn:zarish:ips:Composition:{pat_id}"), "resource": composition }),
            serde_json::json!({ "fullUrl": format!("urn:zarish:ips:Patient:{pat_id}"), "resource": patient_resource }),
        ];

        for (idx, res) in clinical_resources.into_iter().enumerate() {
            let rtype = res
                .get("resourceType")
                .and_then(|v| v.as_str())
                .unwrap_or("Basic")
                .to_string();
            entries.push(serde_json::json!({
                "fullUrl": format!("urn:zarish:ips:{rtype}:{idx}"),
                "resource": res
            }));
        }

        serde_json::json!({
            "resourceType": "Bundle",
            "id": Uuid::new_v4().to_string(),
            "meta": {
                "profile": ["http://hl7.org/fhir/uv/ips/StructureDefinition/Bundle-uv-ips"]
            },
            "type": "document",
            "timestamp": now,
            "entry": entries
        })
    }
}

async fn resolve_hub_endpoint(db: &Database, config: &FhirSyncConfig) -> Option<String> {
    if let Some(ref url) = config.hub_base_url {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    match HierarchyService::get_site_lineage(db, &config.site_uid).await {
        Ok(lineage) => lineage
            .country_mission
            .fhir_hub_endpoint
            .filter(|s| !s.trim().is_empty()),
        Err(_) => None,
    }
}

fn normalize_to_fhir_resource(
    entry: &SyncQueueEntry,
    mut payload: serde_json::Value,
) -> serde_json::Value {
    let has_fhir_type = payload
        .get("resourceType")
        .and_then(|v| v.as_str())
        .is_some();

    if has_fhir_type {
        if let Some(obj) = payload.as_object_mut() {
            obj.entry("id".to_string())
                .or_insert_with(|| serde_json::Value::String(entry.resource_id.clone()));
            obj.insert(
                "meta".to_string(),
                serde_json::json!({
                    "versionId": entry.lamport_clock.to_string(),
                    "source": entry.site_uid,
                    "tag": [
                        { "system": "https://zarishhealth.org/domain", "code": entry.domain },
                        { "system": "https://zarishhealth.org/queue", "code": entry.id }
                    ]
                }),
            );
        }
        return payload;
    }

    // Wrap ERP / NGO / Platform records in an HL7 FHIR R5 `Basic` resource envelope
    serde_json::json!({
        "resourceType": "Basic",
        "id": entry.resource_id,
        "meta": {
            "versionId": entry.lamport_clock.to_string(),
            "source": entry.site_uid,
            "tag": [
                { "system": "https://zarishhealth.org/domain", "code": entry.domain },
                { "system": "https://zarishhealth.org/queue", "code": entry.id }
            ]
        },
        "code": {
            "coding": [{
                "system": "https://zarishhealth.org/resource-type",
                "code": entry.resource_type,
                "display": format!("{}::{}", entry.domain, entry.resource_type)
            }]
        },
        "extension": [{
            "url": "https://zarishhealth.org/StructureDefinition/domain-payload",
            "valueString": payload.to_string()
        }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Database, RegisterPatientInput};
    use crate::event_bus::EventBus;
    use std::path::PathBuf;

    async fn setup_sync_db(tag: &str) -> (Database, PathBuf) {
        let db_path = std::env::temp_dir().join(format!("zarish_sync_{tag}_{}.db", Uuid::new_v4()));
        let db = Database::connect_path(&db_path, EventBus::default())
            .await
            .expect("connect sync db");
        (db, db_path)
    }

    fn cleanup_sync_db(db_path: &PathBuf) {
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    }

    #[test]
    fn builds_valid_hl7_fhir_r5_transaction_bundle_for_mixed_domains() {
        let site = "ZH-BD-SITE-000104";
        let entries = vec![
            SyncQueueEntry {
                id: "q-001".to_string(),
                site_uid: site.to_string(),
                domain: "EHR".to_string(),
                resource_type: "Patient".to_string(),
                resource_id: "ZH-BD-PAT-000001".to_string(),
                operation: "CREATE".to_string(),
                lamport_clock: 1,
                payload_json: serde_json::json!({
                    "resourceType": "Patient",
                    "id": "ZH-BD-PAT-000001",
                    "gender": "female",
                    "birthDate": "1995-04-12"
                })
                .to_string(),
                status: "PENDING".to_string(),
                conflict_server_json: None,
                retry_count: 0,
                last_error: None,
                created_at: "2026-11-28T10:00:00Z".to_string(),
                synced_at: None,
            },
            SyncQueueEntry {
                id: "q-002".to_string(),
                site_uid: site.to_string(),
                domain: "ERP".to_string(),
                resource_type: "InventoryBatch".to_string(),
                resource_id: "ZH-BD-INV-000012".to_string(),
                operation: "UPDATE".to_string(),
                lamport_clock: 2,
                payload_json: serde_json::json!({
                    "item_code": "AMOX-500",
                    "quantity_on_hand": 180
                })
                .to_string(),
                status: "PENDING".to_string(),
                conflict_server_json: None,
                retry_count: 0,
                last_error: None,
                created_at: "2026-11-28T10:01:00Z".to_string(),
                synced_at: None,
            },
        ];

        let (bundle, queue_ids) =
            FhirSyncWorker::build_transaction_bundle(site, &entries).expect("build bundle");

        assert_eq!(queue_ids, vec!["q-001", "q-002"]);
        assert_eq!(bundle.resource_type, "Bundle");
        assert_eq!(bundle.bundle_type, "transaction");
        assert_eq!(bundle.meta.max_lamport_clock, 2);
        assert_eq!(bundle.entry.len(), 2);

        assert_eq!(bundle.entry[0].request.method, "POST");
        assert_eq!(bundle.entry[0].request.url, "Patient");
        assert_eq!(bundle.entry[0].resource["resourceType"], "Patient");

        assert_eq!(bundle.entry[1].request.method, "PUT");
        assert_eq!(bundle.entry[1].request.url, "Basic/ZH-BD-INV-000012");
        assert_eq!(
            bundle.entry[1].request.if_match.as_deref(),
            Some("W/\"lamport-2\"")
        );
        assert_eq!(bundle.entry[1].resource["resourceType"], "Basic");

        let serialized = serde_json::to_value(&bundle).expect("serialize bundle");
        assert_eq!(serialized["resourceType"], "Bundle");
        assert_eq!(serialized["type"], "transaction");
    }

    #[tokio::test]
    async fn preserves_409_conflict_both_local_and_server_payloads() {
        let (db, db_path) = setup_sync_db("conflict_409");
        let site = "ZH-BD-SITE-000104";

        let (pat_uid, _) = db
            .register_patient_atomic(RegisterPatientInput {
                country_code: "BD".to_string(),
                site_uid: site.to_string(),
                actor_uid: "ZH-BD-USER-000001".to_string(),
                national_or_camp_id: None,
                given_name: "Amina".to_string(),
                family_name: "Begum".to_string(),
                gender: "female".to_string(),
                birth_date: "1992-01-10".to_string(),
                phone: None,
                biometric_hash: None,
                fhir_json: serde_json::json!({
                    "resourceType": "Patient",
                    "gender": "female",
                    "birthDate": "1992-01-10"
                }),
            })
            .await
            .unwrap();

        let pending = SyncService::list_pending(&db, site, 10).await.unwrap();
        assert_eq!(pending.len(), 1);

        let conflict_resp = serde_json::json!({
            "conflicts": [{
                "queueId": pending[0].id,
                "resourceId": pat_uid.as_str(),
                "reason": "upstream birthDate mismatch",
                "serverResource": {
                    "resourceType": "Patient",
                    "id": pat_uid.as_str(),
                    "birthDate": "1991-01-10"
                }
            }]
        });

        let marked = FhirSyncWorker::record_http_409_conflicts(&db, site, &pending, &conflict_resp)
            .await
            .unwrap();
        assert_eq!(marked, 1);

        let conflicts = SyncService::list_conflicts(&db, site).await.unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].status, "CONFLICT");
        assert!(conflicts[0].payload_json.contains("1992-01-10"));
        assert!(conflicts[0]
            .conflict_server_json
            .as_deref()
            .unwrap()
            .contains("1991-01-10"));

        cleanup_sync_db(&db_path);
    }
}

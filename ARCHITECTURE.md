# Zarish Health Architecture Specification (`ARCHITECTURE.md`)

## 1. System Topology

Zarish Health operates as an **offline-first edge clinic node** that runs identically on low-spec clinic desktops (Linux, Windows, macOS) and rugged field tablets (Android, iOS) as a single compiled native binary:

```
┌──────────────────────────────────────────────────────────────────────────┐
│                 Tauri v2 Native Shell / WebView (CSP Locked)             │
│  ┌────────────────────────────────────────────────────────────────────┐  │
│  │  zh-mfe-shell + 30 ES Module MFEs (embedded via rust-embed)        │  │
│  │  • FormRenderer (25 bilingual JSON schemas, geo-cascade, GS1)      │  │
│  │  • Non-PHI OPFS SQLite-WASM Worker (ICD-11, SNOMED, LOINC cache)   │  │
│  │  • Volatile :memory: PHI Search Cache (wiped on logout/switch)     │  │
│  └──────────────────────────┬─────────────────────────────────────────┘  │
│                             │ Tauri IPC / Loopback Axum (127.0.0.1:8181) │
│  ┌──────────────────────────▼─────────────────────────────────────────┐  │
│  │  Rust Core (`zarishhealth_lib` — 34 Bounded Domain Contexts)       │  │
│  │  • Platform (10) • EHR/FHIR R5 (11) • ERP (8) • NGO/MEAL (5)       │  │
│  │  • Tokio EventBus (Closed-Loop: MedicationDispensed -> FEFO ERP)   │  │
│  │  • AtomicMutation (Lamport Clock + sync_event_queue + SHA-256 Log) │  │
│  └───────────┬───────────────────────────────────────┬────────────────┘  │
│              │                                       │                   │
│  ┌───────────▼──────────────────┐   ┌────────────────▼────────────────┐  │
│  │ SQLCipher AES-256 SQLite WAL │   │ Background Tokio Workers        │  │
│  │ (`zarish.db` + OS Keyring)   │   │ • FHIR R5 / BD-Core R4 / IPS    │  │
│  │ Append-only `audit_ledger`   │   │ • AES-256-GCM `.zhbak` Backup   │  │
│  └──────────────────────────────┘   └─────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────┘
```

## 2. Canonical Identifiers & Domain Isolation

- **Canonical UIDs**: Every domain aggregate uses `ZH-{CC}-{TYPE}-{NNNNNN}` (e.g., `ZH-BD-SITE-000104`, `ZH-BD-PAT-000001`, `ZH-BD-INV-000019`), generated deterministically or via monotonic site counters inside `AtomicMutation`.
- **Strict Bounded Contexts**: Tables are prefixed by domain (`ehr_*`, `erp_*`, `ngo_*`, `platform_*`). Cross-domain SQL foreign keys are prohibited; cross-domain choreography happens via `EventBus` (`tokio::sync::broadcast`) and canonical UID references.
- **Closed-Loop Pharmacy → Inventory Integration**: Dispensing a prescription in `zh_core::ehr::medication` publishes `DomainEvent::MedicationDispensed`. `InventoryService::spawn_medication_dispense_listener` consumes the event and performs atomic FEFO (First-Expired-First-Out) stock deduction strictly from non-quarantined batches (`is_quarantined = 0`).

## 3. Security & Data-at-Rest Architecture

1. **SQLCipher AES-256 Database Encryption**: `src-tauri/src/db/mod.rs` provisions a 256-bit hex master key via `ZARISH_DB_KEY_HEX` (headless/CI) or native OS keyring (`keyring-rs`), applies `PRAGMA key`, `PRAGMA cipher_compatibility = 4`, and `PRAGMA cipher_memory_security = ON`, and verifies database unlock fail-closed before running migrations.
2. **Non-PHI OPFS Isolation**: `src-ui/src/db-wasm/sqlite-worker.ts` opens two completely separate SQLite-WASM connections:
   - Persistent OPFS file (`/zarish-nonphi-reference.sqlite3`): stores **only** non-PHI reference dictionaries (`ICD-11`, `SNOMED CT GPS`, `LOINC`, bundled form configs).
   - Volatile `:memory:` database (`phiDb`): holds active-session patient/beneficiary search indexes for `< 15ms` offline lookup and is destroyed immediately via `clearPhiCache()` upon logout or user switch.
3. **Offline Authentication & Lockout**: Argon2id hashing, minimum 6-character secrets for field roles and 10-character secrets for admins, and 5-attempt exponential backoff lockout (`failed_login_attempts`, `locked_until`).
4. **11-Role RBAC/ABAC & Site Scope Enforcement**: `config/rbac-policies.seed.json` seeds least-privilege policies for 11 roles. Every HTTP and IPC route enforces `BearerSession`, pins `actor_uid` to `session.user_uid`, validates `enforce_site_scope`, and appends SHA-256 hash-chained `PHI_*` audit rows to `audit_ledger`.
5. **Portable Zero-Knowledge Disaster Recovery**: `src-tauri/src/workers/gdrive_backup.rs` exports a portable plaintext snapshot from the live SQLCipher connection (`sqlcipher_export`), bundles clinical attachments, compresses and encrypts client-side with `AES-256-GCM` + Argon2id KDF into `.zhbak`, and verifies SHA-256 integrity on restore.

## 4. Zero-Hardcoding Dynamic Hierarchy

Zarish Health separates **Organizational Scope** from **Geographic / Humanitarian Catchment**, linked declaratively via `config/deployment-profiles.json`:

- **Minimal Clinic Mode (`minimal-clinic-starter`)**: Operates with a single Organization → Site without requiring camp or deep sub-district trees.
- **CPI Bangladesh Mission Mode (`cpi-bangladesh-coxsbazar`)**: Models **Community Partners International (CPI)** across **Admin 0 (Country) → Admin 1 (Division) → Admin 2 (District) → Admin 3 (Upazila) → Admin 4 (Union) → Admin 5 (Ward/Village)** and conditionally extends into **Rohingya Camp → Block → Sub-Block** using the 10-column schema (`uuid, name, description, level_id, parent_level_id, child_level_id, path, url, mapping, reference`). Each `CAMP` node maps 1:1 via `site_equivalence_uid` to its operational Organization Site (`ZH-BD-SITE-*`).

## 5. Interoperability & Sync Architecture

- **Upstream FHIR R5 Sync**: `FhirSyncWorker` batches `PENDING` mutations from `sync_event_queue` into HL7 FHIR R5 Transaction Bundles (`resourceType: "Bundle"`, `type: "transaction"`). HTTP `409 Conflict` preserves both server and local versions in `CONFLICT` status for side-by-side clinical reconciliation in `zh-mfe-offline-sync`.
- **BD-Core R4 Bridge & HL7 IPS**: `project_to_bd_core_r4_patient` projects FHIR R5 patients into Bangladesh DGHS BD-Core R4 payloads (NID/BRN/FCN identifiers), and `build_ips_summary_bundle` builds portable HL7 International Patient Summary (`type: "document"`) bundles for cross-clinic referrals.

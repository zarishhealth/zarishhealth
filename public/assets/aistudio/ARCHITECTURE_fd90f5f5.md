# BLUEPRINT.md: The Zarish Health Ecosystem Architecture

## 1. Executive Summary & Vision
**Zarish Health** is a sovereign, open-source Digital Public Infrastructure (DPI) uniting Electronic Health Records (EHR), Humanitarian ERP, and NGO Field Operations. Inspired by the modularity, micro-frontend (Lego-brick) architecture, and configuration-first philosophy of **OpenMRS 3 (O3)**, Zarish Health eliminates monolithic bottlenecks, heavy server rooms, and virtualization layers (Docker/Kubernetes).

Zarish Health is engineered as a **single-binary, local-first, native desktop and mobile ecosystem**. Built on standard web technologies (**HTML5, CSS3, JavaScript/TypeScript**) bundled via Vite and wrapped in a native **Tauri v2 + Rust** engine, it executes 100% offline on low-spec field hardware while synchronizing across facilities via standardized **HL7 FHIR R5** transaction bundles and zero-knowledge encrypted Google Drive backups.

---

## 2. Core Architectural Principles

1. **Zero External Runtime Dependencies:** No Docker daemons, JVMs, or local Node.js runtimes required on deployment machines. Execution occurs via direct, compiled native machine code and platform-native WebViews.
2. **Modular Monolith Backend (34 Bounded Rust Crates/Modules):** Instead of network-bound microservices, all 34 bounded domain contexts (Core Platform, EHR, Humanitarian ERP, NGO/MEAL) compile into a single, memory-safe Rust binary communicating via ultra-fast in-memory event channels.
3. **Lego-Brick Micro-Frontends (30 Plug-and-Play MFEs):** Independent ES Modules (`zh-mfe-*`) loaded dynamically at runtime inside `zh-mfe-shell` via `importmap.json`, tailored by facility role without recompiling the core binary.
4. **Configuration-First Engine:** Clinical forms, NGO assessments, ERP workflows, validation rules, and branding are declared entirely via **JSON Schemas**.
5. **5-Tier Canonical Multi-Tenancy:** Scopes all data and permissions across `Organization > Country Mission Office > Project Office > Department > Site`.
6. **Local-First Dual-SQLite Persistence:** Instant microsecond queries in the WebView via **SQLite-WASM + OPFS**, backed by an authoritative, ACID-compliant `zarish.db` file managed by Rust in WAL mode.

---

## 3. High-Level System Topology

```
+-----------------------------------------------------------------------------------+
|               ZARISH HEALTH NATIVE SHELL (Tauri v2: Desktop & Mobile)             |
|        [Linux: .deb/.AppImage] [Windows: .msi] [macOS: .dmg] [Android/iOS]        |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  |         Modular Frontend App Shell (`zh-mfe-shell`: HTML/CSS/JS/TS)         |  |
|  |  +---------------------+  +---------------------+  +---------------------+  |  |
|  |  | 12 EHR MFEs         |  | 7 ERP MFEs          |  | 4 NGO & 7 Platform  |  |  |
|  |  | (`zh-mfe-patient-*`)|  | (`zh-mfe-erp-*`)    |  | (`zh-mfe-ngo-*`)    |  |  |
|  |  +---------------------+  +---------------------+  +---------------------+  |  |
|  |                                     |                                       |  |
|  |           [JSON Schema Form Engine] + [SQLite-WASM + OPFS Cache]            |  |
|  +-------------------------------------+---------------------------------------+  |
|                                        | Tauri IPC & Loopback (127.0.0.1:8181)    |
|                                        v                                         |
|  +-----------------------------------------------------------------------------+  |
|  |                Embedded Rust Core Engine (Axum + Tokio)                     |  |
|  |                                                                             |  |
|  |  +---------------------------------+   +---------------------------------+  |  |
|  |  | 34 Bounded Domain Modules       |   | Tokio Background Sync & Backup  |  |  |
|  |  | - 10 Core Platform Modules      |   | - FHIR R5 Bundle Worker         |  |  |
|  |  | - 11 EHR Clinical (FHIR R5)     |   | - Encrypted Google Drive Agent  |  |  |
|  |  | - 8 ERP & Supply Chain          |   | - Conflict Reconciliation Queue |  |  |
|  |  | - 5 NGO Beneficiary & MEAL      |   |                                 |  |  |
|  |  +----------------+----------------+   +----------------+----------------+  |  |
|  +-------------------|-------------------------------------|-------------------+  |
|                      v                                     v                      |
|  +-----------------------------------+   +-------------------------------------+  |
|  | Authoritative Local DB:           |   | Network & Cloud Transport           |  |
|  | `zarish.db` (SQLite + WAL Mode)   |   | (Reqwest HTTPS / TLS 1.3)           |  |
|  +-----------------------------------+   +------------------+------------------+  |
+-------------------------------------------------------------|---------------------+
                                                              |
                              +-------------------------------+-------------------------------+
                              | (FHIR R5 Transaction Bundles)                                 | (AES-256 Encrypted Snapshots)
                              v                                                               v
             +---------------------------------+                             +---------------------------------+
             | Upstream Central FHIR R5 Server |                             | Google Drive Cloud Storage      |
             | (Project / Country Hub)         |                             | (Zero-Knowledge Disaster Backup)|
             +---------------------------------+                             +---------------------------------+
```

---

## 4. Layer Breakdown & Cross-Domain Integration

### 4.1. Native Desktop & Mobile Shell (Tauri v2)
* **Runtime Engine:** Rust wrapper leveraging platform-native WebViews (WebKit on Linux/macOS/iOS, WebView2 on Windows, Android System WebView).
* **Resource Profile:** `< 40MB` RAM at idle; `< 35MB` installer size across desktop and mobile targets.
* **Hardware Bridges:** Native Rust IPC plugins for USB barcode scanners (lab specimens & pharmacy stock), biometric fingerprint readers, and OS secure credential storage (`keyring-rs`).

### 4.2. Presentation Layer (30 Modular Micro-Frontends)
* **Web Standards Stack:** Semantic HTML5, modular CSS3, and TypeScript bundled at build time with **Vite** into static ES Modules (ESM).
* **Runtime Composition (`zh-mfe-shell`):** Reads `config/importmap.json` and active user RBAC claims to mount only relevant modules (e.g., loading Clinical MFEs for doctors, Inventory/Procurement MFEs for pharmacists/logisticians, and Outreach/MEAL MFEs for field officers).
* **Cross-Domain Workflows:**
  * *Prescription-to-Stock:* Submitting a prescription in `zh-mfe-pharmacy-dispense` triggers `zh_core::ehr::medication`, which emits an internal event to `zh_core::erp::inventory` to deduct FEFO stock batches automatically.
  * *Grant-to-Procurement:* Raising a purchase request in `zh-mfe-erp-procurement` validates available restricted funds against `zh_core::erp::grant` and `zh_core::erp::finance` offline.

### 4.3. Embedded Rust Core Engine (34 Bounded Modules)
* **Concurrency & Routing:** `tokio` async runtime powering an internal `axum` router (`127.0.0.1:8181`) and direct Tauri IPC commands.
* **Internal Event Bus:** `tokio::sync::broadcast` channels decouple domain modules (e.g., `EncounterCompleted`, `StockDispensed`, `BeneficiaryEnrolled`) without network serialization overhead.
* **Canonical UID Linking:** Cross-domain links rely strictly on immutable string UIDs (`ZH-{CC}-{TYPE}-{NNNNNN}`) rather than rigid SQL foreign keys, ensuring partial or out-of-order sync bundles never fail database constraints.

### 4.4. Dual-Tier Local Persistence (`SQLite-WASM` + `zarish.db`)
1. **WebView Tier (`SQLite-WASM` + OPFS):** Caches terminology sets (ICD-10, LOINC, SNOMED), patient search indexes, and active form drafts in Origin Private File System for zero-latency UI responsiveness.
2. **Authoritative Storage Tier (`zarish.db`):** Managed by Rust (`sqlx` / `rusqlite`) with Write-Ahead Logging (WAL) and optional SQLCipher AES-256 encryption at rest.

---

## 5. Offline Synchronization & Google Drive Backup Architecture

### 5.1. Append-Only Local Transaction Ledger
Every create, update, or delete across EHR, ERP, or NGO modules writes atomically to `zarish.db` and appends a mutation record to `sync_event_queue`:

```sql
CREATE TABLE sync_event_queue (
    id TEXT PRIMARY KEY,
    site_uid TEXT NOT NULL,
    domain TEXT NOT NULL,        -- 'EHR', 'ERP', 'NGO', 'PLATFORM'
    resource_type TEXT NOT NULL, -- e.g., 'Patient', 'Observation', 'StockMove'
    resource_id TEXT NOT NULL,
    operation TEXT NOT NULL,     -- 'CREATE', 'UPDATE', 'DELETE'
    lamport_clock INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL,        -- 'PENDING', 'SYNCED', 'CONFLICT', 'FAILED'
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    synced_at TIMESTAMP NULL
);
```

### 5.2. Background Tokio Sync & Backup Workers
* **FHIR R5 Sync Worker:** Periodically pings the upstream Project/Country hub. When online, batches pending records into standardized **HL7 FHIR R5 Transaction Bundles** (`/Bundle`) and posts via TLS 1.3. Conflicts (HTTP 409) are preserved in full and surfaced in `zh-mfe-offline-sync` for human reconciliation.
* **Zero-Knowledge Google Drive Agent:** Compresses `zarish.db` snapshots and binary clinical attachments (X-rays, PDFs), encrypts them client-side with **AES-256-GCM** using a site master key, and uploads them via OAuth2 to Google Drive for off-site disaster recovery and JSON form distribution.

---

## 6. Repository Structure

```text
zarishhealth/
├── .github/
│   └── workflows/
│       └── build-release.yml       # Cross-platform builds (.deb, .AppImage, .msi, .dmg, .apk, .ipa)
├── src-tauri/                      # Rust Core Engine & Tauri v2 Shell
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs                 # Application bootstrap & IPC registration
│       ├── api/                    # Embedded Axum loopback server & Tauri commands
│       ├── db/                     # SQLite migrations, WAL setup & sync_event_queue
│       ├── event_bus/              # In-memory Tokio broadcast channels
│       ├── domains/                # 34 Bounded Domain Modules
│       │   ├── platform/           # 10 Core Platform & Governance modules
│       │   ├── ehr/                # 11 HL7 FHIR R5 Clinical modules
│       │   ├── erp/                # 8 Humanitarian ERP & Supply Chain modules
│       │   └── ngo/                # 5 NGO Beneficiary, Outreach & MEAL modules
│       └── workers/                # Background Tokio FHIR sync & Google Drive backup agents
├── src-ui/                         # Web Standards Frontend Workspace (HTML/CSS/JS/TS)
│   ├── package.json
│   ├── vite.config.ts              # ESM bundler for 30 independent MFEs
│   ├── index.html
│   └── src/
│       ├── shell/                  # `zh-mfe-shell` host, routing & context switcher
│       ├── db-wasm/                # SQLite-WASM + OPFS local query engine
│       ├── styles/                 # High-contrast point-of-care CSS design tokens
│       └── mfes/                   # 30 Plug-and-Play Micro-Frontends
│           ├── platform/           # 7 Platform & Admin MFEs
│           ├── ehr/                # 12 Clinical & Patient Chart MFEs
│           ├── erp/                # 7 Inventory, Procurement, Finance & HR MFEs
│           └── ngo/                # 4 Beneficiary, Outreach & MEAL MFEs
├── config/
│   ├── importmap.json              # Runtime MFE registry & role-based activation rules
│   ├── hierarchy.seed.json         # Default Org > Country > Project > Dept > Site template
│   └── forms/                      # JSON Schemas for EHR, ERP & NGO assessments
├── ARCHITECTURE.md
├── BLUEPRINT.md
├── DOMAIN_CATALOG.md
├── PRD.md
├── TECH_STACK.md
└── README.md
```
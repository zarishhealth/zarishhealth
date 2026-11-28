# ARCHITECTURE.md: The Zarish Health Ecosystem

## 1. Architectural Vision
**Zarish Health** is an enterprise-grade, sovereign, open-source Digital Public Infrastructure (DPI) uniting Electronic Health Records (EHR), Humanitarian ERP, and NGO Field Operations. Inspired by the OpenMRS 3 (O3) Lego-brick micro-frontend pattern and configuration-first philosophy, Zarish Health eliminates heavy server virtualization (Docker/Kubernetes) and legacy runtimes.

It operates as a **single-binary, local-first, native desktop and mobile ecosystem** that runs completely offline on low-spec hardware while ensuring eventual consistency via background **HL7 FHIR R5** synchronization threads and zero-knowledge encrypted cloud backups.

---

## 2. Organizational Hierarchy & Multi-Tenancy Model
Zarish Health models global humanitarian and public health operations through a strict 5-tier canonical hierarchy:

```
Organization (Top-Level Legal Entity)
 └── Country Mission Office (Regional Governance & Localization)
      └── Project Office (Grant-Funded Operational Hub)
           └── Department (Health, Logistics, Finance, HR, MEAL)
                └── Site (Clinic, Health Post, Warehouse, Mobile Outreach Unit — Offline Sync Scope)
```

* **Canonical UID Standard:** `ZH-{CC}-{ENTITY}-{NNNNNN}` (e.g., `ZH-BD-SITE-000104`).
* **Local Tenancy Isolation:** Each field device (`Site`) maintains its own isolated, encrypted `zarish.db` SQLite instance scoped by `organization_id`, `country_id`, `project_id`, and `site_id` claims.
* **Cross-Domain Decoupling:** Services and modules reference entities across bounded contexts strictly via canonical UID strings rather than rigid cross-database foreign keys, preserving offline autonomy.

---

## 3. High-Level System Topology

```
+-----------------------------------------------------------------------------------+
|               ZARISH HEALTH NATIVE SHELL (Tauri v2: Desktop & Mobile)             |
|        [Linux: .deb/.AppImage] [Windows: .msi] [macOS: .dmg] [Android/iOS]        |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  |         Modular Frontend App Shell (HTML / CSS / JS / TS via Vite)          |  |
|  |  +---------------------+  +---------------------+  +---------------------+  |  |
|  |  | EHR Micro-Frontends |  | ERP Micro-Frontends |  | NGO/MEAL Plugins    |  |  |
|  |  | (`zh-mfe-*`)        |  | (`zh-mfe-erp-*`)    |  | (`zh-mfe-ngo-*`)    |  |  |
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
|  |  | Bounded Domain Modules (Rust)   |   | Tokio Background Sync & Backup  |  |  |
|  |  | - Core Platform & Identity      |   | - FHIR R5 Bundle Worker         |  |  |
|  |  | - EHR Clinical & FHIR R5 Engine |   | - Encrypted Google Drive Agent  |  |  |
|  |  | - ERP, Inventory & Finance      |   | - Conflict Reconciliation Queue |  |  |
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

## 4. Core Architectural Layers

### 4.1. Presentation Layer (Web Standards Micro-Frontends)
* **Technology:** Vanilla TypeScript/JavaScript, Semantic HTML5, and modular CSS bundled at build time via **Vite**.
* **App Shell (`zh-shell`):** Lightweight coordinator managing routing, active organizational context (`Org > Country > Project > Site`), offline status indicators, and runtime ES Module (ESM) loading via `importmap.json`.
* **Configuration-First Engine:** All clinical encounters, NGO assessments, and ERP workflows render dynamically from **JSON Schemas** without code recompilation.
* **Zero Runtime Overhead:** Compiled static assets are embedded directly inside the Rust binary (`rust-embed`), requiring **zero Node.js** on deployment machines.

### 4.2. Hybrid Native Wrapper (Tauri v2)
* **Desktop & Mobile Unified:** Compiles the exact same frontend and Rust core into native desktop installers (`.deb`, `.AppImage`, `.msi`, `.dmg`) and native mobile packages (`.apk`, `.ipa`).
* **Footprint:** `< 40MB` RAM usage at idle; `< 30MB` installer size.
* **Native Device Integration:** Direct OS access to USB barcode scanners, biometric fingerprint readers, local filesystem exports, and OS-level secure keyrings (`keyring-rs`).

### 4.3. Embedded Rust Core Engine (Bounded Domain Modules)
Instead of deploying 60+ separate network-bound microservices over Docker/Kubernetes, Zarish Health compiles all domain bounded contexts as **modular Rust crates/modules** inside a single, ultra-fast, memory-safe binary:
* **Async Runtime:** `tokio` handling concurrent local API requests (`axum` on `127.0.0.1:8181`) and Tauri IPC commands.
* **Domain Isolation:** Strictly separated Rust modules for Core Platform, EHR Clinical (FHIR R5), ERP Operations, and NGO Field Services communicating via internal in-memory event channels (`tokio::sync::broadcast`).

### 4.4. Dual-Tier Local-First Persistence (SQLite)
1. **Browser/WebView Tier (SQLite-WASM + OPFS):** Provides microsecond patient lookups, vocabulary searches (ICD-10, LOINC, SNOMED), and draft form caching directly inside the WebView.
2. **Authoritative Disk Tier (`zarish.db`):** Managed by Rust (`sqlx` / `rusqlite`) in Write-Ahead Logging (WAL) mode inside the OS secure data directory. Every write records an atomic mutation entry in `sync_event_queue`.

---

## 5. Offline Synchronization & Conflict Resolution

### 5.1. Edge-to-Hub Sync Topology
```
[Site A: Offline Laptop/Tablet] ──┐
                                  ├──(FHIR R5 Bundles)──► [Project / Country Hub]
[Site B: Outreach Mobile App]  ───┘
```
1. **Local Capture:** Staff register patients, dispense medications, or log stock movements completely offline. Changes commit to `zarish.db` with Lamport timestamps and site vector metadata.
2. **Background Heartbeat:** A non-blocking Tokio worker monitors network availability.
3. **FHIR R5 Bundling:** Pending clinical and operational records are packaged into standardized **FHIR R5 Transaction Bundles** (`/Bundle`) and pushed upstream via HTTPS.
4. **Conflict Resolution:**
   * *Telemetry & Vitals:* Deterministic timestamp ordering.
   * *Patient Identity & Clinical Notes:* Preserves both revisions and flags conflicts in the `zh-mfe-offline-sync` UI for manual clinical reconciliation.

### 5.2. Google Drive Encrypted Backup & Config Ecosystem
* **Zero-Knowledge Disaster Recovery:** A dedicated Rust worker compresses `zarish.db` and unstructured clinical attachments (X-rays, PDFs), encrypts them client-side using **AES-256-GCM** with a site passphrase, and uploads them via OAuth2 to Google Drive.
* **Configuration Distribution:** Regional coordinators can publish updated JSON form schemas and `importmap.json` manifests to a shared Google Drive folder for automatic pull-down by field units.

---

## 6. Security, Privacy & Compliance
* **Local Authentication & RBAC/ABAC:** Offline-capable JWT/session validation stored in OS native keyrings; permissions scoped strictly by `Organization > Country > Project > Site`.
* **Encryption Everywhere:** SQLCipher / AES-256 encryption at rest for local SQLite databases and cloud backups; TLS 1.3 for all upstream FHIR sync traffic.
* **Immutable Audit Ledger:** Append-only cryptographic audit table (`audit_ledger`) recording every PHI read, write, export, and sync event for HIPAA and GDPR compliance.
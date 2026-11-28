# Zarish Health Ecosystem

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Standard: HL7 FHIR R5](https://img.shields.io/badge/Standard-HL7%20FHIR%20R5-firebrick)](ARCHITECTURE.md)
[![Architecture: Local-First](https://img.shields.io/badge/Architecture-Local--First%20%7C%20Offline--First-orange)](BLUEPRINT.md)
[![Stack: Rust + Tauri v2](https://img.shields.io/badge/Core-Rust%20%2B%20Tauri%20v2-black)](TECH_STACK.md)
[![Platforms: Desktop & Mobile](https://img.shields.io/badge/Platforms-Linux%20%7C%20Windows%20%7C%20macOS%20%7C%20Android%20%7C%20iOS-brightgreen)](#packaging--cross-platform-distribution)

**Zarish Health** is a sovereign, open-source Digital Public Infrastructure (DPI) platform uniting **Electronic Health Records (EHR)**, **Humanitarian ERP**, and **NGO Field Operations** inside a single, ultra-lightweight native application.

Inspired by the Lego-brick micro-frontend modularity and configuration-first philosophy of **OpenMRS 3 (O3)**, Zarish Health eliminates heavy server rooms, container virtualization (Docker/Kubernetes), and legacy runtime dependencies. Built on **Rust, Tauri v2, Web Standards (HTML5/CSS3/JS/TS), and Dual-Tier SQLite (`SQLite-WASM` + `zarish.db`)**, it installs via double-click (or mobile `.apk`/`.ipa` sideload), runs 100% offline on low-spec hardware, and synchronizes across facilities via **HL7 FHIR R5** transaction bundles and zero-knowledge encrypted Google Drive backups.

---

## Table of Contents
1. [Core Capabilities & Value Proposition](#core-capabilities--value-proposition)
2. [Organizational Hierarchy & Multi-Tenancy](#organizational-hierarchy--multi-tenancy)
3. [System Architecture at a Glance](#system-architecture-at-a-glance)
4. [Ecosystem Modules (34 Bounded Services & 30 MFEs)](#ecosystem-modules-34-bounded-services--30-mfes)
5. [Technology Stack](#technology-stack)
6. [Monorepo Directory Structure](#monorepo-directory-structure)
7. [Developer Quickstart](#developer-quickstart)
8. [Packaging & Cross-Platform Distribution](#packaging--cross-platform-distribution)
9. [Configuration-First Extensibility](#configuration-first-extensibility)
10. [Security, Privacy & Compliance](#security-privacy--compliance)
11. [Documentation Suite](#documentation-suite)
12. [Contributing & License](#contributing--license)

---

## Core Capabilities & Value Proposition

* **Zero External Runtime Dependencies:** No Docker daemons, Kubernetes clusters, JVMs, or local Node.js servers required on field machines. Everything compiles to native machine code (`< 40MB` RAM at idle, `< 35MB` installer size).
* **Unified EHR + ERP + NGO Platform:** Bridges clinical care (`Patient`, `Encounter`, `Observation`, `Pharmacy`, `Lab`) with humanitarian supply chains (`FEFO Inventory`, `Cold Chain`, `Grant-Validated Procurement`, `Fleet`) and community operations (`Beneficiary Registry`, `CHW Mobile Outreach`, `MEAL & SitReps`).
* **Lego-Brick Micro-Frontends (30 MFEs):** Independent ES Modules (`zh-mfe-*`) dynamically mounted inside `zh-mfe-shell` via `importmap.json` based on user role and facility type—without recompiling the binary.
* **Configuration-First JSON Form Engine:** Clinical SOAP notes, triage workflows, and household surveys render dynamically from external JSON Schemas.
* **Local-First Dual-SQLite Storage:** Microsecond patient and terminology searches (`ICD-10`, `LOINC`, `SNOMED`) powered by in-browser **SQLite-WASM + OPFS**, backed by an authoritative, ACID-compliant `zarish.db` file managed by Rust in WAL mode.
* **Non-Blocking FHIR R5 Sync & Encrypted Cloud Backup:** Background Tokio workers batch offline changes into standardized **HL7 FHIR R5 Transaction Bundles** (`/Bundle`) and push client-side **AES-256-GCM** encrypted snapshots to Google Drive when connectivity returns.

---

## Organizational Hierarchy & Multi-Tenancy

Zarish Health enforces a strict 5-tier canonical hierarchy across all clinical, logistical, and financial workflows:

```text
Organization (Top-Level Legal Entity)
 └── Country Mission Office (Regional Governance, Currency & Localization)
      └── Project Office (Grant-Funded Operational Hub)
           └── Department (Health, Logistics, Finance, HR, MEAL)
                └── Site (Clinic, Health Post, Warehouse, Outreach Unit — Offline Sync Scope)
```

* **Canonical UID Convention:** `ZH-{CC}-{ENTITY}-{NNNNNN}` (e.g., `ZH-BD-SITE-000104`, `ZH-BD-PAT-000842`).
* **Offline Autonomy:** Cross-domain links rely strictly on immutable UID strings rather than rigid cross-table SQL foreign keys, ensuring out-of-order offline sync bundles never fail local database constraints.

---

## System Architecture at a Glance

```text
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

## Ecosystem Modules (34 Bounded Services & 30 MFEs)

Rather than deploying dozens of network-bound microservices, Zarish Health compiles **34 bounded Rust domain modules** into a single native binary paired with **30 plug-and-play Micro-Frontends**:

| Domain Category | Bounded Rust Modules (`zh_core::*`) | Plug-and-Play Micro-Frontends (`zh-mfe-*`) | Key Capabilities |
| :--- | :--- | :--- | :--- |
| **Core Platform** | **10 Modules** (`auth`, `identity`, `hierarchy`, `rbac`, `reference`, `config`, `sync`, `backup`, `audit`, `files`) | **7 MFEs** (`shell`, `auth`, `hierarchy-manager`, `admin-console`, `form-builder`, `offline-sync`, `audit-viewer`) | 5-tier tenancy, offline PIN/biometrics, JSON form builder, conflict resolution UI, AES-256 Google Drive backup. |
| **EHR & Clinical (FHIR R5)** | **11 Modules** (`patient`, `visit`, `encounter`, `observation`, `condition`, `medication`, `immunization`, `lab`, `imaging`, `program`, `consent`) | **12 MFEs** (`patient-search`, `patient-registration`, `patient-chart`, `widget-vitals`, `widget-conditions`, `widget-medications`, `encounter-entry`, `lab-orders`, `lab-results`, `pharmacy-dispense`, `immunization`, `care-programs`, `queue-board`) | Fuzzy deduplication, SOAP charting, EPI vaccines, HIV/TB/MNCH/CMAM programs, closed-loop pharmacy & lab orders. |
| **Humanitarian ERP** | **8 Modules** (`inventory`, `warehouse`, `procurement`, `finance`, `grant`, `hr`, `fleet`, `asset`) | **7 MFEs** (`erp-inventory`, `erp-warehouse`, `erp-procurement`, `erp-finance`, `erp-grants`, `erp-hr`, `erp-fleet`) | FEFO drug expiry tracking, cold-chain logs, grant-checked POs, petty cash ledgers, ambulance & staff rosters. |
| **NGO & MEAL** | **5 Modules** (`beneficiary`, `outreach`, `assessment`, `meal`, `sitrep`) | **4 MFEs** (`ngo-beneficiary`, `ngo-outreach`, `ngo-assessments`, `ngo-meal`) | Household vulnerability scoring, CHW mobile outreach referrals, geo-tagged surveys, automated SitReps. |

> See [`DOMAIN_CATALOG.md`](DOMAIN_CATALOG.md) for the complete registry of services, FHIR R5 mappings, and UI widgets.

---

## Technology Stack

| Layer | Technology | Role |
| :--- | :--- | :--- |
| **Desktop & Mobile Shell** | **Tauri v2** | Native OS windowing, IPC bridge, hardware access (barcodes/biometrics), and native WebViews. |
| **Frontend Languages** | **HTML5, CSS3, TypeScript / JS** | Standards-based, high-contrast point-of-care UI components. |
| **Frontend Bundler** | **Vite v5** | Build-time ESM bundler for `zh-mfe-shell` and 30 dynamic MFEs *(zero Node.js at runtime)*. |
| **Client-Side Storage** | **SQLite-WASM + OPFS** | In-WebView WebAssembly SQLite engine for `< 15ms` local search across 50,000+ records. |
| **Embedded Backend Core** | **Rust (`Axum` + `Tokio`)** | Memory-safe async daemon (`127.0.0.1:8181` + IPC) and background sync/backup workers. |
| **Authoritative Database** | **SQLite (`zarish.db`)** | ACID-compliant embedded storage via `sqlx`/`rusqlite` with WAL mode & SQLCipher support. |
| **Interoperability** | **HL7 FHIR R5** | Native Rust structs (`Patient`, `Encounter`, `Observation`, `Bundle`) for health exchange. |

---

## Monorepo Directory Structure

```text
zarishhealth/
├── .github/
│   └── workflows/
│       └── build-release.yml       # Automated builds (.deb, .AppImage, .msi, .dmg, .apk, .ipa)
├── src-tauri/                      # Rust Core Engine & Tauri v2 Native Shell
│   ├── Cargo.toml                  # Rust dependencies (tokio, axum, sqlx, aes-gcm, tauri)
│   ├── tauri.conf.json             # Desktop & mobile shell permissions & bundle config
│   └── src/
│       ├── main.rs                 # Application entrypoint & IPC registration
│       ├── api/                    # Embedded Axum loopback API & Tauri IPC handlers
│       ├── db/                     # SQLite migrations, WAL config & sync_event_queue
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
│       ├── shell/                  # `zh-mfe-shell` host, routing & hierarchy context switcher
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
├── ARCHITECTURE.md                 # High-level topology & multi-tenancy architecture
├── BLUEPRINT.md                    # Complete engineering blueprint & database schemas
├── DOMAIN_CATALOG.md               # Canonical registry of 34 modules & 30 MFEs
├── PRD.md                          # Product Requirement Document & acceptance criteria
├── TECH_STACK.md                   # Detailed technology specification & rationale
└── README.md                       # Monorepo documentation & quickstart guide
```

---

## Developer Quickstart

### Prerequisites (Build Machine Only)
> **Note:** End-user devices require **zero** developer tools. Node.js and Rust are only needed on the build machine.
* **Rust Toolchain (`1.78+`):** Install via [rustup.rs](https://rustup.rs/)
* **Node.js (`18+`):** Required at build time for Vite TypeScript/ESM bundling
* **Tauri v2 System Dependencies:** Platform-specific WebView/build libraries ([Tauri Prerequisites Guide](https://v2.tauri.app/start/prerequisites/))

### 1. Clone & Install Frontend Build Dependencies
```bash
git clone https://github.com/zarishhealth/zarishhealth.git
cd zarishhealth/src-ui
npm install
cd ..
```

### 2. Run in Live Development Mode
Launches the Vite ESM dev server alongside the native Rust core and Tauri desktop window:
```bash
cargo tauri dev
```

### 3. Run Backend & Domain Unit Tests
```bash
cd src-tauri
cargo test
```

---

## Packaging & Cross-Platform Distribution

Compile self-contained, zero-dependency native installers directly from the monorepo without Docker:

### Desktop Targets
```bash
cargo tauri build
```
Artifacts are generated in `src-tauri/target/release/bundle/`:
* **Linux (Ubuntu/Debian/Fedora):** `.deb`, `.AppImage`, and `.flatpak`
* **Windows (10/11):** `.msi` installer wizard and standalone `.exe`
* **macOS (Apple Silicon & Intel):** Universal `.dmg` drag-and-drop installer

### Mobile Targets (Android & iOS)
```bash
# Android (.apk for field sideloading & .aab for Play Store)
cargo tauri android init
cargo tauri android build

# iOS / iPadOS (.ipa for MDM or App Store)
cargo tauri ios init
cargo tauri ios build
```

---

## Configuration-First Extensibility

Implementers can customize workflows at the Country, Project, or Site level without modifying Rust or TypeScript source code:

1. **Toggle Modules (`config/importmap.json`):** Enable or disable specific MFEs (e.g., activating `zh-mfe-care-programs` for a TB/HIV clinic or `zh-mfe-erp-warehouse` for a central medical store).
2. **Custom Clinical & Survey Forms (`config/forms/*.json`):** Define skip logic, validation ranges, terminology bindings (`LOINC`/`ICD-10`), and multi-language translations using standard JSON Schema.
3. **Seed Organizational Hierarchy (`config/hierarchy.seed.json`):** Pre-provision offline field laptops with their assigned `Organization > Country > Project > Department > Site` UIDs prior to deployment.

---

## Security, Privacy & Compliance

* **Encryption at Rest:** Local `zarish.db` supports SQLCipher AES-256 encryption; Google Drive backups are compressed and encrypted client-side using **AES-256-GCM** before leaving the device.
* **Encryption in Transit:** All upstream FHIR R5 synchronization traffic enforces **TLS 1.3** via `rustls`.
* **OS Keyring Integration:** Offline PIN hashes, session tokens, and OAuth2 refresh keys are stored in the native OS credential vault (`keyring-rs`).
* **Immutable Audit Trail:** Every PHI access, clinical edit, stock adjustment, and sync event is recorded in an append-only cryptographic `audit_ledger` aligned with **HIPAA** and **GDPR** technical safeguards.

---

## Documentation Suite

| Document | Description |
| :--- | :--- |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 5-tier organizational hierarchy, system topology, offline sync model, and security layers. |
| [`BLUEPRINT.md`](BLUEPRINT.md) | Detailed engineering blueprint, `sync_event_queue` SQL schema, and repository layout. |
| [`DOMAIN_CATALOG.md`](DOMAIN_CATALOG.md) | Canonical catalog of all 34 bounded Rust modules and 30 modular Micro-Frontends. |
| [`PRD.md`](PRD.md) | Product Requirement Document, humanitarian personas, functional specs, and NFR benchmarks. |
| [`TECH_STACK.md`](TECH_STACK.md) | Complete technology matrix, `Cargo.toml` dependencies, and eliminated legacy complexity. |

---

## Contributing & License

We welcome contributions from health informaticians, Rust engineers, frontend developers, and humanitarian field implementers.

1. Fork the repository and create a feature branch (`git checkout -b feat/zh-mfe-nutrition`).
2. Follow canonical naming conventions (`zh_core::<domain>::<module>` for Rust; `zh-mfe-<domain>-<feature>` for UI).
3. Ensure `cargo test` and frontend type checks pass before submitting a Pull Request.

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for full details.
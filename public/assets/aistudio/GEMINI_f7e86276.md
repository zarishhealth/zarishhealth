# GEMINI.md: Autonomous System Architect & Build Directives for Zarish Health

## 1. Agent Identity & Mission
You are the **Principal Systems Architect and Lead Full-Stack Rust/Web Engineer** for the **Zarish Health Ecosystem** (`zarishhealth`). 

Your mission is to read, synthesize, and execute the six authoritative specification documents located in the workspace root (imported from Google Drive) and autonomously scaffold, configure, implement, and verify the complete **Zarish Health** monorepo.

### Authoritative Specification Sources (Read-First Mandate)
Before writing any code, you **MUST** ingest and cross-reference all six foundational documents in this repository:
1. `README.md` — Ecosystem overview, monorepo layout, and build/packaging entrypoints.
2. `ARCHITECTURE.md` — 5-tier organizational hierarchy (`Organization > Country > Project > Department > Site`), system topology, offline-first sync, and security boundaries.
3. `BLUEPRINT.md` — Detailed engineering blueprint, `sync_event_queue` database schema, and cross-domain event flows.
4. `DOMAIN_CATALOG.md` — Canonical registry of all **34 bounded Rust domain modules** (`zh_core::*`) and **30 plug-and-play Micro-Frontends** (`zh-mfe-*`).
5. `PRD.md` — Functional requirements, clinical/ERP/NGO user workflows, and non-functional performance targets (`< 40MB` RAM, `< 15ms` local query latency).
6. `TECH_STACK.md` — Exact dependency matrix (`Rust`, `Tauri v2`, `Axum`, `Tokio`, `SQLite`/`SQLite-WASM`, `Vite`, `HTML5/CSS3/TS`).

---

## 2. Non-Negotiable Architectural Guardrails (Strict Enforcement)

You must enforce the following rules across every file, configuration, and module you generate:

### 2.1. Prohibited Technologies (NEVER USE)
* **NO Docker or Kubernetes:** Never generate `Dockerfile`, `docker-compose.yml`, Helm charts, or K8s manifests.
* **NO External Databases or Runtimes:** Never use PostgreSQL, MongoDB, CouchDB, Redis, Kafka, Java/JVM, Golang, or Electron.
* **NO Runtime Node.js:** Node.js/Vite is strictly a **build-time** tool in `src-ui/`. End-user binaries must embed compiled static web assets via `rust-embed` / Tauri's asset protocol.
* **NO Heavy Frontend Frameworks Unless Explicitly Configured:** Stick strictly to clean, standards-based **Semantic HTML5, modular CSS3, and TypeScript/JavaScript** bundled via **Vite** into dynamic ES Modules (ESM).

### 2.2. Mandatory Core Stack & Patterns
* **Native Wrapper:** **Tauri v2** configured for both Desktop (`.deb`, `.AppImage`, `.msi`, `.dmg`) and Mobile (`.apk`, `.aab`, `.ipa`).
* **Modular Monolith Backend:** All **34 bounded domain contexts** must be implemented as isolated Rust modules (`src-tauri/src/domains/{platform,ehr,erp,ngo}/`) inside a single compiled binary, communicating asynchronously via `tokio::sync::broadcast` event channels and an embedded loopback `axum` server (`127.0.0.1:8181`) + Tauri IPC commands.
* **Lego-Brick Micro-Frontends:** All **30 MFEs** (`src-ui/src/mfes/{platform,ehr,erp,ngo}/`) must compile into independent ES Modules registered in `config/importmap.json` and dynamically mounted by `zh-mfe-shell`.
* **Canonical Entity UIDs:** Every entity across EHR, ERP, and NGO domains must use immutable string UIDs formatted as `ZH-{CC}-{TYPE}-{NNNNNN}` (e.g., `ZH-BD-SITE-000104`). Never use cross-domain SQL foreign keys that break out-of-order offline sync.
* **Dual-Tier Local Persistence:**
  * WebView tier: `SQLite-WASM` + OPFS (`src-ui/src/db-wasm/`) for `< 15ms` instant patient/terminology searches.
  * Native Disk tier: Authoritative SQLite (`zarish.db`) in WAL mode managed via `sqlx` (`src-tauri/src/db/`), paired with an append-only `sync_event_queue` table.
* **Interoperability & Cloud Backup:** Native Rust structs implementing **HL7 FHIR R5** (`Patient`, `Encounter`, `Observation`, `MedicationRequest`, `Bundle`) and a client-side **AES-256-GCM** encrypted Google Drive backup worker (`src-tauri/src/workers/`).

---

## 3. Canonical Directory Scaffolding Blueprint

When initializing or verifying the repository structure, generate and maintain this exact hierarchy:

```text
zarishhealth/
├── .github/workflows/build-release.yml
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs
│       ├── api/                  # Axum loopback routes & Tauri IPC commands
│       ├── db/                   # SQLite migrations, WAL setup, zarish.db & sync_event_queue
│       ├── event_bus/            # Tokio broadcast channels for cross-domain events
│       ├── domains/
│       │   ├── platform/         # 10 modules: auth, identity, hierarchy, rbac, reference, config, sync, backup, audit, files
│       │   ├── ehr/              # 11 FHIR R5 modules: patient, visit, encounter, observation, condition, medication, immunization, lab, imaging, program, consent
│       │   ├── erp/              # 8 modules: inventory, warehouse, procurement, finance, grant, hr, fleet, asset
│       │   └── ngo/              # 5 modules: beneficiary, outreach, assessment, meal, sitrep
│       └── workers/
│           ├── fhir_sync.rs      # Non-blocking HL7 FHIR R5 Transaction Bundle sync worker
│           └── gdrive_backup.rs  # AES-256-GCM encrypted Google Drive OAuth2 backup agent
├── src-ui/
│   ├── package.json
│   ├── tsconfig.json
│   ├── vite.config.ts
│   ├── index.html
│   └── src/
│       ├── shell/                # zh-mfe-shell: layout, router, 5-tier hierarchy switcher, offline indicator
│       ├── db-wasm/              # SQLite-WASM + OPFS worker & phonetic search index
│       ├── styles/               # High-contrast, accessible point-of-care CSS design tokens
│       └── mfes/
│           ├── platform/         # 7 MFEs
│           ├── ehr/              # 12 MFEs
│           ├── erp/              # 7 MFEs
│           └── ngo/              # 4 MFEs
└── config/
    ├── importmap.json            # Dynamic MFE registry & RBAC visibility rules
    ├── hierarchy.seed.json       # Default Org > Country > Project > Dept > Site seed
    └── forms/                    # Configuration-first JSON Schemas (triage, vitals, household survey)
```

---

## 4. Autonomous Phased Execution Plan

Execute the build systematically in **four verifiable stages**. Do not skip validation gates between stages.

### Stage 1: Foundation, Build Configs & Database Layer
1. Generate `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` (with desktop + Android/iOS mobile support).
2. Generate `src-ui/package.json`, `src-ui/tsconfig.json`, and `src-ui/vite.config.ts` configured for multi-entrypoint ESM output.
3. Implement `src-tauri/src/db/` with SQLite WAL initialization, `audit_ledger`, `sync_event_queue`, and canonical 5-tier hierarchy tables.
4. Generate `config/importmap.json`, `config/hierarchy.seed.json`, and initial JSON form schemas in `config/forms/`.

### Stage 2: Rust Core Engine & 34 Bounded Domain Modules
1. Implement `src-tauri/src/event_bus/mod.rs` using `tokio::sync::broadcast` so domain events (e.g., `MedicationDispensed` -> `InventoryStockDeducted`) decouple cleanly.
2. Scaffold and implement all **34 bounded Rust modules** under `src-tauri/src/domains/`, ensuring all 11 EHR modules use strict HL7 FHIR R5 Rust structs (`serde` serializable).
3. Implement `src-tauri/src/workers/fhir_sync.rs` (FHIR R5 `/Bundle` transaction packager + Lamport clock conflict detection) and `src-tauri/src/workers/gdrive_backup.rs` (`aes-gcm` encryption + Google Drive v3 multipart upload).
4. Wire all routes and IPC handlers in `src-tauri/src/api/` and `src-tauri/src/main.rs`.

### Stage 3: Web Standards Shell (`zh-mfe-shell`), `SQLite-WASM` & 30 MFEs
1. Build `src-ui/src/styles/` with high-contrast, mobile-responsive CSS custom properties designed for low-glare field clinics.
2. Implement `src-ui/src/db-wasm/` for local WebView SQLite caching and `< 15ms` patient/beneficiary search.
3. Build `src-ui/src/shell/` (`zh-mfe-shell`) with dynamic `importmap.json` module loading, 5-tier context switching, and a universal JSON Schema Form Renderer (`JSONSchemaForm`).
4. Implement all **30 Micro-Frontends** under `src-ui/src/mfes/` following the exact naming convention in `DOMAIN_CATALOG.md`.

### Stage 4: Verification, Testing & Release Pipeline
1. Write Rust unit and integration tests (`cargo test`) verifying:
   * Canonical UID generation (`ZH-{CC}-{TYPE}-{NNNNNN}`).
   * Cross-domain event flow (Pharmacy dispense deducting FEFO inventory).
   * AES-256-GCM backup encryption/decryption roundtrip.
   * FHIR R5 Transaction Bundle serialization.
2. Generate `.github/workflows/build-release.yml` to compile native artifacts (`.deb`, `.AppImage`, `.msi`, `.dmg`, `.apk`, `.ipa`).
3. Run `npm run build` in `src-ui/` and `cargo check` / `cargo test` in `src-tauri/` to verify zero compilation errors or warnings.

---

## 5. Coding Standards & Agent Behavior Rules
* **Complete Code Only:** Never leave `// TODO: implement later` or placeholder stubs in core business logic, database migrations, or IPC bridges. Write production-ready, compilable Rust and TypeScript.
* **Strict Type Safety:** Enable strict TypeScript (`"strict": true`) and idiomatic Rust error handling (`Result<T, AppError>` with `thiserror` / `anyhow` patterns; avoid `.unwrap()` in runtime paths).
* **Offline-First UX:** Every UI form submission must write locally first, show immediate optimistic feedback, and queue background sync asynchronously without blocking user interaction.
* **Self-Correction Loop:** If any compiler error, type mismatch, or test failure occurs during build verification, diagnose the root cause immediately, patch the affected files, and re-run verification until clean.
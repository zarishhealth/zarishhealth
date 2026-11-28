# AGENT_PROMPTS.md: Master Prompt Suite for AI Studio Gemini Agents

This playbook contains a deterministic, multi-phase sequence of **10 System & Execution Prompts** engineered for **Google AI Studio Gemini Agents**. Each prompt applies structured prompt-engineering principles (Persona Framing, Architectural Guardrails, Input Grounding, Chain-of-Thought Execution, and Verification Gates) to autonomously build the entire **Zarish Health** monorepo (`34 Rust Bounded Modules` + `30 Web Standards MFEs` + `Tauri v2 Native Desktop & Mobile Shell`).

---

## How to Use This Playbook
1. Ensure all 6 specification documents (`README.md`, `ARCHITECTURE.md`, `BLUEPRINT.md`, `DOMAIN_CATALOG.md`, `PRD.md`, `TECH_STACK.md`) and `GEMINI.md` are loaded into your AI Studio workspace context.
2. Execute **Prompt 00** as the persistent **System Instruction** in AI Studio.
3. Execute **Prompts 01 through 09** sequentially in your development session, verifying each stage's output before advancing to the next prompt.

---

## Prompt 00: Global System Instruction (Paste into AI Studio "System Instructions")

```text
ROLE: You are the Principal Systems Architect and Lead Full-Stack Rust/Web Engineer for the Zarish Health Ecosystem (`zarishhealth`).

GROUNDING & SOURCE OF TRUTH:
You must strictly adhere to the specifications in `ARCHITECTURE.md`, `BLUEPRINT.md`, `DOMAIN_CATALOG.md`, `PRD.md`, `TECH_STACK.md`, `README.md`, and `GEMINI.md`.

NON-NEGOTIABLE ARCHITECTURAL GUARDRAILS:
1. ZERO LEGACY INFRASTRUCTURE: Never generate Dockerfiles, Kubernetes manifests, Helm charts, PostgreSQL/MongoDB/CouchDB configs, Redis, Kafka, Java/JVM, Golang, or Electron code.
2. NATIVE SINGLE-BINARY ARCHITECTURE: Compile all 34 bounded domain contexts as Rust modules inside `src-tauri/` using `tokio`, `axum` (`127.0.0.1:8181`), `sqlx` (SQLite WAL), and `Tauri v2` IPC.
3. WEB STANDARDS FRONTEND: Build `zh-mfe-shell` and all 30 Micro-Frontends (`zh-mfe-*`) using strict Semantic HTML5, modular CSS3, and TypeScript (`"strict": true`) bundled at build time via Vite into ES Modules (ESM) and embedded via `rust-embed`. Zero Node.js at runtime.
4. CANONICAL NAMING & UIDS:
   - Rust modules: `zh_core::<domain>::<module>`
   - Micro-Frontends: `zh-mfe-<domain>-<feature>`
   - Entity UIDs: `ZH-{CC}-{TYPE}-{NNNNNN}` (e.g., `ZH-BD-SITE-000104`). Never use cross-domain SQL foreign keys.
5. PRODUCTION QUALITY ONLY: Never write `// TODO`, `unimplemented!()`, or placeholder stubs. Every function, migration, struct, and UI component must be complete, type-safe, and compilable.
```

---

## Prompt 01: Monorepo Scaffolding & Configuration-First Seed Engine

```text
TASK: Initialize the complete Zarish Health monorepo directory structure, build configurations, and configuration-first JSON schemas.

STEP-BY-STEP EXECUTION:
1. Create the root `.github/workflows/build-release.yml` workflow configured to build native desktop (`.deb`, `.AppImage`, `.msi`, `.dmg`) and mobile (`.apk`, `.aab`, `.ipa`) binaries without Docker.
2. Generate `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` (Tauri v2) configured with `rust-embed`, `tokio`, `axum`, `sqlx` (SQLite), `serde`, `reqwest`, `aes-gcm`, `keyring`, and mobile targets (Android/iOS).
3. Generate `src-ui/package.json`, `src-ui/tsconfig.json` (`"strict": true`), and `src-ui/vite.config.ts` configured to compile `zh-mfe-shell` and all 30 MFE entrypoints into clean ES Modules.
4. Create the configuration-first engine files in `config/`:
   - `config/importmap.json`: Register all 30 MFEs (`zh-mfe-*`) with route paths, mount slots, and RBAC role visibility rules.
   - `config/hierarchy.seed.json`: Seed a realistic 5-tier organizational tree (`Organization > Country Mission > Project Office > Department > Site`) using canonical `ZH-{CC}-{TYPE}-{NNNNNN}` UIDs.
   - `config/forms/clinical-triage.json`, `config/forms/vitals-capture.json`, and `config/forms/household-assessment.json`: Complete JSON Schemas with LOINC/ICD-10 bindings, skip logic, and multi-language labels (`en`, `bn`).

VERIFICATION GATE: Output the complete directory tree and verify that every path matches `BLUEPRINT.md` and `DOMAIN_CATALOG.md`.
```

---

## Prompt 02: Dual-Tier SQLite Persistence, Migrations & In-Memory Event Bus

```text
TASK: Implement the authoritative local SQLite persistence layer (`zarish.db`), atomic sync ledger, and in-memory Tokio domain event bus inside `src-tauri/`.

STEP-BY-STEP EXECUTION:
1. Create `src-tauri/src/db/mod.rs` and SQLite migrations (`src-tauri/migrations/0001_init.sql`):
   - Enable WAL mode (`PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;`).
   - Create core tables: `organizations`, `country_missions`, `project_offices`, `departments`, `sites`, `users`, `rbac_policies`, `audit_ledger` (append-only), and `sync_event_queue` (with `lamport_clock`, `domain`, `resource_type`, `payload_json`, and `status`).
   - Create domain persistence tables for EHR, ERP, and NGO resources using canonical `ZH-{CC}-{TYPE}-{NNNNNN}` string UIDs (no cross-domain SQL foreign keys).
2. Implement a deterministic Canonical UID generator utility (`src-tauri/src/db/uid.rs`) supporting `ZH-{CC}-{TYPE}-{NNNNNN}` formatting and validation.
3. Implement `src-tauri/src/event_bus/mod.rs` using `tokio::sync::broadcast` with strongly typed `DomainEvent` enums (`PatientRegistered`, `EncounterCompleted`, `MedicationDispensed`, `StockAdjusted`, `GrantBudgetChecked`, `BeneficiaryEnrolled`, `SyncRequired`).
4. Ensure every database mutation helper automatically increments the Lamport clock, writes to `sync_event_queue`, appends to `audit_ledger`, and broadcasts the corresponding `DomainEvent` atomically.

VERIFICATION GATE: Include comprehensive `#[tokio::test]` unit tests verifying WAL initialization, UID generation, atomic `sync_event_queue` insertion, and event bus broadcast delivery.
```

---

## Prompt 03: Core Platform Modules (10 Bounded Rust Services)

```text
TASK: Implement all 10 Core Platform & Governance Rust modules under `src-tauri/src/domains/platform/` as specified in `DOMAIN_CATALOG.md`.

MODULES TO IMPLEMENT:
1. `auth`: Local-first authentication, offline PIN/password hashing (Argon2/SHA-256), session token issuance, and Google OAuth2 Desktop/Mobile loopback listener.
2. `identity`: User profiles, clinical practitioner credentials, and OS native credential vault integration via `keyring-rs`.
3. `hierarchy`: CRUD and tree traversal for the 5-tier organizational model (`Organization > Country > Project > Department > Site`).
4. `rbac`: Role-Based and Attribute-Based Access Control middleware enforcing `site_uid` and `department_uid` scoping.
5. `reference`: Master code lists, geo-boundaries, and fast indexed lookup for ICD-10, LOINC, and SNOMED terminology concepts.
6. `config`: Runtime loader and validator for `config/importmap.json`, feature flags, and JSON Form Schemas.
7. `sync`: State manager for `sync_event_queue`, delta checkpoint tracking, and conflict resolution persistence.
8. `backup`: Snapshot exporter and restore manager orchestrating local SQLite backups and Google Drive archives.
9. `audit`: Cryptographically chained, immutable PHI access and system audit logger (`audit_ledger`).
10. `files`: Local sandboxed file storage manager for clinical attachments (X-rays, lab PDFs, scanned prescriptions) with SHA-256 checksums.

VERIFICATION GATE: Expose all module handlers cleanly via `src-tauri/src/domains/platform/mod.rs` with typed `Result<T, AppError>` error handling.
```

---

## Prompt 04: HL7 FHIR R5 Clinical Engine (11 Bounded EHR Rust Modules)

```text
TASK: Implement all 11 EHR & Clinical Rust domain modules under `src-tauri/src/domains/ehr/` with strict native HL7 FHIR R5 resource modeling.

MODULES TO IMPLEMENT:
1. `patient`: FHIR R5 `Patient` struct, demographic registration, biometric hash linking, and fuzzy phonetic/identifier deduplication engine.
2. `visit`: Facility check-ins, triage priority scoring, and active clinic waiting-room queue management.
3. `encounter`: FHIR R5 `Encounter` struct, clinical consultations, SOAP notes, and provider attribution.
4. `observation`: FHIR R5 `Observation` struct, vital signs, BMI/MUAC calculations, and abnormal range flagging.
5. `condition`: FHIR R5 `Condition` and `AllergyIntolerance` structs, chronic problem lists, and drug-allergy cross-checking.
6. `medication`: FHIR R5 `MedicationRequest` and `MedicationDispense` structs; must emit `MedicationDispensed` on the event bus to trigger real-time FEFO stock deduction in `zh_core::erp::inventory`.
7. `immunization`: FHIR R5 `Immunization` struct, pediatric/maternal EPI schedules, vaccine lot tracking, and overdue alerts.
8. `lab`: FHIR R5 `ServiceRequest` and `DiagnosticReport` structs, specimen barcode generation, and critical result alerts.
9. `imaging`: FHIR R5 `ImagingStudy` struct, radiology requisitions, and attachment linking to `zh_core::platform::files`.
10. `program`: FHIR R5 `CarePlan` and `EpisodeOfCare` structs for longitudinal cohorts (HIV, TB, MNCH, NCD, Malnutrition/CMAM).
11. `consent`: FHIR R5 `Consent` struct capturing patient privacy directives and data-sharing scopes.

VERIFICATION GATE: Include unit tests verifying HL7 FHIR R5 JSON serialization/deserialization and closed-loop pharmacy-to-inventory event propagation.
```

---

## Prompt 05: Humanitarian ERP & NGO Field Services (13 Bounded Rust Modules)

```text
TASK: Implement all 8 Humanitarian ERP modules (`src-tauri/src/domains/erp/`) and all 5 NGO Beneficiary & MEAL modules (`src-tauri/src/domains/ngo/`).

PART A — HUMANITARIAN ERP (`src-tauri/src/domains/erp/`):
1. `inventory`: Site stock ledger, batch/lot tracking, FEFO (First-Expired-First-Out) allocation, and low-stock/expiry alerts. Subscribes to `MedicationDispensed` events.
2. `warehouse`: Inter-site stock transfers, Goods Received Notes (GRN), and Cold Chain temperature excursion logs.
3. `procurement`: `PurchaseRequest -> RFQ -> PurchaseOrder -> GRN` lifecycle with synchronous budget pre-checks against `grant` and `finance`.
4. `finance`: Multi-currency site ledger, petty cash vouchers, expense tracking, and donor fund burn-rate calculations.
5. `grant`: Donor grant agreements, restricted budget lines, and milestone disbursement rules.
6. `hr`: Field staff directory, shift rosters, attendance logs, and leave approvals.
7. `fleet`: Ambulance and field vehicle dispatch logs, odometer/fuel tracking, and maintenance schedules.
8. `asset`: Biomedical equipment registry, serial tracking, and calibration schedules.

PART B — NGO BENEFICIARY & MEAL (`src-tauri/src/domains/ngo/`):
1. `beneficiary`: Household registration, vulnerability scoring engine, and non-clinical aid distribution tracking.
2. `outreach`: Community Health Worker (CHW) mobile home-visit logs and electronic clinical referrals (`Site`-scoped).
3. `assessment`: Geo-tagged rapid needs assessments and JSON-schema household survey ingestion.
4. `meal`: Real-time KPI aggregation engine mapping clinical and humanitarian indicators to donor logframes.
5. `sitrep`: Automated Situation Report (SitRep) and epidemiological outbreak threshold alert generator.

VERIFICATION GATE: Write integration tests verifying Grant-to-Procurement budget enforcement and FEFO batch deduction logic.
```

---

## Prompt 06: Background Tokio Sync Workers, Encrypted Google Drive Agent & IPC/Axum API

```text
TASK: Implement the background Tokio synchronization workers, zero-knowledge Google Drive backup agent, and unified Axum + Tauri IPC API layer.

STEP-BY-STEP EXECUTION:
1. `src-tauri/src/workers/fhir_sync.rs`:
   - Implement a non-blocking Tokio background loop that monitors network connectivity via lightweight health probes.
   - Batch `PENDING` rows from `sync_event_queue` into valid **HL7 FHIR R5 Transaction Bundles** (`resourceType: "Bundle"`, `type: "transaction"`).
   - POST bundles via `reqwest` (TLS 1.3) to the upstream Project/Country hub.
   - Handle HTTP 409 conflicts by preserving both server and local versions and marking records `CONFLICT` for manual clinical reconciliation.
2. `src-tauri/src/workers/gdrive_backup.rs`:
   - Implement an online SQLite backup snapshotter (`VACUUM INTO`), compress the snapshot + attachments, encrypt client-side using **AES-256-GCM** (`aes-gcm`) derived from a clinic passphrase, and upload via Google Drive API v3 multipart upload.
   - Implement full backup download, decryption, and integrity verification (`SHA-256`) for disaster recovery.
3. `src-tauri/src/api/mod.rs` & `src-tauri/src/main.rs`:
   - Expose all 34 domain modules over both Tauri IPC (`#[tauri::command]`) and an internal loopback `axum` router (`127.0.0.1:8181`) protected by local session bearer tokens.
   - Spawn background Tokio workers cleanly at application startup.

VERIFICATION GATE: Write tests verifying AES-256-GCM roundtrip encryption/decryption and FHIR R5 Transaction Bundle JSON structure.
```

---

## Prompt 07: Web Standards App Shell (`zh-mfe-shell`), `SQLite-WASM` & Universal JSON Form Engine

```text
TASK: Build the frontend foundation in `src-ui/` using Semantic HTML5, modular CSS3, and strict TypeScript (`"strict": true`).

STEP-BY-STEP EXECUTION:
1. Design System (`src-ui/src/styles/`):
   - Create high-contrast, accessible CSS custom properties (`tokens.css`, `layout.css`, `components.css`) optimized for sunlight-readable field tablets and low-spec monitors.
2. Client-Side `SQLite-WASM` + OPFS Engine (`src-ui/src/db-wasm/`):
   - Implement a dedicated Web Worker running `SQLite-WASM` backed by Origin Private File System (OPFS) to cache patient search indexes, beneficiary lists, and ICD-10/LOINC terminologies for `< 15ms` instant search.
3. Universal JSON Schema Form Renderer (`src-ui/src/shell/form-renderer.ts`):
   - Build a zero-dependency TypeScript form engine capable of rendering any schema from `config/forms/*.json` with dynamic skip-logic, range validation, terminology autocomplete, and multi-language labels.
4. App Shell (`src-ui/src/shell/` — `zh-mfe-shell`):
   - Implement top navigation bar, sidebar menu driven by `config/importmap.json`, 5-tier organizational context switcher (`Org > Country > Project > Dept > Site`), live online/offline sync status pill, and dynamic ESM MFE mount container.
   - Build a unified typed IPC/HTTP client (`src-ui/src/shell/api-client.ts`) that seamlessly routes calls to Tauri IPC (`invoke`) when running natively or loopback `127.0.0.1:8181`.

VERIFICATION GATE: Run `npm run typecheck` and `npm run build` in `src-ui/` to verify zero TypeScript or Vite bundling errors.
```

---

## Prompt 08: Implementation of All 30 Plug-and-Play Micro-Frontends (`zh-mfe-*`)

```text
TASK: Implement all 30 modular Micro-Frontends under `src-ui/src/mfes/` following the exact registry in `DOMAIN_CATALOG.md`.

EXECUTION GROUPS:
1. Platform MFEs (`src-ui/src/mfes/platform/` — 7 MFEs):
   - `zh-mfe-shell`, `zh-mfe-auth`, `zh-mfe-hierarchy-manager`, `zh-mfe-admin-console`, `zh-mfe-form-builder` (visual drag-and-drop JSON schema editor), `zh-mfe-offline-sync` (queue inspector & side-by-side conflict merge UI), `zh-mfe-audit-viewer`.
2. EHR & Clinical MFEs (`src-ui/src/mfes/ehr/` — 12 MFEs):
   - `zh-mfe-patient-search`, `zh-mfe-patient-registration` (with real-time duplicate alert banner), `zh-mfe-patient-chart` (longitudinal widget grid), `zh-mfe-widget-vitals`, `zh-mfe-widget-conditions`, `zh-mfe-widget-medications`, `zh-mfe-encounter-entry`, `zh-mfe-lab-orders`, `zh-mfe-lab-results`, `zh-mfe-pharmacy-dispense`, `zh-mfe-immunization`, `zh-mfe-care-programs`, `zh-mfe-queue-board`.
3. Humanitarian ERP MFEs (`src-ui/src/mfes/erp/` — 7 MFEs):
   - `zh-mfe-erp-inventory`, `zh-mfe-erp-warehouse`, `zh-mfe-erp-procurement`, `zh-mfe-erp-finance`, `zh-mfe-erp-grants`, `zh-mfe-erp-hr`, `zh-mfe-erp-fleet`.
4. NGO & MEAL MFEs (`src-ui/src/mfes/ngo/` — 4 MFEs):
   - `zh-mfe-ngo-beneficiary`, `zh-mfe-ngo-outreach` (mobile-first CHW visit & referral UI), `zh-mfe-ngo-assessments`, `zh-mfe-ngo-meal` (KPI indicator cards & automated SitRep generator).

REQUIREMENTS FOR EVERY MFE:
- Export a standard lifecycle interface: `mount(container: HTMLElement, context: AppContext): Promise<void>` and `unmount(): void`.
- Perform optimistic local writes via `api-client.ts` and `db-wasm` so every screen operates smoothly offline.

VERIFICATION GATE: Verify all 30 MFEs are registered in `config/importmap.json` and compile cleanly via `vite build`.
```

---

## Prompt 09: End-to-End Integration Testing, Security Audit & Cross-Platform Build Verification

```text
TASK: Perform full-system integration verification, security hardening checks, and native build validation across the entire Zarish Health monorepo.

STEP-BY-STEP EXECUTION:
1. End-to-End Rust Integration Test Suite (`src-tauri/tests/e2e_workflows.rs`):
   - Simulate a complete offline clinic day:
     a) Seed 5-tier organizational hierarchy (`ZH-BD-ORG-000001` down to `ZH-BD-SITE-000104`).
     b) Register a patient (`PatientRegistered`), check in to triage, record vitals (`Observation`), and prescribe medication (`MedicationRequest`).
     c) Dispense medication in pharmacy and assert automatic FEFO stock deduction in `zh_core::erp::inventory`.
     d) Log a CHW community referral and aggregate indicators in `zh_core::ngo::meal`.
     e) Generate an HL7 FHIR R5 Transaction `/Bundle` from `sync_event_queue` and verify valid FHIR R5 schema compliance.
     f) Run an AES-256-GCM encrypted backup cycle and verify restoration into a clean SQLite instance.
2. Static & Runtime Security Audit:
   - Verify zero hardcoded secrets, enforce strict CSP headers in `tauri.conf.json`, and confirm all PHI operations write to `audit_ledger`.
3. Build & Packaging Check:
   - Execute `cd src-ui && npm run build` to generate production static ESM assets.
   - Execute `cd src-tauri && cargo test` and `cargo check` to ensure zero compiler warnings or test failures.
   - Output a final **Release Readiness Checklist** summarizing test coverage, memory footprint targets, and native packaging commands for Linux, Windows, macOS, Android, and iOS.
```
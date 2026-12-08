# Zarish Health Ecosystem (`zarishhealth`)

**Zarish Health** is an offline-first, single-binary **Clinical EHR**, **Humanitarian ERP**, and **NGO Beneficiary / MEAL** operating system engineered for disconnected primary-care clinics, refugee camp health posts, mobile outreach teams, and country missions.

## Architectural Pillars

- **Single-Binary Native Core (`src-tauri/`)**: All **34 bounded domain contexts** compile into one Rust binary using `tokio`, `axum` (`127.0.0.1:8181`), `sqlx` (**SQLCipher AES-256** encrypted SQLite WAL), and **Tauri v2** IPC. Zero Docker, Kubernetes, PostgreSQL, Redis, Kafka, JVM, Golang, or Electron.
- **Web Standards Micro-Frontend Shell (`src-ui/`)**: `zh-mfe-shell` + **30 ES Module Micro-Frontends** (`31` ESM bundles total) authored in Semantic HTML5, modular CSS3, and strict TypeScript (`"strict": true`), bundled at build time via Vite and embedded inside the Rust binary via `rust-embed`. Zero Node.js at runtime.
- **Global Healthcare & Humanitarian Standards**:
  - **WHO ICD-11 MMS** (`http://id.who.int/icd/release/11/mms`) with ICD-10 crosswalks
  - **HL7 FHIR R5** native storage + **BD-Core FHIR R4** projection bridge + **HL7 IPS** summary bundles
  - **SNOMED CT Global Patient Set (GPS)**, **LOINC / UCUM**, **DICOMweb** (`Study`/`Series`/`SOP` UIDs)
  - **GS1 DataMatrix / GS1-128** (`(01)` GTIN, `(17)` Expiry, `(10)` Batch/Lot, `(21)` Serial) + **WHO IEHK** kit breakdown + `+2°C to +8°C` cold-chain quarantine
  - **WHO EWARS / DHIS2** automated outbreak thresholds
- **Zero-Hardcoding Dynamic Hierarchy**: Scales declaratively via `/config/deployment-profiles.json` from a minimal single clinic (`minimal-clinic-starter`) up to **Community Partners International (CPI) — Bangladesh Country Mission** (`cpi-bangladesh-coxsbazar`), covering **Admin 0 through Admin 5** plus **Rohingya Camp → Block → Sub-Block** using the canonical 10-column schema (`uuid, name, description, level_id, parent_level_id, child_level_id, path, url, mapping, reference`) where **Camp level maps 1:1 to Organization Site scope**.
- **Configuration-First Platform (`/config/`)**: Ships with **9 operational config packs** and **25 bilingual (`en`/`bn`) JSON Schema 2020-12 clinical, logistics, and NGO form packs** (`config/forms/manifest.json`) rendered by a zero-dependency Form Engine (`FormRenderer`) with deterministic calculations, skip-logic, cascading GIS pickers, and GS1 barcode parsing.

## Monorepo Layout

| Directory | Purpose |
| --- | --- |
| `src-tauri/` | Rust core: 34 bounded domain modules, SQLCipher SQLite WAL + migrations, Tokio FHIR R5 sync worker, AES-256-GCM Google Drive backup agent, Axum HTTP + Tauri v2 IPC API, and Rust E2E/security integration tests. |
| `src-ui/` | Web Standards frontend: `zh-mfe-shell`, 30 feature MFEs (`mfes/platform`, `mfes/ehr`, `mfes/erp`, `mfes/ngo`), non-PHI OPFS `SQLite-WASM` reference worker, Universal JSON Form Renderer, and Vitest test suite. |
| `config/` | Declarative config packs (`deployment-profiles.json`, `hierarchy.seed.json`, `geo/bd-cpi-rohingya-hierarchy.json`, `rbac-policies.seed.json`, `terminology/*`, `surveillance/*`, `importmap.json`, `feature-flags.json`, and 25 bilingual schemas under `config/forms/`). |
| `src/` | Interactive browser preview harness for rapid workspace inspection (`npm run dev` / `npm run build` at repo root). |
| `.github/workflows/` | Hardened split CI (`ci.yml`) and multi-platform native release (`build-release.yml`) workflows with SHA-pinned actions and `SHA256SUMS.txt` checksums. |

## Quick Start

### Verify Web Standards Frontend, Form Engine & All Config Packs
```bash
cd src-ui
npm ci
npm run typecheck
npm run test
npm run build
```

### Verify Native Rust Core, SQLCipher Encryption, RBAC & E2E Workflows
```bash
cd src-tauri
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

### Documentation Index
- [Architecture Specification](./ARCHITECTURE.md)
- [Domain & Micro-Frontend Catalog](./DOMAIN_CATALOG.md)
- [Product Requirements Document](./PRD.md)
- [Technology Stack & Standards](./TECH_STACK.md)
- [Security Policy](./SECURITY.md)
- [Security Verification Walkthrough](./walkthrough.md)
- [Contributing Guide](./CONTRIBUTING.md)

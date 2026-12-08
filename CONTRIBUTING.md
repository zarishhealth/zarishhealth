# Contributing to Zarish Health Ecosystem

Thank you for helping build resilient, offline-first healthcare and humanitarian software.

## Architectural Guardrails (Non-Negotiable)

1. **Single-Binary Native Core**: All 34 bounded domain contexts live in `src-tauri/src/domains/` using Rust, Tokio, Axum (`127.0.0.1:8181`), SQLx (SQLCipher SQLite WAL), and Tauri v2 IPC. Never introduce Dockerfiles, Kubernetes manifests, PostgreSQL/MongoDB/Redis/Kafka, JVM/Golang servers, or Electron.
2. **Web Standards Frontend**: `src-ui/` uses strict TypeScript (`"strict": true`), Semantic HTML5, and modular CSS3 (no inline `style=""` attributes). Vite compiles ES Modules at build time and `rust-embed` bundles them into the single native binary — zero Node.js at runtime.
3. **Canonical UIDs & Domain Isolation**: Always use `ZH-{CC}-{TYPE}-{NNNNNN}` identifiers (e.g., `ZH-BD-SITE-000104`). Never add cross-domain SQL foreign keys across `ehr_*`, `erp_*`, `ngo_*`, and `platform_*` tables.
4. **Configuration-First Design**: Clinical forms, terminologies (`WHO ICD-11 MMS`, `SNOMED CT GPS`, `LOINC`), 10-column administrative/camp hierarchies (`Admin 0-5 + Camp/Block/Sub-Block`), and 11-role RBAC rules live in `/config/` and are validated by automated tests.

## Local Development Workflow

### 1. Frontend & Config Validation (`src-ui/`)
```bash
cd src-ui
npm ci
npm run typecheck
npm run test
npm run build
```

### 2. Native Rust Core (`src-tauri/`)
```bash
cd src-tauri
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

## Pull Request Checklist

- All Vitest form, config-pack, and security boundary tests pass (`npm --prefix src-ui run test`).
- TypeScript strict check and Vite ESM build pass (`npm --prefix src-ui run typecheck && npm --prefix src-ui run build`).
- Rust formatting, Clippy (`-D warnings`), and locked integration tests pass (`cargo test --locked`).
- Zero `// TODO`, `unimplemented!()`, or hardcoded credentials/secrets.
- Any new form schema added to `config/forms/` is registered in `config/forms/manifest.json` and seeded in `src-tauri/src/lib.rs`.

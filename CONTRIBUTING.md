# Contributing to Zarish Health Ecosystem

Thank you for helping build resilient, offline-first healthcare and humanitarian software.

## Architectural Guardrails

1. **Preserve the approved baseline**: Keep the product offline-first and organized as a Tauri/Rust modular monolith. Rust domain modules and their corresponding frontend/configuration ownership should remain explicit. The compiled `src-ui/` feature modules are not independently deployed remote microfrontends.
2. **Keep extraction as a future option**: Design stable domain interfaces and ownership boundaries, but do not introduce independently deployed services, remote PHI transport, or a distributed architecture just to satisfy a folder label. Any extraction needs a separate architecture, security, privacy, offline-sync, and deployment review. See [the approved capability map](CAPABILITY_MAP.md).
3. **Do not infer guarantees from names or declarations**: Verify identifier formats, persistence boundaries, encryption, authentication, audit behavior, configuration validation, and interoperability against relevant implementation and test evidence before describing them as enforced or production-ready.
4. **Keep the frontends distinct**: `src-ui/` is the Tauri-facing frontend. Root `src/` is a separate browser app whose product role is unresolved; do not merge, remove, or substitute either application without owner approval.

## Local Development Workflow

Start with the [local setup guide](docs/development/local-setup.md), the [setup helper guide](scripts/dev/README.md), and its [troubleshooting guide](docs/development/troubleshooting.md). The setup helper is report-only unless the developer explicitly opts into the `src-ui` dependency installation and confirms it. It does not install operating-system prerequisites or run the app.

### 1. Frontend & Config Validation (`src-ui/`)

After prerequisites are installed, run from the repository root:

```bash
npm --prefix src-ui ci
npm --prefix src-ui run typecheck
npm --prefix src-ui run test
npm --prefix src-ui run build
```

### 2. Native Rust Core (`src-tauri/`)

Run from the repository root:

```bash
(cd src-tauri && cargo fmt --all -- --check)
(cd src-tauri && cargo clippy --all-targets -- -D warnings)
(cd src-tauri && cargo test)
```

The current checkout has no `src-tauri/Cargo.lock`, so use plain `cargo test`. CI uses `cargo test --locked` when that lockfile exists and falls back to plain `cargo test` otherwise. Do not add a lockfile or change this policy without confirming the repository's owner preference.

### Protected information

Use synthetic data in examples and tests. Do not commit real patient information, database contents, credentials, tokens, or private keys. Remove sensitive values before sharing logs; consult the troubleshooting guide for safe diagnostics.

### Documentation-only check

Run `bash scripts/dev/tests/docs-smoke.sh` to verify required onboarding files and local Markdown link targets. This check does not execute commands found in documentation.

## Pull Request Checklist

- All Vitest form, config-pack, and security boundary tests pass (`npm --prefix src-ui run test`).
- TypeScript strict check and Vite ESM build pass (`npm --prefix src-ui run typecheck && npm --prefix src-ui run build`).
- Rust formatting, Clippy (`-D warnings`), and tests pass (`cargo test`; use `--locked` only when a Cargo.lock is present).
- Zero `// TODO`, `unimplemented!()`, or hardcoded credentials/secrets.
- Any new form schema added to `config/forms/` is registered in `config/forms/manifest.json` and seeded in `src-tauri/src/lib.rs`.

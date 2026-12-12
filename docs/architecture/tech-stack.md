# Technology reference: declarations, configuration, and observed use

This page separates what manifests declare from what configuration wires together, what tests/CI attempt to verify, and what source visibly uses. A dependency declaration is not proof that its feature is operational, secure, compliant, or production-ready. No repository build or test was run for this documentation change.

## Repository layout and Node projects

| Project | Declared/tooling evidence | Configured purpose and evidence | Lockfile state |
| --- | --- | --- | --- |
| Root `src/` preview app | Root [`package.json`](../../package.json) declares React/React DOM 19, TypeScript `^7.0.2`, Vite `^8.3.0`, and related packages. | Root scripts provide Vite dev/build/preview and TypeScript linting. `src/main.tsx` and `src/App.tsx` are the separate browser-preview app. Its intended relationship to the native app is not further established here. | No root npm lockfile is tracked/present in the inspected checkout. Do not claim reproducible locked installs for this package. |
| Tauri-facing `src-ui/` | [`src-ui/package.json`](../../src-ui/package.json) declares TypeScript `^5.6.2`, Vite `^5.4.10`, Vitest `^5.1.2`, `happy-dom`, `@tauri-apps/api`, and `@sqlite.org/sqlite-wasm`. | [`src-ui/vite.config.ts`](../../src-ui/vite.config.ts) configures shell and 30 feature entrypoints. [`src-tauri/tauri.conf.json`](../../src-tauri/tauri.conf.json) points Tauri dev/build commands at `src-ui` and uses `src-ui/dist` as `frontendDist`. [`src-ui/src/shell/main.ts`](../../src-ui/src/shell/main.ts) imports the SQLite-WASM cache client and starts the shell. Feature modules are build-time compiled, not independently deployed remote microfrontends. | `src-ui/package-lock.json` exists and is tracked. CI uses `npm ci` against that lockfile. |

Vite 8 requires Node **20.19+ or 22.12+** for the root project ([Vite 8.3.5 announcement, Node.js Support](https://github.com/vitejs/vite/blob/v8.3.5/docs/blog/announcing-vite8.md#nodejs-support); checked 2026-12-12). The Tauri-facing UI project separately declares Vite 5; do not conflate the two toolchains or infer exact compatibility of all resolved transitive packages from manifest ranges. CI presently provisions Node 20 for `src-ui` only. The CI declaration “Node.js 20” does not record an exact patch version.

## Native application declarations

[`src-tauri/Cargo.toml`](../../src-tauri/Cargo.toml) declares Rust edition 2021 and `rust-version = "1.78"`; Tauri 2, Tokio, Axum 0.7, SQLx 0.8, `libsqlite3-sys` with `bundled-sqlcipher-vendored-openssl`, `reqwest`, `keyring`, and several cryptography/serialization/logging crates. These are **manifest declarations and version requirements/ranges**, not resolved versions or verified behavior. No `src-tauri/Cargo.lock` was found/tracked in this checkout, so exact resolved Rust dependency versions are not established here.

The `sqlx` declaration enables SQLite and migration-related features; the separate SQLite sys crate requests bundled SQLCipher/OpenSSL features. Source includes SQLite/database and migration code (for example, `src-tauri/src/db/`); this does not by itself establish that encryption is correctly configured or that all data is encrypted at rest. Likewise declarations of `argon2`, `aes-gcm`, `sha2`, `zeroize`, or `keyring` do not prove secure key management, authentication strength, backup protection, or a security outcome. Those claims require implementation review and security testing beyond this reference.

## Configuration evidence

- `src-tauri/tauri.conf.json` configures the frontend commands and path described above, a CSP string, bundle resources under `config/**/*`, and desktop/mobile bundle settings. Config values are intent/configuration, not proof that packaging or the policy behaves as expected at runtime.
- `src-ui/vite.config.ts` enumerates its build inputs and output configuration. The existence of those input declarations is not proof that a successful production build occurred.
- `src-ui/tsconfig.json` enables strict TypeScript options; this is compiler configuration, not a passing typecheck.
- Platform-specific Tauri native prerequisites vary by OS. The repository configuration and declarations do not establish that a machine has those prerequisites or that its native build works.

## Source-observed technology use

These are bounded observations from source, not comprehensive audits:

- `src-ui/src/shell/main.ts` imports `wasmEdgeCache`, initializes it, and contains shell navigation/session wiring. This confirms source-level use of the SQLite-WASM client interface; it does not validate OPFS durability, PHI isolation, or browser security properties.
- Rust modules under `src-tauri/src/domains/` expose application-domain services; other `src-tauri/src/` files contain database, API, IPC, and event-related code. See the [architecture overview](./overview.md) and [domain catalog](./domain-catalog.md) for scoped source references.
- Interoperability labels such as FHIR, ICD, SNOMED, LOINC, GS1, or DICOM must be verified against the relevant serialization, terminology, mapping, and conformance tests. A dependency name, resource type name, or configuration label is not conformance evidence. This document does not certify clinical appropriateness or interoperability.

## Tests and CI are separate evidence

The checked-in [`ci.yml`](../../.github/workflows/ci.yml) defines jobs that provision Node 20, run `npm ci`, UI typecheck/tests/build, install Linux system packages, set up Rust stable, and run Rust formatting, Clippy, and tests. The release workflow also declares desktop and mobile build jobs. These workflow definitions show what CI is configured to attempt when triggered; they are not results. No CI run was inspected or claimed here.

Test names and test code are evidence of intended coverage only. UI package scripts expose `typecheck`, `test`, and `build`; Rust tests are in the crate source. A test or job labeled “security,” “E2E,” or “FHIR” does not independently establish security, regulatory compliance, clinical validity, or standards conformance.

## Summary of unresolved points

- The root preview app purpose and relationship to native product behavior remain unspecified beyond being a distinct React/Vite app.
- There is no root package lockfile or Rust `Cargo.lock` in the inspected checkout; only `src-ui/package-lock.json` provides an npm lockfile for its package.
- Manifest ranges do not provide exact resolved-version compatibility. Do not infer it without an authorized dependency resolution/verification.
- Native prerequisites and support vary by OS; repository configuration is not proof that local development or builds work on every target.
- Operational security, privacy, encryption, clinical safety, interoperability, and regulatory compliance remain unverified by this stack inventory.

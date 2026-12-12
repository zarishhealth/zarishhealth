# Zarish Health Ecosystem (`zarishhealth`)

**Zarish Health** is an offline-first local application built around a Tauri native shell, a Rust application core, and a compiled web frontend. The repository also contains a separate root-level browser preview app; its role is distinct from the Tauri-facing `src-ui` frontend.

## Architectural Pillars

- **Tauri and Rust application core (`src-tauri/`)**: Tauri v2 hosts the `src-ui` frontend. Rust modules provide platform, EHR, ERP, and NGO capabilities in one application. Source includes a local SQLite persistence layer, an Axum loopback API, Tauri IPC commands, an in-process event bus, and background worker modules. See the [architecture overview](docs/architecture/overview.md) for evidence and qualifications.
- **Compiled frontend modules (`src-ui/`)**: A Vite-built shell and feature-module entrypoints are packaged as the Tauri frontend. These modules are compiled with the application; they are not separately deployed remote microfrontends.
- **Configuration packs (`config/`)**: Repository configuration includes deployment profiles, hierarchy data, feature flags, import-map data, terminology and surveillance packs, and form schemas. Some configuration is compiled into application/frontend code and some is bundled as a resource; configuration is not uniformly runtime-loaded.

## Monorepo Layout

| Directory | Purpose |
| --- | --- |
| `src-tauri/` | Tauri application and Rust modules, including API/IPC, database code and SQL migrations, domain modules, event bus, and worker implementations. |
| `src-ui/` | Tauri-facing web frontend: Vite configuration, shell, feature modules, and browser-side SQLite-WASM cache code. |
| `config/` | Deployment, hierarchy, feature, import-map, terminology, surveillance, and form configuration. |
| `src/` | Separate root-level browser preview application; not the Tauri-facing frontend. |
| `docs/architecture/` | Canonical architecture overview, domain catalog, and technology reference. |
| `.github/workflows/` | Repository CI and release workflow definitions. |

## Development and agent guidance

- [Local setup](docs/development/local-setup.md) and [setup helper details](scripts/dev/README.md)
- [Troubleshooting](docs/development/troubleshooting.md)
- [Agent instructions](AGENTS.md)
- [Contributor guide](CONTRIBUTING.md)

## Owner-run checks

The commands below are listed for the repository owner to run; they have not been run as part of this documentation change. Passing these commands would not by itself verify security, encryption, privacy, or compliance properties.

### Frontend checks (`src-ui`)
```bash
cd src-ui
npm ci
npm run typecheck
npm run test
npm run build
```

### Rust formatting, lint, and test commands (`src-tauri`)
```bash
cd src-tauri
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

CI uses `cargo test --locked` when `src-tauri/Cargo.lock` exists and plain `cargo test` when it does not; this checkout has no `Cargo.lock`.

### Documentation Index
- [Architecture overview](./docs/architecture/overview.md)
- [Domain and frontend module catalog](./docs/architecture/domain-catalog.md)
- [Technology reference](./docs/architecture/tech-stack.md)
- [Product Requirements Document](./PRD.md)
- [Security Policy](./SECURITY.md)
- [Security Verification Walkthrough](./walkthrough.md)
- [Contributing Guide](./CONTRIBUTING.md)
- [Agent instructions](./AGENTS.md)
- [Local development setup](./docs/development/local-setup.md)
- [Troubleshooting local development](./docs/development/troubleshooting.md)

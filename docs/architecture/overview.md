# Architecture overview

## Purpose and evidence standard

Zarish Health is structured as an offline-first desktop application and a Rust modular monolith. This page describes the architecture visible in the repository; it is not a deployment, security, privacy, performance, interoperability, or compliance certification. A dependency declaration or source-code path is evidence that an implementation is present in source, not proof that it works as intended in a built or deployed application.

Claims are labeled where it matters:

- **Observed**: directly visible in the cited tracked source or configuration.
- **Documented**: stated in existing project documentation or source comments, without independent operational verification.
- **Inferred**: a conservative interpretation of observed structure.
- **Unverified**: requires runtime, deployment, or security evidence not established by this inspection.

## System shape

```mermaid
flowchart TB
  subgraph app[One Tauri application]
    web[WebView: src-ui shell and feature modules]
    api[Local API boundary]
    rust[Rust in-process modules\nplatform · EHR · ERP · NGO]
    db[(Local SQLite database)]
    bus[In-memory Tokio broadcast event bus]
    workers[Tokio workers\nFHIR sync · backup]
    web -->|Tauri commands / IPC| api
    web -->|HTTP in non-Tauri development runtime| api
    api --> rust
    rust --> db
    rust --> bus
    bus --> rust
    workers --> db
    workers --> bus
  end
  config[Repository config packs] --> web
  config --> rust
  upstream[Optional upstream services when configured / connected] <-->|network| workers
```

The diagram summarizes source-level relationships; it does not imply every module or worker is active in every runtime, that upstream services are required for core local use, or that synchronization and backup have been operationally validated.

## Native shell and local API boundary

**Observed:** `src-tauri/tauri.conf.json` configures a Tauri v2 application whose frontend is `src-ui/dist`, with Vite development on port 5173. `src-tauri/src/lib.rs` registers Tauri commands and starts an Axum server bound using a loopback address (default `127.0.0.1:8181`). The Axum router and Tauri IPC command handlers are implemented in `src-tauri/src/api/`.

**Observed:** `src-ui/src/shell/api-client.ts` selects Tauri IPC when it detects the Tauri runtime and otherwise uses HTTP against the local loopback API. Thus “local API/IPC” is a source-level description of two available transports, not a claim that both transports are simultaneously used in production.

**Inferred:** Tauri, the web frontend, Rust services, local database, and workers are components of one packaged desktop application and share an application deployment boundary, with internal module boundaries—not separately deployed backend services. Exact process/thread lifecycles and platform support should be checked against target builds and runtime behavior.

## Rust modular monolith and domain ownership

**Observed:** `src-tauri/src/domains/` groups Rust modules into `platform`, `ehr`, `erp`, and `ngo` trees. Their `mod.rs` files declare services and submodules. These are in-process source modules, not independently deployed microservices. HTTP routes and IPC commands are assembled under `src-tauri/src/api/` and call into the Rust application layer.

The number of files, service types, and bounded contexts is not interchangeable. This overview avoids repeating the legacy document's “34 bounded contexts” count; no authoritative context inventory is established here. See the implementation under `src-tauri/src/domains/` when identifying a particular capability.

## Local persistence and migrations

**Observed:** `src-tauri/Cargo.toml` declares SQLx with SQLite support and separately declares `libsqlite3-sys` with `bundled-sqlcipher-vendored-openssl`. `src-tauri/src/db/mod.rs` configures SQLite connections and invokes the embedded SQLx migrations in `src-tauri/migrations/`. The database module includes a code path for a SQLCipher key and cipher pragmas.

**Qualification:** These declarations and code paths do not establish that a release binary actually links the intended SQLCipher implementation, that every runtime uses an encrypted database, that keys are provisioned securely, or that data and backups meet a particular protection standard. The older architecture document's assertions about AES-256 encryption, OS-keyring behavior, fail-closed unlocking, WAL settings, key lifecycle, and verified restore are not treated here as verified operational guarantees. Review the implementation and validate each claim in the intended build and deployment environment before relying on it.

## Domain events and background workers

**Observed:** `src-tauri/src/event_bus/mod.rs` implements a typed, in-memory Tokio broadcast channel. Domain services can publish and subscribe to events. Worker implementations are declared in `src-tauri/src/workers/mod.rs`; the repository includes FHIR sync and Google Drive backup worker modules. `src-tauri/src/lib.rs` wires event listeners and worker startup into application initialization.

The broadcast channel is process-local and is not itself a durable queue. Durable synchronization state, retries, conflict handling, external connectivity, and backup recoverability depend on further implementation and runtime conditions. Do not infer guaranteed delivery or a closed-loop business workflow from the existence of an event type or worker.

## Web shell, compiled feature modules, and browser-side cache

**Observed:** `src-ui/vite.config.ts` defines the shell and feature module source files as Vite build entries. Output is compiled into the configured frontend distribution; `src-tauri/tauri.conf.json` points the Tauri frontend at that distribution. `src-ui/src/shell/router.ts` and the import-map/configuration code provide the shell's module-routing/configuration mechanisms.

The feature modules are **compiled with the application**, not separately deployed remote microfrontends. Separate Vite entry chunks are a build organization choice; they do not establish independent runtime deployment or independent release lifecycles.

**Observed, with scope limitation:** `src-ui/src/db-wasm/sqlite-worker.ts` implements a browser-side SQLite-WASM reference/cache database and an in-memory search/cache database, while `src-ui/src/shell/main.ts` initializes the cache and requests cache clearing on logout or user change. This is frontend cache implementation, distinct from the Rust SQLite persistence layer. Its real data contents, browser storage behavior, clearing guarantees, and suitability for sensitive data require review and runtime testing; comments describing it as “strict” or “zero persistent PHI” are not independent verification.

## Configuration packs

**Observed:** The repository has a top-level `config/` tree with deployment profiles, hierarchy and geography data, RBAC seed data, feature flags, import-map data, terminology packs, surveillance configuration, and form schemas. The frontend imports configuration into its build/runtime code; Rust code also uses `include_str!` for selected configuration inputs and the Tauri bundle declares `../config/**/*` as resources. Some configuration is therefore compiled into code or frontend assets and some is included as a bundle resource; it should not be described as uniformly dynamically loaded.

Configuration schemas and seed values express intended behavior. Their completeness, validation coverage, suitability for a particular deployment, and update/override lifecycle remain deployment questions.

## Material corrections to the former root architecture document

The former `ARCHITECTURE.md` made detailed claims that exceed what this source inspection establishes. In particular:

- It presented Android and iOS as supported target platforms and described a single binary across desktop and rugged mobile devices. Tauri configuration contains mobile target sections, but platform build/release support and runtime parity were not verified.
- It stated exact counts for Rust bounded contexts and UI MFEs, along with particular domain groupings. UI build entries are observable, but an entry/file count is not a bounded-context count or proof of shipped feature availability.
- It asserted SQLCipher AES-256 operation, OS-keyring key provisioning, fail-closed unlock, specific audit and authentication guarantees, and portable zero-knowledge backup. Code/dependency evidence does not establish those end-to-end security properties.
- It made exact claims about volatile PHI cache lifecycle, performance, deletion timing, and data isolation. Source comments and cache code are not evidence of measured performance or verified privacy guarantees.
- It described specific cross-domain pharmacy/inventory choreography, FHIR conflict behavior, and other closed-loop workflows as guaranteed. Such behavior needs implementation-level review and authorized integration/runtime evidence.
- It described a particular site hierarchy mapping and deployment profile behavior as universal. These are configuration- and deployment-specific and should not be generalized without checking the actual selected pack and runtime configuration.

These claims are narrowed here rather than silently carried forward. This task does not reconcile the separate domain catalog or technology-stack documents.

## Open questions

1. Which desktop and mobile targets are actually built, released, and supported, and what platform-specific differences exist?
2. What is the authoritative definition and count of bounded contexts, as distinct from source files, services, routes, or UI build entries?
3. What database-key provisioning, encryption verification, upgrade, backup, restore, and recovery procedures are supported in each deployment?
4. Which worker tasks are started by default, what durable queue/retry semantics apply, and how are connectivity and conflicts surfaced to operators?
5. Which data may enter browser storage or in-memory caches, and what tested lifecycle and privacy requirements govern that data?
6. Which configuration packs are compiled, bundled, or replaceable after installation, and what validation/change-control process applies?

## Source map

- Native app setup and bundled resources: `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`
- Rust dependencies and SQLite/SQLCipher feature declarations: `src-tauri/Cargo.toml`
- Domain modules: `src-tauri/src/domains/`
- Local API and IPC: `src-tauri/src/api/`
- Database connection and migrations: `src-tauri/src/db/`, `src-tauri/migrations/`
- Events and workers: `src-tauri/src/event_bus/`, `src-tauri/src/workers/`
- UI build entries and shell: `src-ui/vite.config.ts`, `src-ui/src/shell/`, `src-ui/src/mfes/`
- Browser-side SQLite-WASM cache: `src-ui/src/db-wasm/`
- Configuration packs: `config/`

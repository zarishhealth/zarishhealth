# Zarish Health Capability Map

**Status:** Approved for planning by the repository owner on 2026-12-12

**Repository:** `zarishhealth/zarishhealth`
**Baseline inspected:** `main` at `13d0ef43f8762cf4184fcf94410b3c8c42c188fd`

## Architectural decision

Keep the clinic-side product as an **offline-first modular monolith**: one local Tauri native application, one local encrypted database, and explicit Rust bounded-context contracts. Keep the web shell modular and its domain feature frontends independently understandable as microfrontends, while recognizing that they are currently compiled into the native application rather than deployed as independent runtime remotes.

Design clean domain APIs, events, and data ownership so that a context can be extracted into an independently deployed service later if a real network/cloud requirement justifies it. Do not introduce distributed services, containers, or remote PHI transport solely to satisfy a folder-layout label. Any future extraction requires a separate service, security, privacy, offline-sync, and deployment design.

## Capability boundaries and dependency direction

| Module ID | Responsibility | Depends on |
|---|---|---|
| `repo-foundation` | Canonical repository layout and naming policy; onboarding and local preflight/setup; documentation; agent instructions and the small set of relevant project-local skills; resolve the root preview application's intended role | — |
| `platform-runtime` | Native Tauri runtime and adapters; identity, authentication, RBAC, configuration, hierarchy, persistence/migrations, audit, sync, local HTTP/IPC interfaces, and shared domain-event contracts | `repo-foundation` |
| `clinical-care` | EHR/clinical domain behavior, FHIR mappings, clinical configuration/forms, and clinical feature frontends | `platform-runtime` |
| `humanitarian-operations` | ERP inventory, procurement, finance, grants, warehouse, fleet, HR, assets, and their configuration and feature frontends | `platform-runtime` |
| `community-programs` | Beneficiary, outreach, assessment, MEAL, surveillance, and their configuration and feature frontends | `platform-runtime` |
| `web-experience` | Shared web application shell, route and MFE registry/loading contract, shared UI types/styles, and shell-level tests; feature MFE ownership remains with its domain | `repo-foundation`, `platform-runtime` |

Dependencies point inward toward stable platform contracts; domain contexts must not acquire direct database ownership over another domain's tables. Cross-context collaboration should use explicit application interfaces/events and stable identifiers. The exact current code mapping is to be documented from evidence before any physical moves.

## Suggested build order

1. `repo-foundation`: document actual topology; settle canonical naming and the root preview app's role; create reviewed onboarding, agent guidance, and local preflight/setup.
2. `platform-runtime`: clarify public interfaces, data ownership, and event contracts; reconcile Rust source with the published domain catalog.
3. `clinical-care`, `humanitarian-operations`, and `community-programs`: align each Rust context, configuration, tests, and feature MFE to its domain; these can be planned in parallel after platform contracts are agreed.
4. `web-experience`: make shell/MFE contracts and build entrypoints explicit without breaking Tauri bundling; keep domain feature ownership in the domain modules.
5. Integration and verification: confirm offline operation, encrypted local persistence, domain isolation, setup reproducibility, and release/CI behavior.

## Known questions for the foundation specification

- Is the root React/Vite app a supported web preview/demo, a legacy prototype, or an accidental duplicate of the Tauri `src-ui` app? Do not remove it until its purpose and consumers are established.
- Which frontend should be the canonical day-to-day web experience: root React/Vite or the vanilla TypeScript MFE interface in `src-ui`?
- How much of the setup should be automated versus guided when an OS prerequisite needs administrator privileges?
- Mobile packaging appears in release configuration but is not in the approved local developer-setup platform scope (Windows, macOS, Linux desktop); confirm whether mobile developer setup needs a later phase.

## Evidence basis

- `README.md`, `ARCHITECTURE.md`, and `PRD.md` describe disconnected clinics and a single local native application.
- `src-tauri/Cargo.toml` declares Tauri, Tokio, Axum, SQLx, and SQLite/SQLCipher-related dependencies; `src-tauri/src/domains/` contains platform, EHR, ERP, and NGO modules.
- `src-ui/src/mfes/` contains platform, EHR, ERP, and NGO frontends, while `src-ui/vite.config.ts` compiles explicit MFE entries.
- The root `package.json` declares a separate React/Vite application, while `src-ui/package.json` declares the Tauri-facing TypeScript/Vite application.

This map is an architectural boundary proposal, not evidence that every listed capability is complete or independently deployable today.

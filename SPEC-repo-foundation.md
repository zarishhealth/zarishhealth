# Spec: Zarish Health Repository Foundation — V1

**Status:** Approved by the repository owner on 2026-12-12

**Capability:** `repo-foundation` from [`CAPABILITY_MAP.md`](./CAPABILITY_MAP.md)
**Baseline:** `main` at `13d0ef43f8762cf4184fcf94410b3c8c42c188fd` (2026-12-12)

## Objective

Make a fresh clone of the Zarish Health repository understandable and straightforward to prepare for local development, while giving humans and coding agents an accurate, safe, evidence-based guide to the existing offline-first HIMS architecture. This foundation phase establishes documentation, agent instructions, and preflight/setup entrypoints. It does not perform broad application source moves or convert the application into distributed services.

**Primary users:** the repository owner and contributors, including non-programmers who need to start local development with clear instructions and predictable checks.

## Tech Stack (observed at baseline)

- Native application: Tauri v2, Rust edition 2021, declared MSRV 1.78; Tokio; Axum 0.7; SQLx 0.8 using SQLite; SQLCipher-linked SQLite dependency is separately declared.
- Native-facing UI: TypeScript in `src-ui/`, Vite `^5.4.10`, Vitest `^5.1.2`, `happy-dom`; `src-ui/package-lock.json` is tracked.
- Separate root preview app: React/React DOM 19, TypeScript 7, Vite `^8.3.0`, with root `package.json`; no root package lock was present in the inspected tracked files.
- CI declares Node.js 20 and stable Rust on Ubuntu 24.04. Platform-specific native requirements must be confirmed against current Tauri documentation before they are encoded as install steps.

These are declared versions and architecture, not a claim that all dependencies build or that all documented security/clinical behavior is verified. Exact resolved versions, compatibility, and the intended future role of the root app must be established in the plan.

## Commands (existing declared workflows; not yet run in this audit)

- Native-facing UI install: `npm --prefix src-ui ci`
- UI checks: `npm --prefix src-ui run typecheck`, `npm --prefix src-ui run test`, `npm --prefix src-ui run build`
- Rust checks from `src-tauri/`: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --locked` only if a tracked `Cargo.lock` is added/confirmed; CI currently falls back to unlocked `cargo test` if no lockfile exists.
- Root preview app: `npm run dev`, `npm run build`, `npm run preview`, and `npm run lint` from the repository root. Root dependency installation/lockfile policy remains an open question.

The resulting developer guide must distinguish the root preview app from the Tauri `src-ui` application and must not imply that one install/build command verifies both.

## Project Structure (foundation target)

Keep existing application paths until an approved domain-specific spec proves a move is necessary. Add or standardize only the foundation paths below after approval:

- `CAPABILITY_MAP.md` — approved domain boundaries and dependency order.
- `SPEC-repo-foundation.md` — this specification.
- `AGENTS.md` — concise, repository-wide agent rules, source-of-truth links, security constraints, and verification entrypoints.
- `docs/architecture/` — canonical architecture decisions, actual domain/module catalog, contracts, and future service-extraction criteria.
- `docs/development/` — beginner-first prerequisites, local setup, normal workflows, verification, and troubleshooting.
- `skills/` — only project-specific, repository-relevant skills/instructions; no bulk copy of unrelated Manus skills.
- `scripts/dev/` — transparent OS-aware preflight/setup entrypoints for Windows, macOS, and Linux. Exact files and package-manager behavior to be decided in the implementation plan after checking current official docs and the repo's real requirements.

No `apps/`/`services/` relocation is specified in V1. A future source-layout change must preserve the current local-first runtime and the application behavior unless a separately approved spec says otherwise.

## Code Style and Naming

- Preserve existing language-specific formatting and lint conventions unless the plan identifies a concrete conflict.
- Use stable kebab-case capability IDs and descriptive, domain-owned names for documentation and agent instructions.
- Keep `AGENTS.md` short and link to focused documentation rather than duplicating the full architecture or setup guide.
- Scripts must report what they check, stop safely on unsupported/missing prerequisites, and never silently execute with administrator privileges.
- Do not embed credentials, PHI, real patient examples, or live environment values in setup docs, fixtures, prompts, or logs.

## Testing Strategy

The foundation work is successful only if contributors can verify it without relying on undocumented assumptions:

1. Static validation checks documentation links, JSON/YAML/TOML syntax where available, and script syntax without executing arbitrary repository documentation commands.
2. Preflight tests cover supported OS detection, missing tools, incorrect versions, unavailable package managers, and safe failure behavior; setup must not silently modify system state.
3. The existing UI typecheck/tests/build and Rust format/Clippy/tests remain the application regression suite, but project commands will be proposed for owner confirmation before any test/build commands are run in this workflow.
4. CI should invoke the foundation checks and preserve the existing application checks. Any CI modification is subject to the implementation plan and review.
5. Do not claim successful application behavior solely because documentation or setup checks pass.

## Boundaries

- **Always do:** Preserve the approved offline-first modular-monolith decision; derive descriptions from source and mark claims as implemented/documented/unverified; keep domain ownership and future extraction points explicit; avoid PHI/secrets in docs; keep setup instructions beginner-friendly; keep changes on a feature branch.
- **Ask first:** Physical moves/renames of application source; removal of duplicate/legacy apps or files; dependency additions/upgrades; database/schema or API changes; CI/release workflow changes; privileged or automatic installation; any distributed service, remote data flow, or cloud PHI handling; issue/PR closure; merge or push to `main`.
- **Never do:** Commit secrets or real PHI; silently delete or overwrite user data; claim unverified tests/security/compliance; weaken offline/security controls to simplify onboarding; close PRs or merge to `main` without exact approval.

## Success Criteria

- The repo has one concise agent entrypoint (`AGENTS.md`) with links to the relevant source-of-truth docs and explicit safety/permission boundaries.
- Architecture and domain docs accurately reflect the inspected code, distinguish compiled frontend modules from deployable microservices, identify missing/mismatched catalog entries, and state what remains unverified.
- A fresh-clone developer guide distinguishes the React/Vite root preview app from the Tauri `src-ui` package and accurately lists local prerequisites and commands for Windows/macOS/Linux desktop development.
- OS-aware preflight/setup scripts detect required tools/versions and explain missing prerequisites without silently changing system state or requiring a container runtime.
- A contributor can run the documented validation steps and understand their expected outcomes; all checks actually executed during implementation are reported with environment and evidence.
- Existing UI and native behavior remains unchanged in this foundation phase; later bounded-context reorganizations have separate specs and acceptance tests.
- Work is prepared on a feature branch for review; no issue/PR closures, merge, or push to `main` occurs as part of this spec approval.

## Out of Scope (Deferred)

- Converting the application into independently deployed network microservices.
- Moving all source files into new `apps/` or `services/` trees before domain-specific specs and compatibility tests exist.
- Changing database schemas, clinical workflows, FHIR behavior, access control, encryption, sync semantics, or PHI transport.
- Publishing/deploying the application, creating infrastructure, or changing external GitHub settings.
- Closing Dependabot PRs or other open PRs.
- Mobile build-tool onboarding (Android/iOS), pending separate scope confirmation.

## Open Questions

1. Is the root React/Vite app a supported preview/demo or a legacy/accidental duplicate? Which audience uses it?
2. Should the root package gain and maintain a lockfile, or should its dependency/build workflow be removed/consolidated after its purpose is confirmed?
3. For setup, should the scripts only check and explain prerequisites, or offer an explicit opt-in install action through the platform's package manager?
4. Do you want local mobile-development prerequisites (Android/iOS) included in a later phase? Current approved target is Windows/macOS/Linux desktop.
5. The contribution guidance says repository test/build commands must be supplied for user execution/confirmation rather than run directly here. Should I keep to that constraint and give you exact commands to run, or do you want to revise the repo's contribution policy in a separately approved change?

# Zarish Health Repository Foundation Implementation Plan

> **For agentic workers:** Follow this plan task by task. Keep all application code and data behavior unchanged in this phase. The owner explicitly authorized committing and pushing this documentation/setup work to remote `main`; fetch and check ancestry first, push only as a normal fast-forward, and stop on divergence or protection.

**Goal:** Make a fresh clone understandable and straightforward to prepare for development while documenting the real offline-first architecture and giving repository agents concise, safe project-local guidance.

**Architecture:** Preserve the Tauri/Rust offline-first modular monolith and the compiled domain microfrontend model. Make documentation and onboarding layers explicit without moving application source; keep root React/Vite preview and nested Tauri-facing `src-ui` clearly separate until the root app's purpose is known. Add transparent, OS-aware preflight/setup helpers and concise repository-local agent guidance; repo-local skills were deferred by the owner.

**Tech Stack:** Rust 2021 (declared MSRV 1.78), Tauri v2, Tokio, Axum 0.7, SQLx 0.8/SQLite with separately declared SQLCipher-linked SQLite; TypeScript, Vite 5/Vitest 5 for `src-ui`; a separate React 19/TypeScript 7/Vite 8 root app. Setup target is Windows/macOS/Linux desktop. Docker is not required by the documented local architecture.

**Spec:** [`SPEC-repo-foundation.md`](../../../SPEC-repo-foundation.md)

**Capability map:** [`CAPABILITY_MAP.md`](../../../CAPABILITY_MAP.md)

## Global Constraints

- Preserve offline-first local execution, encrypted local persistence, domain ownership, and existing application behavior.
- Treat declared/documented features as unverified until source evidence or user-run checks establish them.
- Keep domain-owned feature frontends with their domain; do not describe compiled bundles as independently deployed remote MFEs.
- Do not move/rename application source, delete the root preview app, modify data schemas, add distributed services, or change PHI flows in this phase.
- Do not add dependencies or modify CI/release workflows without explicit approval. The separately approved Task 6 documentation-only job is the sole CI change in this phase.
- Setup must be transparent and opt-in for package installation; never silently request administrator privileges or install OS-level packages.
- Do not run repository build/test commands directly under the current contribution guidance; provide exact commands for the owner to run and ask them to confirm results. Revisit this restriction only through an explicitly approved repository-policy change.
- Work on `chore/monorepo-foundation-spec`; preserve the eight open Dependabot PRs and take no issue/PR actions.

## Review Focus

1. A fresh Windows, macOS, or Linux checkout has no Node or Rust toolchain; setup should give a helpful, non-destructive message and official next steps.
2. Node is installed but too old for the root Vite 8 package (current Context7 constraint: Node 20.19+ or 22.12+); the diagnostic must not incorrectly treat the nested Vite 5 package as equivalent.
3. The root React preview app and `src-ui` Tauri app are distinct; documentation must not accidentally install/build one when describing the other.
4. A desktop system is missing Tauri's native OS prerequisite (WebKitGTK on Linux, Windows build tools/WebView2, or Apple developer tools); checks must distinguish a missing system prerequisite from missing JS/Rust packages and must not run privileged installation silently.
5. Contributor docs or agent instructions encounter real PHI, a credential, an unknown service boundary, or a requested source deletion; they must stop and require safe handling/approval instead of copying, guessing, or deleting.

---

### Task 1: Reconcile the architecture overview

**Files:**
- Move/update: `ARCHITECTURE.md` → `docs/architecture/overview.md`
- Modify: `README.md`

**Interfaces:** Consumes the approved map and source evidence; produces one canonical, accurate architecture overview and the README's architecture entrypoint.

- [x] **Step 1: Draft an evidence matrix** mapping each architecture claim to source paths or `DOCUMENTED`, `OBSERVED`, `INFERRED`, or `UNVERIFIED` status; record source/doc mismatches before editing.
- [x] **Step 2: Rewrite the overview** to explain Tauri, local HTTP/IPC, Rust in-process contexts, SQLite/SQLCipher and migrations, event bus/workers, compiled UI bundles, config packs, and unresolved questions. Add a Mermaid diagram only if it accurately reflects observed flows.
- [x] **Step 3: Update README links and its layout summary** to point at the new canonical path.
- [x] **Step 4: Check** internal links, verify claims against tracked source, and inspect `git diff --check`. Expected: no unsupported claim appears as verified and no application source changes.

### Task 2: Reconcile the domain catalog and technology reference

**Files:**
- Move/update: `DOMAIN_CATALOG.md` → `docs/architecture/domain-catalog.md`
- Move/update: `TECH_STACK.md` → `docs/architecture/tech-stack.md`
- Modify: `README.md`

**Interfaces:** Consumes the Task 1 evidence matrix; produces the real-code domain catalog and a declared-versus-observed technology reference.

- [x] **Step 1: Reconcile module names/counts** with `src-tauri/src/domains/` and `src-ui/src/mfes/`; specifically resolve catalog claims such as `referral` and `aid` against actual modules, and distinguish files from bounded contexts.
- [x] **Step 2: Rewrite the two docs at their canonical `docs/architecture/` paths**, separating declared dependencies from observed usage and separately documenting root React/Vite and nested Tauri-facing toolchains.
- [x] **Step 3: Update README navigation and use `git mv` semantics** so the root docs become one canonical file each, not duplicated copies.
- [x] **Step 4: Check** internal links, numeric/domain assertions against source, and `git diff --check`. Expected: no duplicated root copy, stale count, or unverified claim presented as fact.

### Task 3: Write beginner-first setup and troubleshooting guidance

**Files:**
- Create: `docs/development/local-setup.md`
- Create: `docs/development/troubleshooting.md`
- Modify: `README.md`

**Interfaces:** Consumes the canonical stack docs and current official platform references; produces distinct, plain-language setup guidance for the Tauri/`src-ui` app and optional root preview app.

- [x] **Step 1: Build a prerequisite matrix** from current official Tauri/runtime documentation for Windows, macOS, and supported Linux distributions: Node constraints per package, Rust/cargo, Tauri CLI, system webview/build prerequisites, mandatory versus optional.
- [x] **Step 2: Write ordered local setup instructions** with exact commands, expected outputs, verification, and beginner-friendly explanations. Keep the root app's purpose marked unknown and optional until confirmed. State Docker is not required for the documented local-first path.
- [x] **Step 3: Add safe troubleshooting guidance** for missing/wrong tool versions, native prerequisites, lockfile uncertainty, common installation errors, and log sharing without PHI/secrets.
- [x] **Step 4: Add README entrypoints** without duplicating the full guides.
- [x] **Step 5: Check** commands against the manifests and CI, validate internal links, and inspect `git diff --check`. Expected: no command is claimed verified unless an authorized run or owner result exists.

### Task 4: Implement transparent cross-platform setup/preflight entrypoints

**Files:**
- Create: `scripts/dev/setup.sh`
- Create: `scripts/dev/setup.ps1`
- Create: `scripts/dev/tests/setup-smoke.sh`
- Create: `scripts/dev/tests/setup-smoke.ps1`
- Create: `scripts/dev/README.md`

**Interfaces:** Both entrypoints provide equivalent preflight/report-only behavior by default and explicit UI package installation (`--install-ui` / `-InstallUi`) using `npm ci --prefix src-ui` only after confirmation. OS package installation is not automated.

- [x] **Step 1: Define smoke cases before implementation** for both shells: missing Node, supported Node versions, too-old Node, missing Rust/cargo, invalid flags, default report-only behavior, and refusal/cancel path. Stub commands through a temporary `PATH`; assert default mode never installs.
- [x] **Step 2: Implement Bash setup** using macOS/Linux-compatible Bash features; normalize version parsing; confirm repository root and lockfile; invoke only the locked UI install after explicit opt-in and confirmation.
- [x] **Step 3: Implement PowerShell setup** with equivalent checks, modes, messages, and safe failure; require no PowerShell modules for preflight. Static review completed; runtime execution is pending because PowerShell is unavailable in this sandbox.
- [x] **Step 4: Document invocation and exact side effects** in `scripts/dev/README.md`, including which project-local files are created by opt-in installation and which native OS prerequisites still require official manual steps.
- [ ] **Step 5: Verify** through owner-run smoke tests; permitted static checks include Bash syntax and PowerShell parsing if available. Bash syntax checks and the mocked Bash smoke suite passed (22 assertions, 11 invocations). PowerShell parsing and its smoke suite remain pending because neither `pwsh` nor Windows PowerShell is installed here. No real install, app, admin/sudo, Docker, credential, or database operation was performed.

### Task 5: Add concise agent instructions and focused project-local skills

**Files:**
- Create: `AGENTS.md`
- Create: `skills/repo-orientation/SKILL.md`
- Create: `skills/hims-domain-change/SKILL.md`
- Modify: `README.md` if an agent-guidance link is useful

**Interfaces:** Consumes the approved map, canonical docs, setup instructions, and repository policy; produces a short agent index. The two focused project-local skill files are deferred by the owner.

- [x] **Step 1: Define the instruction checklist**: link to real source-of-truth docs; state modular monolith/MFE distinctions; protect PHI/secrets; gate source/schema/API moves; require evidence; prohibit silent issue closures and `main` changes.
- [x] **Step 2: Resolve the skill-authoring utility access conflict before creating skills.** Owner deferred both skill files and authorized `AGENTS.md` only; no external authoring files or utilities were accessed.
- [x] **Step 3: Write `AGENTS.md`** as a concise routing/index file, not a duplicate manual; define safe repo exploration, source-of-truth links, ownership, verification, and ask-first boundaries.
- [x] **Step 4: Deferred by owner.** Do not create the two repo-local skill files in this phase.
- [x] **Step 5: Validate** only by the authorized method; check metadata/links and review AGENTS against each documented entrypoint. Expected: no placeholders, irrelevant imported skills, or duplicated long-form docs.

### Task 6: Add documentation/setup checks to CI after exact plan approval

**Files:**
- Create: `scripts/dev/tests/docs-smoke.sh`
- Modify: `.github/workflows/ci.yml`
- Modify: `CONTRIBUTING.md`
- Modify: `README.md`

**Interfaces:** Consumes finalized docs/setup scripts; produces a small deterministic documentation/setup check while leaving existing frontend and native jobs intact.

- [x] **Step 1: Define the documentation smoke test** to check only local Markdown links and required files; it must not interpret or execute commands found in documentation.
- [x] **Step 2: Clarify contributor onboarding** with exact setup and owner-run validation commands, lockfile state, optional installation behavior, and protected-data handling.
- [x] **Step 3: After this plan is approved, add the smallest CI step** for docs/setup checks. Do not change app test jobs, action pins, permissions, release triggers, or dependencies; request separate approval for any deviation.
- [x] **Step 4: Inspect the full workflow diff**. Exact check: `bash scripts/dev/tests/docs-smoke.sh`; expected output reports the required-file count and Markdown-file count with “passed”. The local run passed for 12 required files and 15 canonical Markdown files. Generated/sample Markdown under `public/assets/aistudio/` is excluded because its bundled links are stale and it is not canonical project documentation. Existing frontend/native CI jobs are unchanged.

### Task 7: Final review and owner-run regression verification

**Files:** Only files explicitly listed in approved tasks above.

- [x] **Step 1: Review the full diff** for scope, naming, broken links, secrets/PHI, duplicate docs, unsupported security/completion claims, and unplanned changes. No application source or unapproved skills were added; `git diff --check` is rerun after the metadata whitespace fix.
- [x] **Step 2: Run only permitted static checks** such as `git diff --check`, local link checks implemented inside the repo, and script parse checks. Application build/test commands were not run.
- [x] **Step 3: Provide exact owner-run UI and Rust commands**; owner authorized commit/push with frontend and Rust results recorded as unverified. No application checks are claimed to pass.
- [x] **Step 4: Report every unrun or failed check**; PowerShell parsing/smoke and frontend/Rust checks remain unrun. No unrelated application changes were made.
- [ ] **Step 5: Create small, conventional commits** for independently reviewed increments only after the required owner-run checks/results are reconciled; inspect staged contents and ensure no secrets/PHI are included.
- [ ] **Step 6: Commit and push** only after verifying available checks and documenting owner-run application checks still pending. Fetch latest `origin/main`; push normally only if the current branch can safely fast-forward `main`. Stop if remote divergence, protection, or authentication prevents it; never force-push or silently switch to a PR.

## Proposed owner-run application verification

The current contribution policy requires the repository owner to execute these application commands and return the output; the implementation agent must not run them directly:

```bash
npm --prefix src-ui ci
npm --prefix src-ui run typecheck
npm --prefix src-ui run test
npm --prefix src-ui run build
(cd src-tauri && cargo fmt --all -- --check)
(cd src-tauri && cargo clippy --all-targets -- -D warnings)
(cd src-tauri && cargo test)
```

This checkout has no `src-tauri/Cargo.lock`; the contributor guide therefore specifies plain `cargo test`. CI uses `--locked` only if that lockfile exists. These application checks have not been run here; collect owner-run results before treating them as passing. Keep the root React/Vite app separate from the default Tauri regression gate until its role is confirmed.

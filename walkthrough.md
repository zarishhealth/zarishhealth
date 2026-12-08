# Security & Go-Live Verification Summary (`walkthrough.md`)

**Scope Reviewed & Hardened**: Native Rust Core (`src-tauri/`, 34 domain modules), Web Standards Shell & 30 Feature MFEs (`src-ui/`, 31 ESM bundles), 9 Operational Config Packs, 25 Bilingual Form Schemas (`config/forms/`), and GitHub Actions CI/CD Workflows.

## Go-Live Hardening & Security Controls Implemented

| Area | Primary Location | Control / Remediation | Status |
| --- | --- | --- | --- |
| Local Database Encryption at Rest | `src-tauri/Cargo.toml`, `src-tauri/src/db/mod.rs` | Enabled bundled **SQLCipher AES-256** (`bundled-sqlcipher-vendored-openssl`, `cipher_compatibility = 4`) with 256-bit master keys stored in OS Credential Vault (`keyring-rs`) or `ZARISH_DB_KEY_HEX` and zeroized in memory (`zeroize`). | Verified in Rust E2E test (`security_enforces_lockout_rbac_and_sqlcipher_encryption`) |
| Portable Backup Export from SQLCipher | `src-tauri/src/workers/gdrive_backup.rs` | Exports portable decrypted snapshot via `sqlcipher_export` before compressing and encrypting client-side into `AES-256-GCM` `.zhbak` archives with SHA-256 integrity checks. | Implemented |
| Non-PHI OPFS Browser Storage Isolation | `src-ui/src/db-wasm/sqlite-worker.ts`, `client.ts`, `src-ui/src/shell/main.ts` | Separated persistent OPFS (`/zarish-nonphi-reference.sqlite3` — non-PHI `ICD-11`/`SNOMED`/`LOINC` only) from volatile `:memory:` PHI search cache (`phiMemDb`), automatically wiped via `clearPhiCache()` on logout and user switch. | Verified via Vitest (`security-boundaries.test.ts`) |
| Offline Credential Strength & Brute-Force Lockout | `src-tauri/migrations/0002_go_live_hardening_and_hierarchy.sql`, `src-tauri/src/domains/platform/auth.rs`, `identity.rs` | Enforced minimum secret length (6 chars field staff, 10 chars admins) and 5-attempt exponential lockout (`1m -> 5m -> 15m -> 60m`) persisted in `failed_login_attempts` / `locked_until`. | Verified in Rust E2E test |
| 11-Role RBAC/ABAC Matrix & Site Isolation | `config/rbac-policies.seed.json`, `src-tauri/src/domains/platform/rbac.rs`, `src-tauri/src/api/mod.rs` | Seeded least-privilege policies for all 11 roles, pinned server-side `actor_uid` to `session.user_uid`, enforced `enforce_site_scope` and `enforce_admin_role`, and logged `PHI_*` reads to SHA-256 hash-chained `audit_ledger`. | Verified in Rust E2E & Vitest suites |
| Zero Web Storage (`localStorage`/`sessionStorage`) | `src-ui/src/**` | Eliminated all `localStorage` and `sessionStorage` calls across the shell and all 30 feature MFEs; Bearer tokens stay strictly in JS memory. | Verified statically in `security-boundaries.test.ts` |
| Safe DOM Rendering & Strict CSP | `src-ui/src/**`, `src-tauri/tauri.conf.json` | Safe DOM node creation + `.textContent` for untrusted route/patient/conflict data; strict Tauri CSP (`script-src 'self'; object-src 'none'; frame-ancestors 'none'`). | Verified |
| Path-Confined Attachments & Backups | `src-tauri/src/domains/platform/files.rs`, `src-tauri/src/api/mod.rs` | Blocked `..` traversal and root path escapes via canonicalized containment inside `sandbox_root` and `backup_staging_dir`. | Verified in Rust E2E test |
| Cold-Chain Quarantine Safety | `src-tauri/src/domains/erp/inventory.rs` | `allocate_fefo_batch` excludes `is_quarantined = 1` batches; temperature excursions outside `+2°C..+8°C` automatically quarantine affected lots. | Implemented + unit test |
| Hardened Supply-Chain CI/CD | `.github/workflows/ci.yml`, `.github/workflows/build-release.yml`, `.github/dependabot.yml` | SHA-pinned all GitHub Actions, enforced least-privilege `permissions: contents: read`, strict `npm ci` & `cargo test --locked`, `if-no-files-found: error`, and generated `SHA256SUMS.txt` release checksums. | Verified |

## Automated Verification Coverage

1. **Frontend & Config Verification (`npm --prefix src-ui run test`, `typecheck`, `build`)**:
   - `tests/config-validation.test.ts`: Validates all 9 operational config packs, 10-column CPI Bangladesh Admin 0–5 + Camp/Block/Sub-Block parent-child links & 1:1 Camp=Site mappings, 11-role RBAC policies, `importmap.json` (30 feature MFEs + shell), and all 25 bilingual JSON Form Schemas + `manifest.json`.
   - `tests/form-renderer.test.ts`: Exercises DOM rendering of BMI calculations, clinical fever alerts, Bangla (`bn`) localization, WHO ICD-11 badges, cascading Admin 0–5 → Camp → Block → Sub-Block selection with Camp=Site badge, and GS1 DataMatrix `(01)(17)(10)(21)` auto-fill.
   - `tests/security-boundaries.test.ts`: Enforces zero `localStorage`/`sessionStorage` across `src-ui/src/`, verifies non-PHI OPFS worker isolation (`phiDb` in `:memory:` + `clearPhiCache()`), GS1 edge cases, and RBAC separation of duties.
2. **Rust Core Integration Suite (`src-tauri/tests/e2e_workflows.rs` — runs in CI / Rust host)**:
   - `complete_offline_clinic_day_e2e_workflow`: Full offline clinic day from CPI Bangladesh hierarchy seeding through FHIR R5 Patient/Visit/Observation/Encounter/MedicationDispense → closed-loop ERP FEFO deduction → NGO/MEAL KPIs → FHIR R5 Transaction Bundle → AES-256-GCM `.zhbak` backup & restore.
   - `api_security_enforces_site_isolation_path_confinement_and_phi_audit`: Cross-site 403 rejection, actor spoofing prevention, PHI read audit logging, and backup path-traversal rejection.
   - `security_enforces_lockout_rbac_and_sqlcipher_encryption`: Raw SQLCipher header verification, positive/negative RBAC checks, 10-char admin secret check, and 5-attempt lockout verification.
   - `dynamic_cpi_bangladesh_admin0_to_5_and_camp_site_equivalence`: End-to-end traversal from Admin 0 down to Rohingya Camp 4 → Block A → Sub-Block and 1:1 Organization Site (`ZH-BD-SITE-000104`) resolution under Community Partners International (`CPI`).

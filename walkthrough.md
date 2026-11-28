# Security Summary

**Reviewed Files**: 101 (Rust backend domains, Axum/IPC handlers, SQLite migrations, TypeScript shell, 30 MFEs, and configuration schemas)
**Issues Resolved**: 11

### Issues Resolved
| Area | File | Line | What Was Happening | Impact | Status | How It Was Fixed |
|---|---|---|---|---|---|---|
| Browser Session Token Storage | `src-ui/src/shell/api-client.ts` | 48 | Bearer authentication sessions (`zh_tok_*`) were persisted to `sessionStorage`. | High | Fixed | Removed browser web storage reads/writes so session Bearer tokens live strictly in JavaScript memory inside `ZarishApiClient`. |
| Unencrypted Offline Cache of PHI & Audit Data | `src-ui/src/mfes/` (`workspace-helper.ts`, `zh-mfe-audit-viewer.ts`, `zh-mfe-erp-inventory.ts`, `zh-mfe-hierarchy-manager.ts`, `zh-mfe-queue-board.ts`, `zh-mfe-widget-conditions.ts`, `zh-mfe-widget-medications.ts`, `zh-mfe-immunization.ts`, `zh-mfe-ngo-outreach.ts`) | Multiple | Offline snapshots of patient queues, problem lists, medications, immunizations, outreach notes, and audit rows were written to unencrypted `localStorage`. | High | Fixed | Replaced `localStorage` caches with scoped in-memory `Map` caches, keeping durable offline data confined to the SQLite-WASM OPFS worker and encrypted native `zarish.db`. |
| Unsanitized HTML Rendering | `src-ui/src/shell/main.ts` | 664 | Unmatched URL hash routes (`effectiveRoute`) were interpolated directly into `container.innerHTML`. | High | Fixed | Replaced `innerHTML` string interpolation with explicit DOM node creation (`createElement` + `.textContent`). |
| Unsanitized HTML Rendering | `src-ui/src/mfes/platform/zh-mfe-offline-sync.ts`, `src-ui/src/mfes/ehr/zh-mfe-patient-search.ts`, `src-ui/src/mfes/ngo/zh-mfe-ngo-meal.ts`, `src-ui/src/mfes/platform/zh-mfe-form-builder.ts`, `src-ui/src/mfes/ngo/zh-mfe-ngo-outreach.ts`, `src-ui/src/mfes/ehr/zh-mfe-immunization.ts` | Multiple | Untrusted patient fields, conflict JSON payloads, KPI metrics, schema labels, and server error text were interpolated into HTML strings (`innerHTML`). | High | Fixed | Converted all dynamic renders in those MFEs to safe DOM element creation with `.textContent` and `.value` property assignments. |
| Cross-Site Tenant Access on Write Endpoints | `src-tauri/src/api/mod.rs` & `src-tauri/src/api/ipc.rs` | 170 | Authenticated HTTP and Tauri IPC write handlers forwarded client-supplied `site_uid` values without verifying they matched the caller's session site. | High | Fixed | Added `enforce_site_scope(&session, target_site_uid)` across all EHR, ERP, NGO, and sync write endpoints (allowing cross-site overrides only for `SUPER_ADMIN`). |
| Client-Supplied Actor Attribution | `src-tauri/src/api/mod.rs` & `src-tauri/src/api/ipc.rs` | 995 | Write handlers accepted `actor_uid`, `practitioner_uid`, `prescriber_uid`, `dispenser_uid`, `chw_uid`, and `assessor_uid` directly from request JSON payloads. | High | Fixed | Overwrote all actor attribution fields server-side with `session.user_uid` derived from the verified Bearer/IPC session. |
| Unprivileged Backup & Audit Scope Access | `src-tauri/src/api/mod.rs` & `src-tauri/src/api/ipc.rs` | 863, 915 | Non-admin clinic users could trigger encrypted backup exports/restores and query audit ledger entries across other clinic sites. | High | Fixed | Added `enforce_admin_role(&session)` to backup export/restore routes and pinned non-`SUPER_ADMIN` audit log queries to `session.site_uid`. |
| Unconfined Backup Archive & Restore Paths | `src-tauri/src/api/mod.rs` & `src-tauri/src/api/ipc.rs` | 868, 900 | `archive_name`, `target_db_path`, and `target_attachments_dir` were joined directly onto filesystem paths without blocking directory traversal or root escapes. | High | Fixed | Added `resolve_confined_backup_path` and `resolve_confined_restore_paths` enforcing clean basename rules, rejecting `..` and root prefixes, and canonicalizing inside `backup_staging_dir`. |
| Patient PHI Read Audit Gaps | `src-tauri/src/api/mod.rs` & `src-tauri/src/api/ipc.rs` | 1005, 1065 | Searching patients and reading encounter, observation, problem list, medication, and imaging lists did not record `PHI_*` events in `audit_ledger`. | Medium | Fixed | Added canonical UID validation and `AuditService::log_phi_access` recording across all patient-scoped search and clinical list endpoints in both HTTP and IPC layers. |
| Development Bundler Tooling Dependency | `src-ui/package-lock.json` | — | Read-only dependency audit reported 2 dev-only advisories in `vite` / `esbuild` (`esbuild <=0.24.2`, dev server request handling). | Low | Needs Follow-Up | Build-time only (`src-ui` compiles to static ESM embedded via `rust-embed`, with zero Node.js/Vite shipped in production). Upgrade `vite` to `8.x` / latest `esbuild` in a dedicated build-config update when ready. |

### Safeguards Verified
| Area | File | How It's Protected |
|---|---|---|
| Offline Authentication & Hashing | `src-tauri/src/domains/platform/auth.rs` | Passwords and PINs are hashed per-user using Argon2id with cryptographic salts (`OsRng`), and session tokens (`zh_tok_*`) are opaque 256-bit random tokens held in backend memory with TTL enforcement. |
| Parameterized Database Queries | `src-tauri/src/db/`, `src-tauri/src/domains/**` | Every SQLite query uses `sqlx` bind parameters (`?1`, `?2`, ...); zero dynamic SQL string interpolation exists. |
| Sandboxed Clinical Attachments | `src-tauri/src/domains/platform/files.rs` | Enforces 50 MiB limit, strips directory components in `sanitize_filename`, and canonicalizes resolved paths to verify containment within `sandbox_root` alongside SHA-256 checksum verification. |
| Zero-Knowledge Backup Encryption | `src-tauri/src/workers/gdrive_backup.rs` | Derives 256-bit keys from clinic passphrases via Argon2id, encrypts compressed SQLite `VACUUM INTO` snapshots + attachments using AES-256-GCM with fresh 96-bit nonces, and verifies outer & inner SHA-256 digests on restore. |
| Cryptographic Audit Integrity | `src-tauri/src/domains/platform/audit.rs` | Appends immutable events to `audit_ledger` chained with sequential SHA-256 hashes (`prev_hash` + metadata + `lamport_clock`), verifiable via `AuditService::verify_hash_chain`. |
| Strict Tauri WebView CSP & Loopback CORS | `src-tauri/tauri.conf.json`, `src-tauri/src/api/mod.rs` | Blocks inline scripts and third-party framing (`script-src 'self'; object-src 'none'; frame-ancestors 'none'`), and restricts Axum CORS strictly to localhost/Tauri origins with explicit `Authorization`/`Content-Type` headers. |

---

## PoC Verification

### 1. Cross-Site Tenant Escalation & Actor Spoofing Blocked
#### Summary
| Field | Value |
|---|---|
| Issue Type | Missing Tenant Scope & Trusted Client Actor Attribution |
| Impact | High |
| Affected File | `src-tauri/src/api/mod.rs:170`, `src-tauri/src/api/mod.rs:987`, `src-tauri/src/api/ipc.rs:585` |
| Test Scenario | `NURSE` authenticated at `ZH-BD-SITE-000104` submits `POST /api/v1/ehr/patients` targeting `site_uid: "ZH-BD-SITE-000107"` and `actor_uid: "ZH-BD-USER-999999"`. |

#### How It Was Fixed
Added `enforce_site_scope(&session, &req.site_uid)` to reject cross-site writes unless `session.role_code == "SUPER_ADMIN"`, and pinned actor fields (`actor_uid`, `practitioner_uid`, `prescriber_uid`, `dispenser_uid`, `chw_uid`, `assessor_uid`) directly to `session.user_uid` before calling domain services.

#### Step-by-Step Trace
| Step | What Happens in the Code | Outcome |
|---|---|---|
| 1 | `BearerSession` validates `Authorization: Bearer zh_tok_...` at `src-tauri/src/api/mod.rs:107` and resolves `session.site_uid = "ZH-BD-SITE-000104"`. | Authenticated principal resolved |
| 2 | Request enters `http_ehr_patient_register` (`src-tauri/src/api/mod.rs:987`) and calls `enforce_site_scope(&session, &req.site_uid)`. | Returns `AppError::Forbidden` -> `403 Forbidden` |
| 3 | Same request with `site_uid = "ZH-BD-SITE-000104"` passes `enforce_site_scope`, and line 993 overwrites `req.actor_uid = session.user_uid.clone()`. | Audit ledger records genuine nurse UID |

#### Conclusion
**Fix Verified** - Verified in `src-tauri/tests/e2e_workflows.rs` (`api_security_enforces_site_isolation_path_confinement_and_phi_audit`): cross-site writes return `403`, and same-site writes record `session.user_uid` in `audit_ledger`.

---

### 2. Backup Archive & Disaster-Recovery Restore Path Traversal Confined
#### Summary
| Field | Value |
|---|---|
| Issue Type | Unconfined Filesystem Path Resolution & Missing Admin Check |
| Impact | High |
| Affected File | `src-tauri/src/api/mod.rs:198`, `src-tauri/src/api/mod.rs:863`, `src-tauri/src/api/ipc.rs:439` |
| Test Scenario | Authenticated caller sends `POST /api/v1/platform/backup/export` with `archive_name: "../../escape.zhbak"`, or `POST /api/v1/platform/backup/restore` with `target_db_path: "/tmp/pwn.db"`. |

#### How It Was Fixed
Added `enforce_admin_role(&session)` restricting backup export/restore to `ADMIN`/`SITE_ADMIN`/`SUPER_ADMIN`, plus `resolve_confined_backup_path` and `resolve_confined_restore_paths` enforcing clean basenames and canonicalized containment inside `backup_staging_dir` and `backup_staging_dir/restores`.

#### Step-by-Step Trace
| Step | What Happens in the Code | Outcome |
|---|---|---|
| 1 | Non-admin user calls `http_backup_export`; `enforce_admin_role(&session)` (`src-tauri/src/api/mod.rs:183`) rejects non-admin roles. | Returns `403 Forbidden` |
| 2 | `SITE_ADMIN` sends `archive_name: "../../escape.zhbak"`; `resolve_confined_backup_path` (`src-tauri/src/api/mod.rs:209`) detects `/` and `..` tokens. | Returns `400 Bad Request` |
| 3 | `SITE_ADMIN` calls restore with `/tmp/pwn.db`; `resolve_confined_restore_paths` (`src-tauri/src/api/mod.rs:255`) rejects `Component::RootDir`. | **Handled Safely** |

#### Conclusion
**Fix Verified** - Neither unprivileged staff nor admin traversal inputs can read or write backup files outside `backup_staging_dir`.

---

### 3. URL Hash & Server Payload HTML Injection Prevented
#### Summary
| Field | Value |
|---|---|
| Issue Type | Unsanitized HTML Rendering |
| Impact | High |
| Affected File | `src-ui/src/shell/main.ts:664`, `src-ui/src/mfes/platform/zh-mfe-offline-sync.ts`, `src-ui/src/mfes/ehr/zh-mfe-patient-search.ts` |
| Test Scenario | Navigating to `#/invalid<img src=x onerror=alert(1)>` or rendering a sync conflict JSON containing `<script>` / `onerror=` strings. |

#### How It Was Fixed
Replaced all template-interpolated `.innerHTML` writes containing route strings, patient attributes, conflict JSON, KPI labels, schema fields, or backend error text with `document.createElement(...)` and `.textContent` / `.value` DOM property bindings.

#### Step-by-Step Trace
| Step | What Happens in the Code | Outcome |
|---|---|---|
| 1 | Router resolves hash `#/invalid<img src=x onerror=alert(1)>` into `mountRoute` (`src-ui/src/shell/main.ts:647`). | Unmatched route branch entered |
| 2 | `src-ui/src/shell/main.ts:672` sets `pathMeta.textContent = effectiveRoute` instead of `.innerHTML`. | Browser treats markup characters as literal text |
| 3 | Conflict inspector (`zh-mfe-offline-sync.ts`) sets `pre.textContent = JSON.stringify(...)`. | **Handled Safely** |

#### Conclusion
**Fix Verified** - Untrusted URL fragments and server payloads cannot instantiate executable HTML nodes or event handlers anywhere in `src-ui`.

---

### 4. Browser Web Storage Hardened for Tokens & PHI
#### Summary
| Field | Value |
|---|---|
| Issue Type | Persistent Browser Storage of Session Credentials & Patient Data |
| Impact | High |
| Affected File | `src-ui/src/shell/api-client.ts:48`, `src-ui/src/mfes/ehr/*`, `src-ui/src/mfes/ngo/*`, `src-ui/src/mfes/_shared/workspace-helper.ts` |
| Test Scenario | Inspecting `window.localStorage` and `window.sessionStorage` after login and browsing patient search, waiting queue, medications, conditions, immunizations, outreach, and audit logs. |

#### How It Was Fixed
Removed `sessionStorage` token storage from `ZarishApiClient` (retaining Bearer tokens strictly in JS memory) and replaced all `localStorage` caches across MFEs with scoped in-memory `Map` caches.

#### Step-by-Step Trace
| Step | What Happens in the Code | Outcome |
|---|---|---|
| 1 | `apiClient.setSession(session)` updates `this.session` in memory (`src-ui/src/shell/api-client.ts:52`) without calling `sessionStorage.setItem`. | Bearer token stays out of Web Storage |
| 2 | EHR/NGO/ERP/Audit MFEs cache offline UI snapshots exclusively in module-scoped `Map` objects. | Static grep confirms 0 `localStorage`/`sessionStorage` calls in `src-ui/src/` |

#### Conclusion
**Fix Verified** - Zero session tokens or unencrypted PHI snapshots persist in `localStorage` or `sessionStorage`.

---

### 5. Complete Patient PHI Read Audit Trail Enforced
#### Summary
| Field | Value |
|---|---|
| Issue Type | Missing Read Access Audit Logging on Clinical Endpoints |
| Impact | Medium |
| Affected File | `src-tauri/src/api/mod.rs:1013-1220`, `src-tauri/src/api/ipc.rs:612-860` |
| Test Scenario | Authenticated clinician requests `GET /api/v1/ehr/patients/{uid}/encounters` or `GET /api/v1/ehr/patients?q=Ayesha`. |

#### How It Was Fixed
Validated patient UID format via `CanonicalUid::parse` and invoked `AuditService::log_phi_access` for patient search and encounter, observation, problem list, medication, and imaging list handlers in both HTTP and Tauri IPC layers.

#### Step-by-Step Trace
| Step | What Happens in the Code | Outcome |
|---|---|---|
| 1 | `http_ehr_encounter_list` validates `&uid` with `CanonicalUid::parse` and fetches site-scoped encounters (`src-tauri/src/api/mod.rs:1077`). | Queries parameterized SQLite |
| 2 | `AuditService::log_phi_access` appends a SHA-256 hash-chained `PHI_ENCOUNTER_LIST` row attributed to `session.user_uid`. | **Handled Safely** |

#### Conclusion
**Fix Verified** - Patient searches and every patient-scoped clinical read list append tamper-evident SHA-256 entries to `audit_ledger`.

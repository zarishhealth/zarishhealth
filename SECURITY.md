# Security Policy — Zarish Health Ecosystem

## Supported Releases

| Version | Supported |
| ------- | --------- |
| `0.2.x` (Go-Live Hardened) | Yes |
| `< 0.2.0` | No — upgrade immediately for SQLCipher at-rest encryption and offline auth lockout |

## Security Architecture Summary

Zarish Health processes Protected Health Information (PHI) and vulnerable beneficiary records in disconnected humanitarian and primary-care clinics. Our non-negotiable security controls include:

1. **Encrypted Local Database (`SQLCipher` AES-256)**: `zarish.db` is encrypted at rest using bundled SQLCipher (`cipher_compatibility = 4`) with 256-bit master keys provisioned in the native OS Credential Vault (`keyring-rs`) or injected via `ZARISH_DB_KEY_HEX` for headless nodes.
2. **Non-PHI Browser Storage Isolation**: Browser OPFS (`SQLite-WASM`) stores **only** non-PHI reference dictionaries (`ICD-11`, `SNOMED CT GPS`, `LOINC`, UI form configs). Patient and beneficiary search caches live strictly in volatile in-memory `:memory:` SQLite inside a Web Worker and are wiped immediately on logout or user switch (`clearPhiCache()`).
3. **Offline Authentication & Brute-Force Protection**: Credentials are hashed with Argon2id (6-char minimum for field staff, 10-char minimum for administrators). Five consecutive failed login attempts trigger exponential lockout (`1m -> 5m -> 15m -> 60m`).
4. **11-Role RBAC/ABAC & Site Isolation**: Every API call is authenticated via Bearer token, pinned to `session.user_uid`, restricted to the active site/camp (`site_uid`), and checked against `config/rbac-policies.seed.json`.
5. **Tamper-Evident Audit Ledger**: All PHI reads and mutations write to an append-only SHA-256 hash-chained `audit_ledger` enforced by SQLite triggers (`BEFORE UPDATE` / `BEFORE DELETE` raise abort).
6. **Zero-Knowledge Backups**: `.zhbak` disaster-recovery bundles are exported via SQLCipher portable snapshots, compressed, and encrypted client-side with `AES-256-GCM` + Argon2id key derivation and verified via `SHA-256`.

## Reporting a Vulnerability

**Do not open public GitHub issues for security vulnerabilities or PHI leakage risks.**

- Report privately using GitHub Security Advisories (`Security -> Advisories -> Report a vulnerability`) or email `security@zarishhealth.org`.
- Include reproduction steps, affected component (`src-tauri/`, `src-ui/`, `config/`), and potential PHI or tenant-isolation impact.
- We acknowledge reports within **24 hours** and target coordinated remediation within **7 days** for critical/high findings.

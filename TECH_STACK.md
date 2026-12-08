# Zarish Health Technology Stack & Interoperability Standards (`TECH_STACK.md`)

## 1. Native Backend & Storage (`src-tauri/`)

| Layer | Technology | Rationale |
| --- | --- | --- |
| Language & Runtime | **Rust (Edition 2021)** + **Tokio** | Memory safety, zero garbage collection pauses, single static native binary |
| Application Shell | **Tauri v2** | Native OS WebView + IPC on Linux, Windows, macOS, Android, iOS without Electron bloat |
| Embedded HTTP API | **Axum** (`127.0.0.1:8181`) | Unified local REST API paired with Tauri IPC handlers |
| Encrypted Database | **SQLx + Bundled SQLCipher (`libsqlite3-sys` `bundled-sqlcipher-vendored-openssl`)** | AES-256 encryption at rest + WAL mode + embedded SQL migrations |
| Secrets & Cryptography | `keyring`, `argon2`, `aes-gcm`, `sha2`, `zeroize`, `rand` | OS Credential Vault master keys, Argon2id KDF, AES-256-GCM `.zhbak` backups, SHA-256 audit chain |
| Asset Embedding | `rust-embed` | Compiles all Vite ESM UI bundles directly into the native binary (zero Node.js at runtime) |

## 2. Web Standards Frontend (`src-ui/`)

| Layer | Technology | Rationale |
| --- | --- | --- |
| Markup & Styling | **Semantic HTML5** + **Modular CSS3** (`tokens.css`, `layout.css`, `components.css`) | Sunlight-readable high-contrast field tablet UI, zero inline styles |
| Scripting | **TypeScript (`"strict": true`)** | Type-safe App Shell (`zh-mfe-shell`), Form Engine, and 30 ES Module MFEs |
| Build-Time Bundler | **Vite 5** (ESM output) | Compiles `shell/main.js` + 30 `mfes/**/*.js` bundles at build time only |
| Reference Cache Worker | **`@sqlite.org/sqlite-wasm`** | Persistent OPFS for non-PHI terminologies (`ICD-11`, `SNOMED`, `LOINC`); volatile `:memory:` for PHI search |
| Automated Testing | **Vitest + happy-dom** | Automated verification of Form Engine, GS1 parsing, security boundaries, all 9 config packs, and all 25 form schemas |

## 3. Clinical & Humanitarian Interoperability Standards

- **Diagnoses**: WHO **ICD-11 MMS** (`http://id.who.int/icd/release/11/mms`) with Foundation URIs & ICD-10 crosswalks
- **Clinical Findings / Procedures / Allergies**: **SNOMED CT Global Patient Set (GPS)** (`http://snomed.info/sct`)
- **Observations & Lab Panels**: **LOINC** (`http://loinc.org`) & **UCUM** units (`http://unitsofmeasure.org`)
- **Immunizations**: **CDC CVX** (`http://hl7.org/fhir/sid/cvx`) aligned with Bangladesh EPI schedules
- **Medical Imaging**: **DICOMweb** (`StudyInstanceUID`, `SeriesInstanceUID`, `SOPInstanceUID`)
- **Clinical Data Exchange**: **HL7 FHIR R5** native resource storage + **Bangladesh DGHS BD-Core FHIR R4** projection bridge + **HL7 International Patient Summary (IPS)** bundles
- **Supply Chain & Surveillance**: **GS1 DataMatrix / GS1-128** (`(01)/(17)/(10)/(21)`), **WHO IEHK** kit definitions, **WHO EWARS / DHIS2** weekly syndrome reporting

## 4. Explicitly Prohibited Legacy Infrastructure

Per architectural mandate, Zarish Health **never** includes Dockerfiles, Kubernetes manifests, Helm charts, PostgreSQL/MongoDB/CouchDB servers, Redis, Kafka, Java/JVM backends, Golang servers, or Electron runtimes.

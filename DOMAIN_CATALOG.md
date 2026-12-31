# DOMAIN_CATALOG.md: Zarish Health Modules, Services & Micro-Frontends

This catalog defines the canonical naming conventions, bounded Rust domain modules, and plug-and-play Micro-Frontends (MFEs) for the **Zarish Health** ecosystem. 

All components follow strict prefixing (`zh-` for Zarish Health) and execute natively inside the unified **Rust + Tauri + HTML/CSS/JS/TS** runtime.

---

## 1. Canonical Naming Conventions
* **Micro-Frontend Prefix:** `zh-mfe-<domain>-<feature>` (ES Modules loaded dynamically via `importmap.json`).
* **Embedded Rust Domain Module Prefix:** `zh_core::<domain>::<service>` (Compiled into the single native binary).
* **Canonical Entity UID:** `ZH-{CC}-{TYPE}-{NNNNNN}` (e.g., `ZH-BD-PAT-000842`).

---

## 2. Domain 1: Core Platform & Governance

### 2.1. Embedded Rust Domain Services
| Module Identifier | Responsibility & Bounded Context |
| :--- | :--- |
| `zh_core::platform::auth` | Local-first authentication, offline PIN/biometric unlock, OAuth2 token management. |
| `zh_core::platform::identity` | User profiles, practitioner credentials, and local session keyring integration. |
| `zh_core::platform::hierarchy` | Canonical 5-tier organizational tree (`Organization > Country > Project > Department > Site`). |
| `zh_core::platform::rbac` | Role-Based & Attribute-Based Access Control scoped to site and department levels. |
| `zh_core::platform::reference` | Master reference lists, terminology concepts (ICD-10, LOINC, SNOMED), and geo-boundaries. |
| `zh_core::platform::config` | Feature flags, JSON form schemas, and dynamic MFE `importmap.json` registry. |
| `zh_core::platform::sync` | Tokio background worker orchestrating FHIR R5 transaction bundles and conflict queues. |
| `zh_core::platform::backup` | AES-256-GCM encryption engine and Google Drive OAuth2 backup/restore agent. |
| `zh_core::platform::audit` | Immutable, append-only cryptographic audit ledger for PHI access and system events. |
| `zh_core::platform::files` | Local attachment manager for clinical images, lab PDFs, and scanned documents. |

### 2.2. Platform Micro-Frontends (MFEs)
* `zh-mfe-shell` — Core App Shell, navigation bar, organizational context switcher, and offline status badge.
* `zh-mfe-auth` — Offline login, user switching, and Google Drive OAuth2 linking UI.
* `zh-mfe-hierarchy-manager` — Configuration UI for Organization, Country Mission, Project, Department, and Site trees.
* `zh-mfe-admin-console` — User management, RBAC policy assignment, and device provisioning.
* `zh-mfe-form-builder` — Visual drag-and-drop JSON Schema form creator and translator.
* `zh-mfe-offline-sync` — Sync queue monitor, manual sync trigger, and clinical conflict resolution dashboard.
* `zh-mfe-audit-viewer` — Searchable compliance and PHI access audit log viewer.

---

## 3. Domain 2: Electronic Health Records (EHR & Clinical)
*All EHR services natively implement **HL7 FHIR R5** resource schemas in Rust.*

### 3.1. Embedded Rust Domain Services
| Module Identifier | FHIR R5 Resource Mapping | Responsibility & Bounded Context |
| :--- | :--- | :--- |
| `zh_core::ehr::patient` | `Patient` | Patient registry, demographic identifiers, biometric linking, and fuzzy deduplication. |
| `zh_core::ehr::visit` | `Encounter` (Class) | Facility check-ins, triage queuing, and active visit tracking. |
| `zh_core::ehr::encounter` | `Encounter` | Clinical consultations, SOAP notes, and provider attribution. |
| `zh_core::ehr::observation` | `Observation` | Vitals capture, anthropometric measurements, and structured clinical findings. |
| `zh_core::ehr::condition` | `Condition`, `AllergyIntolerance` | Active diagnoses, chronic conditions, problem lists, and allergy alerts. |
| `zh_core::ehr::medication` | `MedicationRequest`, `MedicationDispense` | E-prescribing, dosage validation, and pharmacy dispensing linked to inventory. |
| `zh_core::ehr::immunization` | `Immunization` | EPI vaccine schedules, batch tracking, and missed-dose alerts. |
| `zh_core::ehr::lab` | `ServiceRequest`, `DiagnosticReport` | Lab test orders, specimen barcode tracking, and abnormal result flagging. |
| `zh_core::ehr::imaging` | `ImagingStudy` | Radiology orders, ultrasound attachments, and diagnostic summaries. |
| `zh_core::ehr::program` | `CarePlan`, `EpisodeOfCare` | Longitudinal disease programs (HIV, TB, MNCH, NCD, Malnutrition/CMAM). |
| `zh_core::ehr::consent` | `Consent` | Patient data privacy consent capture and data-sharing restrictions. |

### 3.2. EHR Micro-Frontends (MFEs)
* **Patient Management:**
  * `zh-mfe-patient-search` — Instant SQLite-WASM phonetic & ID patient lookup.
  * `zh-mfe-patient-registration` — Configurable registration workflow with real-time duplicate detection.
  * `zh-mfe-patient-chart` — Longitudinal clinical workspace hosting modular clinical widgets.
* **Clinical Widgets & Workflows:**
  * `zh-mfe-widget-vitals` — Point-of-care vitals & BMI/MUAC calculator.
  * `zh-mfe-widget-conditions` — Diagnoses, allergies, and clinical flags banner.
  * `zh-mfe-widget-medications` — Active prescriptions and medication administration history.
  * `zh-mfe-encounter-entry` — Dynamic JSON-driven clinical encounter & SOAP note renderer.
  * `zh-mfe-lab-orders` & `zh-mfe-lab-results` — Lab requisition and result verification screens.
  * `zh-mfe-pharmacy-dispense` — Pharmacist dispensing queue with real-time stock deduction.
  * `zh-mfe-immunization` — Pediatric & maternal vaccination tracker.
  * `zh-mfe-care-programs` — Specialized workflows for HIV, TB, Maternal Health, and Nutrition.
  * `zh-mfe-queue-board` — Triage and consultation waiting room queue manager.

---

## 4. Domain 3: Humanitarian ERP & Supply Chain

### 4.1. Embedded Rust Domain Services
| Module Identifier | Responsibility & Bounded Context |
| :--- | :--- |
| `zh_core::erp::inventory` | Site-level stock ledger, medical batch/lot tracking, FEFO (First-Expired-First-Out) expiry alerts. |
| `zh_core::erp::warehouse` | Multi-warehouse stock transfers, Cold Chain temperature logs, and Goods Received Notes (GRN). |
| `zh_core::erp::procurement` | Purchase Requests (PR), vendor quotes, Purchase Orders (PO), and three-way matching. |
| `zh_core::erp::finance` | Multi-currency site ledger, petty cash vouchers, expense tracking, and donor budget validation. |
| `zh_core::erp::grant` | Donor grant lifecycles, restricted fund tracking, and milestone disbursement rules. |
| `zh_core::erp::hr` | Field staff roster, duty rosters, shift scheduling, leave requests, and attendance logs. |
| `zh_core::erp::fleet` | Ambulance and field vehicle dispatch logs, fuel consumption, and maintenance schedules. |
| `zh_core::erp::asset` | Medical equipment registry, calibration schedules, and site asset tracking. |

### 4.2. ERP Micro-Frontends (MFEs)
* **Supply Chain & Pharmacy Stock:**
  * `zh-mfe-erp-inventory` — Real-time drug and medical supply stock levels with expiry warnings.
  * `zh-mfe-erp-warehouse` — Stock transfers, cold-chain logs, and physical stock count reconciliation.
  * `zh-mfe-erp-procurement` — Requisition forms, PO approvals, and goods receipt workflows.
* **Finance & Grants:**
  * `zh-mfe-erp-finance` — Petty cash management, expense vouchers, and site budget burn-rate charts.
  * `zh-mfe-erp-grants` — Donor grant compliance and milestone reporting dashboards.
* **Human Resources & Fleet:**
  * `zh-mfe-erp-hr` — Staff directory, shift schedules, and leave management.
  * `zh-mfe-erp-fleet` — Ambulance dispatch and field logistics tracker.

---

## 5. Domain 4: NGO Beneficiary, Community Outreach & MEAL

### 5.1. Embedded Rust Domain Services
| Module Identifier | Responsibility & Bounded Context |
| :--- | :--- |
| `zh_core::ngo::beneficiary` | Household registration, vulnerability scoring, and non-clinical aid distribution tracking. |
| `zh_core::ngo::outreach` | Community Health Worker (CHW) mobile home-visit logs and community referrals. |
| `zh_core::ngo::assessment` | Geo-tagged rapid needs assessments and household survey ingestion. |
| `zh_core::ngo::meal` | Monitoring, Evaluation, Accountability & Learning (MEAL) indicator aggregation engine. |
| `zh_core::ngo::sitrep` | Automated Situation Report (SitRep) and disease outbreak early-warning generator. |

### 5.2. NGO & MEAL Micro-Frontends (MFEs)
* `zh-mfe-ngo-beneficiary` — Household registry and relief distribution tracker.
* `zh-mfe-ngo-outreach` — Mobile-first CHW community visit and referral workspace.
* `zh-mfe-ngo-assessments` — Offline field survey and rapid needs assessment runner.
* `zh-mfe-ngo-meal` — Donor logframe indicators, epidemiological charts, and automated SitRep composer.

---

## 6. Ecosystem Summary Matrix

| Domain Category | Embedded Rust Services | Plug-and-Play MFEs | Primary Offline Storage |
| :--- | :--- | :--- | :--- |
| **Core Platform** | 10 | 7 | `zarish.db` + OS Keyring |
| **EHR & Clinical (FHIR R5)** | 11 | 12 | `zarish.db` + SQLite-WASM |
| **Humanitarian ERP** | 8 | 7 | `zarish.db` |
| **NGO & MEAL** | 5 | 4 | `zarish.db` + SQLite-WASM |
| **TOTAL ECOSYSTEM** | **34 Bounded Modules** | **30 Modular MFEs** | **Unified Single Binary** |

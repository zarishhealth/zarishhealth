# Zarish Health Domain & Micro-Frontend Catalog (`DOMAIN_CATALOG.md`)

## Part A — 34 Rust Bounded Domain Modules (`src-tauri/src/domains/`)

### 1. Platform Core (`zh_core::platform::*` — 10 modules)
| Module | Responsibility |
| --- | --- |
| `auth` | Argon2id offline authentication, 6/10-char secret validation, 5-attempt exponential lockout, 256-bit opaque session tokens |
| `identity` | Practitioner & clinic staff directory with FHIR `Practitioner` metadata |
| `rbac` | 11-role RBAC/ABAC policy matrix (`config/rbac-policies.seed.json`) with `site_uid` & `department_uid` enforcement |
| `hierarchy` | 5-tier organizational tree, `deployment_profiles`, 10-column `hierarchy_nodes` (Admin 0–5 + Camp/Block/Sub-Block), and 1:1 Camp=Site resolution |
| `audit` | Tamper-evident append-only SHA-256 hash-chained `audit_ledger` & PHI read logging |
| `sync` | Lamport-clocked `sync_event_queue` state machine (`PENDING`, `SYNCED`, `CONFLICT`) & side-by-side resolution |
| `forms` | JSON Schema 2020-12 form registry seeding and runtime live retrieval for all 25 operational forms |
| `reference` | Bilingual `WHO ICD-11 MMS`, `SNOMED CT GPS`, and `LOINC/UCUM` terminology catalog |
| `config` | `importmap.json` validation and site feature flag evaluation |
| `files` | Path-confined 50 MiB clinical attachment sandbox with SHA-256 verification |

### 2. EHR & Clinical (`zh_core::ehr::*` — 11 modules)
| Module | HL7 FHIR R5 / Clinical Standard Coverage |
| --- | --- |
| `patient` | FHIR R5 `Patient`, phonetic + identifier deduplication, biometric hash linking |
| `visit` | Facility check-in, emergency triage acuity scoring (`RED`/`ORANGE`/`YELLOW`/`GREEN`), live waiting room queue |
| `encounter` | FHIR R5 `Encounter`, SOAP clinical notes, WHO ICD-11 primary/secondary diagnoses |
| `observation` | FHIR R5 `Observation` (`LOINC` vitals, `SpO2 59408-5`, BMI, MUAC, abnormal range flagging) |
| `condition` | FHIR R5 `Condition` & `AllergyIntolerance`, chronic problem lists, drug-allergy cross-checking |
| `medication` | FHIR R5 `MedicationRequest` & `MedicationDispense`; emits `MedicationDispensed` for real-time FEFO inventory deduction |
| `immunization` | FHIR R5 `Immunization`, Bangladesh EPI pediatric/maternal schedules (`CVX`), vaccine lot tracking |
| `lab` | FHIR R5 `ServiceRequest` & `DiagnosticReport`, specimen barcodes, critical value flagging |
| `imaging` | FHIR R5 `ImagingStudy` with DICOMweb `Study`/`Series`/`SOP` Instance UIDs & SNOMED body site codes |
| `program` | Longitudinal care enrollment (ANC, PNC, CMAM Nutrition, TB/DOTS, HIV/ART, NCD Hypertension/Diabetes) |
| `referral` | Inter-facility referral routing (`ServiceRequest`) with HL7 IPS summary generation |

### 3. Humanitarian ERP (`zh_core::erp::*` — 8 modules)
| Module | Responsibility |
| --- | --- |
| `inventory` | Site stock ledger, GS1 DataMatrix `(01)(17)(10)(21)` parsing, FEFO allocation excluding quarantined cold-chain lots |
| `warehouse` | Inter-site transfer waybills, GRNs, WHO IEHK kit unpacking, `+2°C to +8°C` cold-chain excursion logs |
| `procurement` | `PurchaseRequest -> RFQ -> PurchaseOrder -> GRN` lifecycle with synchronous grant/finance budget pre-checks |
| `finance` | Multi-currency site ledger (`BDT`/`USD`), petty cash vouchers, donor burn-rate metrics |
| `grant` | Donor grant agreements, restricted budget lines, milestone disbursement controls |
| `hr` | Field staff directory, shift rosters, attendance logs, leave approvals |
| `fleet` | Ambulance & field vehicle dispatch, odometer/fuel logs, maintenance schedules |
| `asset` | Biomedical equipment registry, serial tracking, calibration schedules |

### 4. NGO Beneficiary & MEAL (`zh_core::ngo::*` — 5 modules)
| Module | Responsibility |
| --- | --- |
| `beneficiary` | Household enrollment, UNHCR/Camp/Block/Sub-Block linkage, vulnerability scoring |
| `outreach` | CHW home visits, GPS coordinates, community-to-clinic referrals |
| `assessment` | Dynamic JSON Schema household & WASH/shelter vulnerability surveys |
| `aid` | Aid & voucher distribution logs with duplicate-pickup safeguards |
| `meal` | Automated MEAL indicator aggregation & WHO EWARS weekly epidemic threshold alerts |

---

## Part B — App Shell + 30 Feature Micro-Frontends (`src-ui/src/`)

- **Host Shell (1)**: `zh-mfe-shell` (`src-ui/src/shell/main.ts`)
- **Platform Feature MFEs (6)**: `zh-mfe-auth`, `zh-mfe-hierarchy-manager`, `zh-mfe-admin-console`, `zh-mfe-form-builder`, `zh-mfe-offline-sync`, `zh-mfe-audit-viewer`
- **EHR & Clinical MFEs (13)**: `zh-mfe-patient-search`, `zh-mfe-patient-registration`, `zh-mfe-patient-chart`, `zh-mfe-widget-vitals`, `zh-mfe-widget-conditions`, `zh-mfe-widget-medications`, `zh-mfe-encounter-entry`, `zh-mfe-lab-orders`, `zh-mfe-lab-results`, `zh-mfe-pharmacy-dispense`, `zh-mfe-immunization`, `zh-mfe-care-programs`, `zh-mfe-queue-board`
- **Humanitarian ERP MFEs (7)**: `zh-mfe-erp-inventory`, `zh-mfe-erp-warehouse`, `zh-mfe-erp-procurement`, `zh-mfe-erp-finance`, `zh-mfe-erp-grants`, `zh-mfe-erp-hr`, `zh-mfe-erp-fleet`
- **NGO & MEAL MFEs (4)**: `zh-mfe-ngo-beneficiary`, `zh-mfe-ngo-outreach`, `zh-mfe-ngo-assessments`, `zh-mfe-ngo-meal`

**Total Compiled ESM Bundles**: `1` Host Shell + `30` Feature MFEs = **`31` ES Module entry points**.

---

## Part C — 25 Bilingual Form Schemas (`config/forms/manifest.json`)

- **EHR Clinical (13)**: `patient-registration`, `clinical-triage`, `vitals-capture`, `opd-consultation-soap`, `anc-maternal-visit`, `pnc-neonatal-check`, `cmam-nutrition-screen`, `epi-immunization-record`, `lab-order-requisition`, `lab-result-verification`, `imaging-study-dicom`, `chronic-ncd-tb-hiv-followup`, `condition-allergy-consent`
- **Humanitarian ERP (7)**: `erp-gs1-stock-intake-grn`, `erp-iehk-kit-breakdown`, `erp-cold-chain-log`, `erp-warehouse-transfer-waybill`, `erp-purchase-requisition`, `erp-petty-cash-voucher`, `erp-fleet-asset-dispatch`
- **NGO & MEAL (5)**: `beneficiary-household-enrollment`, `household-assessment`, `chw-home-visit-referral`, `aid-distribution-log`, `ewars-surveillance-sitrep`

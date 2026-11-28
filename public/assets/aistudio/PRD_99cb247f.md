# Product Requirement Document (PRD)

## Project Title: Zarish Health Ecosystem
**Version:** 2.0 (Enterprise EHR + Humanitarian ERP + NGO Field Operations)  
**Status:** Approved Baseline Specification  
**Architecture Alignment:** 34 Bounded Rust Domain Modules / 30 Plug-and-Play Micro-Frontends  

---

## 1. Product Overview & Purpose

### 1.1 Problem Statement
Humanitarian health missions, rural clinics, and NGO field operations suffer from severe operational fragmentation:
* **Disconnected Silos:** Clinical teams use one tool for patient records, pharmacists use spreadsheets for drug stock, finance teams track donor grants separately, and community health workers carry paper forms.
* **Fragile Connectivity:** Cloud-dependent EHR and ERP platforms freeze or lose data during frequent internet blackouts in remote camps and rural health posts.
* **Heavy Infrastructure Overhead:** Existing open-source platforms requiring Docker, Kubernetes, JVMs, or local server rooms demand dedicated DevOps engineers that field sites cannot sustain.
* **Rigid Workflows:** Modifying clinical triage forms, donor indicators, or supply chain approvals often requires expensive custom software engineering.

### 1.2 Product Vision
**Zarish Health** unifies **Electronic Health Records (EHR)**, **Humanitarian ERP (Inventory, Procurement, Finance, HR, Fleet)**, and **NGO Beneficiary/MEAL Operations** into a single, sovereign, open-source platform. 

Built on a zero-dependency **Rust + Tauri v2 + HTML/CSS/JS/TS + SQLite-WASM** architecture, Zarish Health installs via a simple double-click (or mobile `.apk`/`.ipa` sideload), executes 100% offline on low-spec devices, and synchronizes seamlessly across a 5-tier organizational hierarchy (`Organization > Country > Project > Department > Site`) using **HL7 FHIR R5** and encrypted cloud backups.

---

## 2. Target User Personas

| Persona | Organizational Tier | Primary Modules Used | Core Needs & Pain Points |
| :--- | :--- | :--- | :--- |
| **Dr. Elena Vance** | Site (Field Clinic) | EHR (`zh-mfe-patient-chart`, `zh-mfe-encounter-entry`, `zh-mfe-lab-orders`) | Needs sub-second patient history lookup, rapid vitals/SOAP charting, and zero spinning loaders during power/internet outages. |
| **Musa Rahman** | Site (Clinic Pharmacy & Store) | EHR + ERP (`zh-mfe-pharmacy-dispense`, `zh-mfe-erp-inventory`) | Needs prescriptions to automatically reserve/deduct FEFO drug batches and alert on near-expiry stock offline. |
| **Amina Khatun** | Site / Community Outreach | NGO (`zh-mfe-ngo-outreach`, `zh-mfe-ngo-beneficiary`, `zh-mfe-ngo-assessments`) | Needs a lightweight Android app to register vulnerable households, conduct geo-tagged surveys, and refer patients to clinics offline. |
| **Tariq Ahmed** | Project / Country Office | ERP & MEAL (`zh-mfe-erp-procurement`, `zh-mfe-erp-finance`, `zh-mfe-ngo-meal`) | Needs real-time grant burn-rate validation, automated SitReps, and consolidated donor KPIs aggregated from offline field sites. |
| **Nadia Chowdhury** | Country Mission IT / Admin | Platform (`zh-mfe-hierarchy-manager`, `zh-mfe-form-builder`, `zh-mfe-offline-sync`) | Needs double-click installers without Docker, drag-and-drop JSON form updates, and encrypted Google Drive disaster backups. |

---

## 3. Functional Requirements by Domain

### 3.1. Core Platform & Organizational Governance (10 Modules / 7 MFEs)
* **FR-PLAT-01 (5-Tier Multi-Tenancy):** System must enforce hierarchical data scoping across `Organization > Country Mission Office > Project Office > Department > Site` using canonical UIDs (`ZH-{CC}-{TYPE}-{NNNNNN}`).
* **FR-PLAT-02 (Dynamic Lego-Brick Shell):** `zh-mfe-shell` must dynamically load only the ES Modules (`zh-mfe-*`) permitted by the user's RBAC/ABAC role and active site configuration in `importmap.json`.
* **FR-PLAT-03 (Visual JSON Form Builder):** Administrators must be able to create, localize, and publish clinical or survey JSON schemas via `zh-mfe-form-builder` without recompiling code.
* **FR-PLAT-04 (Encrypted Google Drive Backup):** `zh_core::platform::backup` must encrypt local SQLite snapshots and attachments client-side using **AES-256-GCM** before uploading to Google Drive via OAuth2.

### 3.2. Electronic Health Records — HL7 FHIR R5 (11 Modules / 12 MFEs)
* **FR-EHR-01 (Instant Search & Deduplication):** `zh-mfe-patient-search` and `zh-mfe-patient-registration` must query local `SQLite-WASM` to detect duplicate patients via phonetic name matching, national/camp ID, and biometrics in `< 15ms`.
* **FR-EHR-02 (Modular Patient Chart):** `zh-mfe-patient-chart` must host plug-and-play clinical widgets (`vitals`, `conditions`, `medications`, `immunization`, `care-programs`) backed by native Rust FHIR R5 structs (`Patient`, `Encounter`, `Observation`, `Condition`).
* **FR-EHR-03 (Closed-Loop Pharmacy & Lab):** Prescriptions ordered in `zh-mfe-encounter-entry` must route immediately to `zh-mfe-pharmacy-dispense` and verify stock availability in `zh_core::erp::inventory`. Lab orders must generate specimen barcodes and flag abnormal results.
* **FR-EHR-04 (Vertical Care Programs):** Support longitudinal cohort tracking for HIV, TB, Maternal & Child Health (MNCH), Non-Communicable Diseases (NCD), and Community Management of Acute Malnutrition (CMAM).

### 3.3. Humanitarian ERP & Supply Chain (8 Modules / 7 MFEs)
* **FR-ERP-01 (Batch & Cold-Chain Inventory):** `zh_core::erp::inventory` and `warehouse` must track batch/lot numbers, FEFO (First-Expired-First-Out) dispensing order, and cold-chain temperature logs offline.
* **FR-ERP-02 (Grant-Validated Procurement):** `zh-mfe-erp-procurement` must enforce `PR -> RFQ -> PO -> Goods Receipt Note (GRN)` workflows, checking available restricted grant balances in `zh_core::erp::grant` before PO approval.
* **FR-ERP-03 (Field HR & Fleet Logistics):** Track staff duty rosters, leave requests (`zh-mfe-erp-hr`), and ambulance dispatch/fuel logs (`zh-mfe-erp-fleet`).

### 3.4. NGO Beneficiary, Outreach & MEAL (5 Modules / 4 MFEs)
* **FR-NGO-01 (Household & Vulnerability Registry):** `zh-mfe-ngo-beneficiary` must link individuals to households, calculate vulnerability scores, and track non-clinical aid distributions without duplicating clinical records.
* **FR-NGO-02 (Mobile Community Outreach):** `zh-mfe-ngo-outreach` must allow Community Health Workers (CHWs) on Android/iOS to record home visits offline and issue electronic referrals to the nearest clinic `Site`.
* **FR-NGO-03 (Automated MEAL & SitReps):** `zh-mfe-ngo-meal` must aggregate local clinical and humanitarian indicators into donor logframes and generate standardized Situation Reports (SitReps).

---

## 4. Offline Synchronization & Conflict Resolution Requirements

* **FR-SYNC-01 (Non-Blocking Background Sync):** A Tokio async worker must monitor network heartbeats and push pending `sync_event_queue` entries upstream as **HL7 FHIR R5 Transaction Bundles** without freezing the UI.
* **FR-SYNC-02 (Deterministic & Manual Conflict Handling):**
  * Non-destructive telemetry (vitals, stock counts) resolves automatically via Lamport timestamps.
  * Conflicting edits to Patient Identity or Clinical Notes must preserve both revisions and alert clinicians in `zh-mfe-offline-sync` for one-click manual merge.

---

## 5. Non-Functional Requirements (NFRs)

| Metric | Target Requirement |
| :--- | :--- |
| **Idle Memory Footprint** | `< 40MB` RAM across Desktop (Linux/Windows/macOS) and Mobile (Android/iOS) |
| **Installer Size** | `< 35MB` self-contained package (`.deb`, `.AppImage`, `.msi`, `.dmg`, `.apk`) |
| **Cold Boot Time** | `< 2.0 seconds` to interactive login screen on 4GB RAM hardware |
| **Local Query Latency** | `< 15ms` for search across 50,000+ local patient/beneficiary records |
| **Security & Encryption** | AES-256-GCM at rest (`zarish.db` & Drive backups); TLS 1.3 in transit; immutable `audit_ledger` |
| **Regulatory Alignment** | HIPAA technical safeguards and GDPR data subject consent/portability compliance |

---

## 6. Phased Delivery Milestones

* **Phase 1 (Core & Clinical MVP):** Tauri v2 shell, 5-tier Hierarchy, Core EHR (Patient, Vitals, Encounter, Pharmacy), JSON Form Engine, SQLite-WASM + `zarish.db`, and FHIR R5 sync worker.
* **Phase 2 (Humanitarian ERP & Supply Chain):** Inventory FEFO tracking, Warehouse GRNs, Grant-linked Procurement, Petty Cash Finance, and Encrypted Google Drive Backup agent.
* **Phase 3 (NGO Outreach, Mobile & MEAL):** Android/iOS `.apk`/`.ipa` builds, CHW Outreach MFE, Beneficiary Vulnerability Registry, Automated SitRep generator, and multi-site conflict reconciliation UI.
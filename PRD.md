# Zarish Health Product Requirements Document (`PRD.md`)

## 1. Mission & Operational Context

Primary-care clinics and humanitarian response missions (such as **Community Partners International — Bangladesh Country Mission** operating in Cox's Bazar host communities and Rohingya refugee camps) face intermittent power, zero-connectivity field shifts, strict donor accountability, and stringent patient privacy obligations.

Zarish Health unifies **Clinical EHR**, **Humanitarian Supply-Chain/ERP**, and **NGO Beneficiary/MEAL** workflows into one offline-first native application that requires zero cloud servers or container infrastructure on site.

## 2. Core Functional Requirements

### 2.1 Offline-First Clinical Care (EHR)
- **Instant Patient Lookup**: `< 15ms` offline phonetic and identifier lookup via in-memory SQLite-WASM (`:memory:`), with real-time duplicate detection during registration.
- **Complete Clinical Continuum**: Registration → Emergency Triage → Vitals (`LOINC` + BMI/MUAC) → SOAP Consultation (`WHO ICD-11 MMS`) → Lab Orders/Results → DICOM Imaging → Pharmacy Dispense → Maternal/Child Care (ANC, PNC, CMAM, EPI) → Chronic Care (NCD/TB/HIV) → Inter-facility Referrals (HL7 IPS).
- **Closed-Loop Clinical Safety**: Drug-allergy cross-checking prior to prescribing and automatic FEFO stock deduction from non-quarantined batches upon pharmacy dispensing.

### 2.2 Humanitarian Supply Chain & Finance (ERP)
- **GS1 & Cold-Chain Readiness**: Parse GS1 DataMatrix `(01)(17)(10)(21)` barcodes on intake, unpack WHO IEHK emergency kits into individual FEFO stock lots, and automatically quarantine vaccine/insulin lots upon `+2°C to +8°C` temperature excursions.
- **Accountable Procurement & Grants**: Enforce `PurchaseRequest -> RFQ -> PurchaseOrder -> GRN` budget pre-checks against restricted donor grant lines, track multi-currency petty cash vouchers (`BDT`/`USD`), and log ambulance dispatch & biomedical calibration.

### 2.3 Dynamic Zero-Hardcoding Geographic & Organizational Hierarchy
- **Scalable From 1 Clinic to Full Humanitarian Missions**:
  - `minimal-clinic-starter`: Single clinic with zero administrative overhead.
  - `cpi-bangladesh-coxsbazar`: Full **Admin 0 (Country) → Admin 1 (Division) → Admin 2 (District) → Admin 3 (Upazila) → Admin 4 (Union) → Admin 5 (Ward/Village)** plus **Rohingya Camp → Block → Sub-Block**, where **Camp level maps 1:1 to Organization Site scope**.
- **Canonical 10-Column Hierarchy Schema**: `uuid, name, description, level_id, parent_level_id, child_level_id, path, url, mapping, reference`.

### 2.4 NGO Beneficiary, CHW Outreach & EWARS Surveillance
- Register vulnerable households linked to exact Camp/Block/Sub-Block locations, log CHW home visits and urgent clinic referrals, prevent duplicate aid distribution, and auto-flag WHO EWARS outbreak alerts (Acute Watery Diarrhea `1A00`, Measles `1F03`, Dengue `1D2Z`, Diphtheria `1C17`).

## 3. Non-Functional & Security Requirements

| Requirement | Enforced Target |
| --- | --- |
| Local Database Encryption | SQLCipher AES-256 at rest (`zarish.db`) with OS Credential Vault (`keyring-rs`) |
| Browser PHI Persistence | Zero `localStorage`/`sessionStorage`; OPFS restricted strictly to non-PHI reference dictionaries; RAM PHI wiped on logout |
| Offline Authentication | Argon2id hashing, 6-char field / 10-char admin minimum, 5-attempt exponential lockout |
| Access Control & Audit | 11-role RBAC/ABAC policy seed, site isolation, tamper-evident SHA-256 hash-chained `audit_ledger` |
| Disaster Recovery | Client-side `AES-256-GCM` `.zhbak` backup & verified SHA-256 restore |
| Accessibility & Localization | Sunlight-readable high-contrast design tokens, zero inline styles, full bilingual English (`en`) & Bangla (`bn`) support |

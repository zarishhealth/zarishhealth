# Domain and frontend module catalog

## Evidence and counting rules

This catalog inventories source-level Rust domain modules and `src-ui` feature entrypoint files. A Rust source module, a TypeScript entrypoint, a configured Vite input, a service type, and a business bounded context are different things. Counts below are file/module/entrypoint counts only; they are not counts of bounded contexts. The four Rust groupings are repository-level domain directories and are observed in `src-tauri/src/domains/mod.rs`; whether they are independently bounded contexts in a domain-driven-design sense is **not established** by directory names alone.

“Observed” means the file, module declaration, or build input exists in the checked-out source/config. It does not establish runtime correctness, clinical suitability, security, standards conformance, or deployment behavior. Responsibilities are short source-oriented summaries, not an assurance of complete implementation.

## Rust domain source modules (`src-tauri/src/domains/`)

The four exported group directories contain **35 leaf `.rs` files** (excluding each directory's `mod.rs`): platform 10, EHR 12, ERP 8, and NGO 5. Each group-level `mod.rs` declares the leaf modules shown below. The parent `domains/mod.rs` exports the four groups.

| Source grouping | Leaf modules observed in its `mod.rs` | Count |
| --- | --- | ---: |
| `platform` | `audit`, `auth`, `backup`, `config`, `files`, `hierarchy`, `identity`, `rbac`, `reference`, `sync` | 10 |
| `ehr` | `condition`, `consent`, `encounter`, `fhir_r5`, `imaging`, `immunization`, `lab`, `medication`, `observation`, `patient`, `program`, `visit` | 12 |
| `erp` | `asset`, `finance`, `fleet`, `grant`, `hr`, `inventory`, `procurement`, `warehouse` | 8 |
| `ngo` | `assessment`, `beneficiary`, `meal`, `outreach`, `sitrep` | 5 |
| **Total leaf source modules** |  | **35** |

Evidence: [group exports](../../src-tauri/src/domains/mod.rs), [platform exports](../../src-tauri/src/domains/platform/mod.rs), [EHR exports](../../src-tauri/src/domains/ehr/mod.rs), [ERP exports](../../src-tauri/src/domains/erp/mod.rs), and [NGO exports](../../src-tauri/src/domains/ngo/mod.rs).

### Corrections to the previous inventory

- `referral` is **not** an EHR Rust module: there is no `domains/ehr/referral.rs` and it is not declared by `domains/ehr/mod.rs`. Outreach referral behavior is represented in the NGO `outreach` module; its exact service behavior should be read there, not recast as a separate EHR bounded context.
- `aid` is **not** a standalone NGO Rust module. The `beneficiary` module exports `AidDistributionItem` and `DistributeAidInput`; this supports describing aid-distribution types within that module, not counting `aid` as a module.
- The previous 34-module total omitted the observed `platform/backup`, `ehr/consent`, and `ngo/sitrep` modules and counted the unobserved `ehr/referral` and `ngo/aid` names as modules.
- Module presence alone does not support detailed claims such as a particular access-control guarantee, clinical decision quality, workflow completeness, or compliance status. Review implementations and relevant tests separately before making such claims.

## `src-ui` shell and feature entrypoints

The `src-ui` project contains **30 files named `zh-mfe-*.ts`** under `src/mfes/`: platform 6, EHR 13, ERP 7, NGO 4. `vite.config.ts` lists 30 corresponding feature inputs. The shell is a separate entrypoint configured through `index.html`/the Vite input map; `src/shell/main.ts` starts the app shell. Thus “30 feature modules” is a count of named source entrypoints, not a domain or bounded-context count.

| UI grouping | Feature entrypoint files observed | Count |
| --- | --- | ---: |
| Platform | `zh-mfe-admin-console`, `zh-mfe-audit-viewer`, `zh-mfe-auth`, `zh-mfe-form-builder`, `zh-mfe-hierarchy-manager`, `zh-mfe-offline-sync` | 6 |
| EHR | `zh-mfe-care-programs`, `zh-mfe-encounter-entry`, `zh-mfe-immunization`, `zh-mfe-lab-orders`, `zh-mfe-lab-results`, `zh-mfe-patient-chart`, `zh-mfe-patient-registration`, `zh-mfe-patient-search`, `zh-mfe-pharmacy-dispense`, `zh-mfe-queue-board`, `zh-mfe-widget-conditions`, `zh-mfe-widget-medications`, `zh-mfe-widget-vitals` | 13 |
| ERP | `zh-mfe-erp-finance`, `zh-mfe-erp-fleet`, `zh-mfe-erp-grants`, `zh-mfe-erp-hr`, `zh-mfe-erp-inventory`, `zh-mfe-erp-procurement`, `zh-mfe-erp-warehouse` | 7 |
| NGO | `zh-mfe-ngo-assessments`, `zh-mfe-ngo-beneficiary`, `zh-mfe-ngo-meal`, `zh-mfe-ngo-outreach` | 4 |
| **Feature entrypoints** |  | **30** |

Evidence: [Vite input configuration](../../src-ui/vite.config.ts), [shell startup](../../src-ui/src/shell/main.ts), and the `src-ui/src/mfes/{platform,ehr,erp,ngo}/` directories. Vite compiles these source entrypoints into build output; they are **build-time compiled modules, not separately deployed remote microfrontends**. The configured entrypoint count is not proof that a build has succeeded.

## Catalog limits

This catalog deliberately does not enumerate the form-schema manifest as domains, infer ownership from similar filenames, or claim that all source paths represent complete business capabilities. For detailed behavior, consult the linked source modules and their tests. Clinical, security, privacy, and interoperability claims require separate implementation and validation evidence; this inventory does not provide that evidence.

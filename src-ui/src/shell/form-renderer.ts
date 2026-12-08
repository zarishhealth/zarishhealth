import type { WasmEdgeCache } from '@db-wasm/client';
import type { CachedTerminologyRow, LocaleCode } from '@db-wasm/types';
import type { ZarishApiClient } from './api-client';
import { BUNDLED_GEO_NODES, type GeoHierarchyNode } from './config-data';
import { parseGs1Barcode } from './gs1';

export type SkipOperator =
  | 'EQ'
  | 'NEQ'
  | 'GT'
  | 'GTE'
  | 'LT'
  | 'LTE'
  | 'IN'
  | 'NOT_IN'
  | 'BETWEEN'
  | 'CONTAINS';

export interface SkipLeafCondition {
  field?: string;
  context?: string;
  operator: SkipOperator;
  value: unknown;
}

export interface SkipCompoundCondition {
  all?: ZarishCondition[];
  any?: ZarishCondition[];
}

export type ZarishCondition = SkipLeafCondition | SkipCompoundCondition;

export interface ZarishSkipRule {
  targetField: string;
  action: 'SHOW' | 'SHOW_AND_REQUIRE' | 'HIDE';
  condition: ZarishCondition;
}

export interface ZarishCalculationRule {
  targetField: string;
  formula: string;
  dependsOn: string[];
}

export interface AlertThresholdSpec {
  criticalLow?: number;
  low?: number;
  high?: number;
  criticalHigh?: number;
}

export interface TerminologyBinding {
  system: string;
  code: string;
  display: string;
}

export interface ZarishSectionSpec {
  id: string;
  labels: Record<string, string>;
}

export interface ZarishFieldSchema {
  type: 'string' | 'number' | 'integer' | 'boolean';
  format?: 'date' | 'date-time';
  enum?: string[];
  default?: unknown;
  readOnly?: boolean;
  minLength?: number;
  maxLength?: number;
  minimum?: number;
  maximum?: number;
  'x-zh-section'?: string;
  'x-zh-widget'?: 'geo-cascade' | 'gs1-barcode';
  'x-zh-unit'?: string;
  'x-zh-labels'?: Record<string, string>;
  'x-zh-options'?: Record<string, Record<string, string>>;
  'x-zh-terminology'?: TerminologyBinding;
  'x-zh-alertThresholds'?: AlertThresholdSpec;
}

export interface ZarishFormSchema {
  $schema?: string;
  $id?: string;
  title: string;
  'x-zh-form': {
    formId: string;
    version: string;
    domain: string;
    fhirResourceType: string;
    targetMfe?: string;
    labels?: Record<string, string>;
  };
  'x-zh-sections'?: ZarishSectionSpec[];
  type: 'object';
  required?: string[];
  properties: Record<string, ZarishFieldSchema>;
  'x-zh-skipLogic'?: ZarishSkipRule[];
  'x-zh-calculations'?: ZarishCalculationRule[];
}

export interface FormRenderContext {
  patient?: {
    gender?: string;
    ageYears?: number;
    ageMonths?: number;
    [key: string]: unknown;
  };
  [key: string]: unknown;
}

export interface FormValidationResult {
  valid: boolean;
  errors: Record<string, string>;
  values: Record<string, unknown>;
}

export interface FormRendererOptions {
  schema: ZarishFormSchema;
  locale?: LocaleCode;
  initialValues?: Record<string, unknown>;
  context?: FormRenderContext;
  wasmDb?: WasmEdgeCache;
  apiClient?: ZarishApiClient;
  submitLabel?: string;
  onChange?: (values: Record<string, unknown>) => void;
  onSubmit?: (values: Record<string, unknown>) => Promise<void> | void;
}

interface FieldControlHandle {
  name: string;
  schema: ZarishFieldSchema;
  wrapper: HTMLDivElement;
  labelEl: HTMLLabelElement;
  inputEl: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
  errorEl: HTMLParagraphElement;
  alertEl: HTMLParagraphElement;
  requiredMarkEl: HTMLSpanElement;
  visible: boolean;
  dynamicRequired: boolean;
}

/**
 * Zero-dependency universal JSON Schema Form Engine supporting:
 * - Multi-language labels (`en` / `bn`)
 * - Nested `x-zh-skipLogic` (`SHOW`, `SHOW_AND_REQUIRE`, `HIDE`)
 * - CSP-safe deterministic `x-zh-calculations` expression evaluation (no `eval()`)
 * - Range, type, required validation, and clinical `x-zh-alertThresholds`
 * - ICD-10 / LOINC terminology autocomplete via SQLite-WASM + backend fallback
 */
export class FormRenderer {
  private readonly container: HTMLElement;
  private readonly schema: ZarishFormSchema;
  private readonly options: FormRendererOptions;
  private locale: LocaleCode;
  private context: FormRenderContext;
  private values: Record<string, unknown> = {};
  private controls = new Map<string, FieldControlHandle>();
  private submitBtnEl: HTMLButtonElement | null = null;
  private titleEl: HTMLElement | null = null;
  private statusBannerEl: HTMLDivElement | null = null;
  private destroyed = false;

  public constructor(container: HTMLElement, options: FormRendererOptions) {
    this.container = container;
    this.schema = options.schema;
    this.options = options;
    this.locale = options.locale ?? 'en';
    this.context = options.context ?? {};

    for (const [key, field] of Object.entries(this.schema.properties)) {
      if (options.initialValues && key in options.initialValues) {
        this.values[key] = options.initialValues[key];
      } else if (field.default !== undefined) {
        this.values[key] = field.default;
      } else if (field.type === 'boolean') {
        this.values[key] = false;
      }
    }

    this.render();
    this.recomputeAndSync();
  }

  public setLocale(locale: LocaleCode): void {
    this.locale = locale;
    if (this.titleEl) {
      this.titleEl.textContent = this.resolveFormTitle();
    }
    for (const handle of this.controls.values()) {
      this.refreshFieldLocale(handle);
    }
    if (this.submitBtnEl) {
      this.submitBtnEl.textContent =
        this.options.submitLabel ?? (this.locale === 'bn' ? 'সংরক্ষণ ও জমা দিন' : 'Save & Submit');
    }
  }

  public setContext(context: FormRenderContext): void {
    this.context = context;
    this.recomputeAndSync();
  }

  public getValues(): Record<string, unknown> {
    const out: Record<string, unknown> = {};
    for (const [name, handle] of this.controls.entries()) {
      if (!handle.visible) {
        continue;
      }
      const val = this.values[name];
      if (val !== undefined && val !== '') {
        out[name] = val;
      }
    }
    return out;
  }

  public setValues(next: Record<string, unknown>): void {
    this.values = { ...this.values, ...next };
    for (const [name, handle] of this.controls.entries()) {
      this.writeValueToControl(handle, this.values[name]);
    }
    this.recomputeAndSync();
  }

  public validate(): FormValidationResult {
    const errors: Record<string, string> = {};
    const baseRequired = new Set(this.schema.required ?? []);

    for (const [name, handle] of this.controls.entries()) {
      if (!handle.visible) {
        handle.errorEl.textContent = '';
        handle.errorEl.hidden = true;
        handle.inputEl.classList.remove('is-invalid');
        continue;
      }

      const raw = this.values[name];
      const isRequired = baseRequired.has(name) || handle.dynamicRequired;
      const err = validateFieldValue(name, handle.schema, raw, isRequired, this.locale);

      if (err) {
        errors[name] = err;
        handle.errorEl.textContent = err;
        handle.errorEl.hidden = false;
        handle.inputEl.classList.add('is-invalid');
        handle.inputEl.setAttribute('aria-invalid', 'true');
      } else {
        handle.errorEl.textContent = '';
        handle.errorEl.hidden = true;
        handle.inputEl.classList.remove('is-invalid');
        handle.inputEl.removeAttribute('aria-invalid');
      }
    }

    return {
      valid: Object.keys(errors).length === 0,
      errors,
      values: this.getValues(),
    };
  }

  public destroy(): void {
    this.destroyed = true;
    this.controls.clear();
    this.container.replaceChildren();
  }

  private resolveFormTitle(): string {
    const meta = this.schema['x-zh-form'];
    return meta.labels?.[this.locale] ?? meta.labels?.['en'] ?? this.schema.title;
  }

  private resolveFieldLabel(name: string, field: ZarishFieldSchema): string {
    return field['x-zh-labels']?.[this.locale] ?? field['x-zh-labels']?.['en'] ?? name;
  }

  private resolveOptionLabel(field: ZarishFieldSchema, optionValue: string): string {
    return (
      field['x-zh-options']?.[optionValue]?.[this.locale] ??
      field['x-zh-options']?.[optionValue]?.['en'] ??
      optionValue
    );
  }

  private render(): void {
    this.container.replaceChildren();
    this.controls.clear();

    const wrapper = document.createElement('section');
    wrapper.className = 'zh-panel';
    wrapper.setAttribute('data-form-id', this.schema['x-zh-form'].formId);

    const header = document.createElement('div');
    header.className = 'zh-panel-header';

    const titleWrap = document.createElement('div');
    const title = document.createElement('h2');
    title.className = 'zh-section-title';
    title.textContent = this.resolveFormTitle();
    this.titleEl = title;

    const metaLine = document.createElement('div');
    metaLine.className = 'zh-meta-line';
    metaLine.textContent = `${this.schema['x-zh-form'].domain} · FHIR ${this.schema['x-zh-form'].fhirResourceType} · v${this.schema['x-zh-form'].version}`;

    titleWrap.append(title, metaLine);
    header.append(titleWrap);

    const banner = document.createElement('div');
    banner.className = 'zh-alert';
    banner.hidden = true;
    this.statusBannerEl = banner;

    const form = document.createElement('form');
    form.className = 'zh-form';
    form.noValidate = true;

    const sections = this.schema['x-zh-sections'] ?? [];
    const formBody = document.createElement('div');
    formBody.className = 'zh-form';

    if (sections.length > 0) {
      const renderedKeys = new Set<string>();
      for (const sec of sections) {
        const secEntries = Object.entries(this.schema.properties).filter(
          ([, f]) => f['x-zh-section'] === sec.id,
        );
        if (secEntries.length === 0) continue;

        const secHeader = document.createElement('h3');
        secHeader.className = 'zh-form-section-heading';
        secHeader.textContent = sec.labels[this.locale] ?? sec.labels['en'] ?? sec.id;
        formBody.append(secHeader);

        const grid = document.createElement('div');
        grid.className = 'zh-form-grid';
        for (const [name, field] of secEntries) {
          const handle = this.buildFieldControl(name, field);
          this.controls.set(name, handle);
          renderedKeys.add(name);
          grid.append(handle.wrapper);
        }
        formBody.append(grid);
      }

      const remaining = Object.entries(this.schema.properties).filter(
        ([k]) => !renderedKeys.has(k),
      );
      if (remaining.length > 0) {
        const grid = document.createElement('div');
        grid.className = 'zh-form-grid';
        for (const [name, field] of remaining) {
          const handle = this.buildFieldControl(name, field);
          this.controls.set(name, handle);
          grid.append(handle.wrapper);
        }
        formBody.append(grid);
      }
    } else {
      const grid = document.createElement('div');
      grid.className = 'zh-form-grid';
      for (const [name, field] of Object.entries(this.schema.properties)) {
        const handle = this.buildFieldControl(name, field);
        this.controls.set(name, handle);
        grid.append(handle.wrapper);
      }
      formBody.append(grid);
    }

    const actionsRow = document.createElement('div');
    actionsRow.className = 'zh-form-actions';

    const resetBtn = document.createElement('button');
    resetBtn.type = 'button';
    resetBtn.className = 'zh-btn';
    resetBtn.textContent = this.locale === 'bn' ? 'রিসেট' : 'Reset';
    resetBtn.addEventListener('click', () => {
      this.values = {};
      for (const [key, field] of Object.entries(this.schema.properties)) {
        if (field.default !== undefined) {
          this.values[key] = field.default;
        } else if (field.type === 'boolean') {
          this.values[key] = false;
        }
      }
      for (const handle of this.controls.values()) {
        this.writeValueToControl(handle, this.values[handle.name]);
        handle.errorEl.hidden = true;
        handle.inputEl.classList.remove('is-invalid');
      }
      if (this.statusBannerEl) {
        this.statusBannerEl.hidden = true;
      }
      this.recomputeAndSync();
    });

    const submitBtn = document.createElement('button');
    submitBtn.type = 'submit';
    submitBtn.className = 'zh-btn zh-btn-primary';
    submitBtn.textContent =
      this.options.submitLabel ?? (this.locale === 'bn' ? 'সংরক্ষণ ও জমা দিন' : 'Save & Submit');
    this.submitBtnEl = submitBtn;

    actionsRow.append(resetBtn, submitBtn);
    form.append(banner, formBody, actionsRow);

    form.addEventListener('submit', async (evt) => {
      evt.preventDefault();
      const result = this.validate();
      if (!result.valid) {
        this.showBanner(
          'crit',
          this.locale === 'bn'
            ? 'অনুগ্রহ করে চিহ্নিত ক্ষেত্রগুলোর ত্রুটি সংশোধন করুন।'
            : 'Please correct the highlighted validation errors before submitting.',
        );
        return;
      }

      if (this.options.onSubmit) {
        submitBtn.disabled = true;
        try {
          await this.options.onSubmit(result.values);
          this.showBanner(
            'ok',
            this.locale === 'bn'
              ? 'ফর্ম সফলভাবে সংরক্ষিত হয়েছে।'
              : 'Record saved to Zarish local database.',
          );
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err);
          this.showBanner('crit', message);
        } finally {
          if (!this.destroyed) {
            submitBtn.disabled = false;
          }
        }
      }
    });

    wrapper.append(header, form);
    this.container.append(wrapper);
  }

  private showBanner(tone: 'ok' | 'warn' | 'crit' | 'info', message: string): void {
    if (!this.statusBannerEl) {
      return;
    }
    this.statusBannerEl.setAttribute('data-tone', tone);
    this.statusBannerEl.textContent = message;
    this.statusBannerEl.hidden = false;
  }

  private buildFieldControl(name: string, field: ZarishFieldSchema): FieldControlHandle {
    const wrapper = document.createElement('div');
    wrapper.className = 'zh-field';
    wrapper.setAttribute('data-field-name', name);

    const inputId = `zh-field-${this.schema['x-zh-form'].formId}-${name}`;

    const labelEl = document.createElement('label');
    labelEl.className = 'zh-label';
    labelEl.htmlFor = inputId;

    const labelTextSpan = document.createElement('span');
    labelTextSpan.className = 'zh-label-text';
    labelTextSpan.textContent = this.resolveFieldLabel(name, field);

    const requiredMarkEl = document.createElement('span');
    requiredMarkEl.className = 'zh-required-mark';
    requiredMarkEl.textContent = ' *';
    requiredMarkEl.hidden = !(this.schema.required ?? []).includes(name);
    labelTextSpan.append(requiredMarkEl);

    labelEl.append(labelTextSpan);

    const term = field['x-zh-terminology'];
    if (term) {
      const termEl = document.createElement('span');
      termEl.className = 'zh-terminology-code';
      termEl.textContent = `${resolveTerminologyPrefix(term.system)}:${term.code}`;
      labelEl.append(termEl);
    }

    let inputEl: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
    let controlContainer: HTMLElement | null = null;

    if (field.type === 'boolean') {
      const checkRow = document.createElement('label');
      checkRow.className = 'zh-checkbox-row';
      checkRow.htmlFor = inputId;

      const checkbox = document.createElement('input');
      checkbox.type = 'checkbox';
      checkbox.id = inputId;
      checkbox.name = name;
      checkbox.checked = Boolean(this.values[name]);
      if (field.readOnly) {
        checkbox.disabled = true;
      }

      const checkText = document.createElement('span');
      checkText.textContent = this.locale === 'bn' ? 'হ্যাঁ / প্রযোজ্য' : 'Yes / Confirmed';

      checkbox.addEventListener('change', () => {
        this.values[name] = checkbox.checked;
        this.recomputeAndSync();
        this.options.onChange?.(this.getValues());
      });

      checkRow.append(checkbox, checkText);
      controlContainer = checkRow;
      inputEl = checkbox;
    } else if (Array.isArray(field.enum) && field.enum.length > 0) {
      const select = document.createElement('select');
      select.className = 'zh-select';
      select.id = inputId;
      select.name = name;
      if (field.readOnly) {
        select.disabled = true;
      }

      const emptyOpt = document.createElement('option');
      emptyOpt.value = '';
      emptyOpt.textContent = this.locale === 'bn' ? '-- নির্বাচন করুন --' : '-- Select option --';
      select.append(emptyOpt);

      for (const optVal of field.enum) {
        const opt = document.createElement('option');
        opt.value = optVal;
        opt.textContent = this.resolveOptionLabel(field, optVal);
        select.append(opt);
      }

      if (typeof this.values[name] === 'string') {
        select.value = this.values[name];
      }

      select.addEventListener('change', () => {
        this.values[name] = select.value;
        this.recomputeAndSync();
        this.options.onChange?.(this.getValues());
      });

      inputEl = select;
    } else if (field.type === 'string' && (field.maxLength ?? 0) > 200) {
      const textarea = document.createElement('textarea');
      textarea.className = 'zh-textarea';
      textarea.id = inputId;
      textarea.name = name;
      if (field.readOnly) {
        textarea.readOnly = true;
      }
      if (typeof this.values[name] === 'string') {
        textarea.value = this.values[name];
      }
      textarea.addEventListener('input', () => {
        this.values[name] = textarea.value;
        this.recomputeAndSync();
        this.options.onChange?.(this.getValues());
      });
      inputEl = textarea;
    } else if (field['x-zh-widget'] === 'geo-cascade') {
      const built = this.buildGeoCascadeWidget(name, inputId);
      controlContainer = built.container;
      inputEl = built.hiddenInput;
      wrapper.classList.add('zh-field-span-2');
    } else if (field['x-zh-widget'] === 'gs1-barcode') {
      const built = this.buildGs1BarcodeWidget(name, inputId);
      controlContainer = built.container;
      inputEl = built.input;
      wrapper.classList.add('zh-field-span-2');
    } else {
      const input = document.createElement('input');
      input.className = field.type === 'number' || field.type === 'integer' ? 'zh-input zh-num' : 'zh-input';
      input.id = inputId;
      input.name = name;

      if (field.type === 'number' || field.type === 'integer') {
        input.type = 'number';
        input.step = field.type === 'integer' ? '1' : '0.1';
        if (field.minimum !== undefined) {
          input.min = String(field.minimum);
        }
        if (field.maximum !== undefined) {
          input.max = String(field.maximum);
        }
      } else if (field.format === 'date') {
        input.type = 'date';
      } else if (field.format === 'date-time') {
        input.type = 'datetime-local';
      } else {
        input.type = 'text';
      }

      if (field.readOnly) {
        input.readOnly = true;
      }

      if (this.values[name] !== undefined && this.values[name] !== null) {
        input.value = String(this.values[name]);
      }

      input.addEventListener('input', () => {
        if (field.type === 'number' || field.type === 'integer') {
          this.values[name] = input.value === '' ? undefined : Number(input.value);
        } else {
          this.values[name] = input.value;
        }
        this.recomputeAndSync();
        this.options.onChange?.(this.getValues());
      });

      inputEl = input;

      // Attach WHO ICD-11 / SNOMED CT / LOINC terminology autocomplete when field requests dynamic terminology
      if (field.type === 'string' && term?.code === 'dynamic') {
        controlContainer = this.wrapWithTerminologyAutocomplete(name, input, term.system);
      }
    }

    const alertEl = document.createElement('p');
    alertEl.className = 'zh-field-alert';
    alertEl.hidden = true;

    const errorEl = document.createElement('p');
    errorEl.className = 'zh-field-error';
    errorEl.hidden = true;

    wrapper.append(labelEl, controlContainer ?? inputEl, alertEl, errorEl);

    return {
      name,
      schema: field,
      wrapper,
      labelEl,
      inputEl,
      errorEl,
      alertEl,
      requiredMarkEl,
      visible: true,
      dynamicRequired: false,
    };
  }

  private wrapWithTerminologyAutocomplete(
    fieldName: string,
    input: HTMLInputElement,
    system: string,
  ): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'zh-autocomplete-wrap';

    const menu = document.createElement('ul');
    menu.className = 'zh-autocomplete-menu';
    menu.setAttribute('role', 'listbox');
    menu.hidden = true;

    let debounceHandle: ReturnType<typeof globalThis.setTimeout> | null = null;

    const closeMenu = () => {
      menu.hidden = true;
      menu.replaceChildren();
    };

    const renderOptions = (items: CachedTerminologyRow[]) => {
      menu.replaceChildren();
      if (items.length === 0) {
        menu.hidden = true;
        return;
      }

      for (const item of items) {
        const li = document.createElement('li');
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'zh-autocomplete-option';

        const display =
          this.locale === 'bn' && item.displayBn ? item.displayBn : item.display;
        const left = document.createElement('span');
        left.textContent = `${item.code} — ${display}`;

        const right = document.createElement('span');
        right.className = 'zh-terminology-code';
        right.textContent = item.category;

        btn.append(left, right);
        btn.addEventListener('mousedown', (evt) => {
          evt.preventDefault();
          input.value = `${item.code} — ${display}`;
          this.values[fieldName] = input.value;
          closeMenu();
          this.recomputeAndSync();
          this.options.onChange?.(this.getValues());
        });

        li.append(btn);
        menu.append(li);
      }

      menu.hidden = false;
    };

    input.addEventListener('input', () => {
      const q = input.value.trim();
      if (q.length < 2) {
        closeMenu();
        return;
      }
      if (debounceHandle !== null) {
        globalThis.clearTimeout(debounceHandle);
      }
      debounceHandle = globalThis.setTimeout(async () => {
        try {
          if (this.options.wasmDb) {
            const res = await this.options.wasmDb.searchTerminology(q, system, 10);
            if (res.rows.length > 0) {
              renderOptions(res.rows);
              return;
            }
          }
          if (this.options.apiClient && this.options.apiClient.getSession()) {
            const remote = await this.options.apiClient.searchReferenceConcepts(q, system, 10);
            renderOptions(
              remote.map((r) => ({
                uid: r.uid,
                system: r.system,
                code: r.code,
                display: r.display,
                displayBn: null,
                category: r.category,
              })),
            );
          }
        } catch {
          closeMenu();
        }
      }, 90);
    });

    input.addEventListener('blur', () => {
      globalThis.setTimeout(closeMenu, 140);
    });

    wrap.append(input, menu);
    return wrap;
  }

  private buildGeoCascadeWidget(
    fieldName: string,
    inputId: string,
  ): { container: HTMLElement; hiddenInput: HTMLInputElement } {
    const wrap = document.createElement('div');
    wrap.className = 'zh-geo-cascade';

    const hiddenInput = document.createElement('input');
    hiddenInput.type = 'text';
    hiddenInput.id = inputId;
    hiddenInput.name = fieldName;
    hiddenInput.className = 'zh-input zh-num';
    hiddenInput.readOnly = true;
    hiddenInput.placeholder =
      this.locale === 'bn'
        ? 'অ্যাডমিন / ক্যাম্প-ব্লক-সাব-ব্লক নির্বাচন করুন'
        : 'Select Admin 0-5 / Camp -> Block -> Sub-Block below';

    const selectsRow = document.createElement('div');
    selectsRow.className = 'zh-geo-cascade-row';

    const badge = document.createElement('div');
    badge.className = 'zh-geo-badge';
    badge.hidden = true;

    const nodes = BUNDLED_GEO_NODES;
    const renderLevelSelects = (selectedChain: GeoHierarchyNode[]): void => {
      selectsRow.replaceChildren();
      let parentUuid: string | null = null;

      for (let depth = 0; depth <= selectedChain.length; depth += 1) {
        const candidates = nodes.filter((n) => n.parent_level_id === parentUuid);
        if (candidates.length === 0) break;

        const levelName = candidates[0]?.level_id ?? `LEVEL_${depth}`;
        const sel = document.createElement('select');
        sel.className = 'zh-select zh-select-compact';
        sel.setAttribute('aria-label', levelName);

        const placeholder = document.createElement('option');
        placeholder.value = '';
        placeholder.textContent = `-- ${levelName.replace('_', ' ')} --`;
        sel.append(placeholder);

        for (const node of candidates) {
          const opt = document.createElement('option');
          opt.value = node.uuid;
          opt.textContent = node.reference ? `${node.name} (${node.reference})` : node.name;
          sel.append(opt);
        }

        const chosen = selectedChain[depth];
        if (chosen) {
          sel.value = chosen.uuid;
          parentUuid = chosen.uuid;
        }

        sel.addEventListener('change', () => {
          const picked = candidates.find((n) => n.uuid === sel.value);
          const nextChain = selectedChain.slice(0, depth);
          if (picked) {
            nextChain.push(picked);
          }
          const leaf = nextChain[nextChain.length - 1];
          const pathVal = leaf?.path ?? '';
          hiddenInput.value = pathVal;
          this.values[fieldName] = pathVal;
          if (leaf?.mapping && leaf.mapping.includes('-SITE-')) {
            badge.textContent = `Camp = Organization Site Scope: ${leaf.mapping} (${leaf.reference ?? leaf.name})`;
            badge.hidden = false;
          } else {
            badge.hidden = true;
          }
          renderLevelSelects(nextChain);
          this.recomputeAndSync();
          this.options.onChange?.(this.getValues());
        });

        selectsRow.append(sel);
        if (!chosen) break;
      }
    };

    const existingPath = typeof this.values[fieldName] === 'string' ? this.values[fieldName] : '';
    const initialChain: GeoHierarchyNode[] = [];
    if (existingPath) {
      let leaf = nodes.find((n) => n.path === existingPath);
      while (leaf) {
        initialChain.unshift(leaf);
        const pId = leaf.parent_level_id;
        leaf = pId ? nodes.find((n) => n.uuid === pId) : undefined;
      }
      hiddenInput.value = existingPath;
    }

    renderLevelSelects(initialChain);
    wrap.append(selectsRow, hiddenInput, badge);
    return { container: wrap, hiddenInput };
  }

  private buildGs1BarcodeWidget(
    fieldName: string,
    inputId: string,
  ): { container: HTMLElement; input: HTMLInputElement } {
    const wrap = document.createElement('div');
    wrap.className = 'zh-geo-cascade';

    const input = document.createElement('input');
    input.type = 'text';
    input.id = inputId;
    input.name = fieldName;
    input.className = 'zh-input zh-num';
    input.placeholder = '(01)08901234560015(17)280630(10)LOT-2026A';

    const status = document.createElement('div');
    status.className = 'zh-gs1-status';
    status.hidden = true;

    input.addEventListener('input', () => {
      this.values[fieldName] = input.value;
      const parsed = parseGs1Barcode(input.value);
      if (parsed) {
        const patch: Record<string, unknown> = {};
        if (parsed.gtin && this.controls.has('gtin_14')) patch['gtin_14'] = parsed.gtin;
        if (parsed.expiryDate && this.controls.has('expiry_date')) patch['expiry_date'] = parsed.expiryDate;
        if (parsed.batchNumber && this.controls.has('batch_number')) patch['batch_number'] = parsed.batchNumber;
        if (Object.keys(patch).length > 0) {
          this.setValues(patch);
        }
        status.textContent = `GS1 Parsed -> GTIN: ${parsed.gtin ?? '—'} · Exp: ${parsed.expiryDate ?? '—'} · Lot: ${parsed.batchNumber ?? '—'}`;
        status.hidden = false;
      } else {
        status.hidden = true;
      }
      this.options.onChange?.(this.getValues());
    });

    wrap.append(input, status);
    return { container: wrap, input };
  }

  private refreshFieldLocale(handle: FieldControlHandle): void {
    const textSpan = handle.labelEl.querySelector('.zh-label-text');
    if (textSpan) {
      const isReq = handle.requiredMarkEl.hidden === false;
      textSpan.textContent = this.resolveFieldLabel(handle.name, handle.schema);
      handle.requiredMarkEl.hidden = !isReq;
      textSpan.append(handle.requiredMarkEl);
    }

    if (handle.inputEl instanceof HTMLSelectElement && handle.schema.enum) {
      const current = handle.inputEl.value;
      const options = Array.from(handle.inputEl.options);
      if (options[0]) {
        options[0].textContent =
          this.locale === 'bn' ? '-- নির্বাচন করুন --' : '-- Select option --';
      }
      handle.schema.enum.forEach((optVal, idx) => {
        const opt = options[idx + 1];
        if (opt) {
          opt.textContent = this.resolveOptionLabel(handle.schema, optVal);
        }
      });
      handle.inputEl.value = current;
    }
  }

  private writeValueToControl(handle: FieldControlHandle, value: unknown): void {
    if (handle.inputEl instanceof HTMLInputElement && handle.inputEl.type === 'checkbox') {
      handle.inputEl.checked = Boolean(value);
    } else if (value === undefined || value === null) {
      handle.inputEl.value = '';
    } else {
      handle.inputEl.value = String(value);
    }
  }

  private recomputeAndSync(): void {
    // 1. Evaluate deterministic calculations (`x-zh-calculations`)
    for (const calc of this.schema['x-zh-calculations'] ?? []) {
      const computed = evaluateFormula(calc.formula, this.values);
      if (computed !== null && !Number.isNaN(computed)) {
        this.values[calc.targetField] = computed;
        const handle = this.controls.get(calc.targetField);
        if (handle) {
          this.writeValueToControl(handle, computed);
        }
      } else {
        delete this.values[calc.targetField];
        const handle = this.controls.get(calc.targetField);
        if (handle) {
          this.writeValueToControl(handle, '');
        }
      }
    }

    // 2. Evaluate skip logic rules (`x-zh-skipLogic`)
    const targetedByShow = new Set<string>();
    const activeVisibility = new Map<string, { visible: boolean; required: boolean }>();

    for (const rule of this.schema['x-zh-skipLogic'] ?? []) {
      if (rule.action === 'SHOW' || rule.action === 'SHOW_AND_REQUIRE') {
        targetedByShow.add(rule.targetField);
      }
    }

    for (const [name] of this.controls.entries()) {
      activeVisibility.set(name, {
        visible: !targetedByShow.has(name),
        required: (this.schema.required ?? []).includes(name),
      });
    }

    for (const rule of this.schema['x-zh-skipLogic'] ?? []) {
      const matched = evaluateCondition(rule.condition, this.values, this.context);
      const state = activeVisibility.get(rule.targetField);
      if (!state) {
        continue;
      }
      if (rule.action === 'SHOW' && matched) {
        state.visible = true;
      } else if (rule.action === 'SHOW_AND_REQUIRE' && matched) {
        state.visible = true;
        state.required = true;
      } else if (rule.action === 'HIDE' && matched) {
        state.visible = false;
        state.required = false;
      }
    }

    // 3. Apply visibility, dynamic requirements, and clinical alert thresholds
    for (const [name, handle] of this.controls.entries()) {
      const state = activeVisibility.get(name) ?? { visible: true, required: false };
      handle.visible = state.visible;
      handle.dynamicRequired = state.required;
      handle.wrapper.hidden = !state.visible;
      handle.wrapper.setAttribute('aria-hidden', state.visible ? 'false' : 'true');
      handle.requiredMarkEl.hidden = !state.required;

      this.syncAlertThreshold(handle);
    }
  }

  private syncAlertThreshold(handle: FieldControlHandle): void {
    const thresholds = handle.schema['x-zh-alertThresholds'];
    const raw = this.values[handle.name];
    if (!thresholds || typeof raw !== 'number' || Number.isNaN(raw) || !handle.visible) {
      handle.alertEl.hidden = true;
      handle.alertEl.textContent = '';
      return;
    }

    const unit = handle.schema['x-zh-unit'] ? ` ${handle.schema['x-zh-unit']}` : '';

    if (thresholds.criticalHigh !== undefined && raw >= thresholds.criticalHigh) {
      handle.alertEl.setAttribute('data-severity', 'critical');
      handle.alertEl.textContent = `CRITICAL HIGH (>= ${thresholds.criticalHigh}${unit})`;
      handle.alertEl.hidden = false;
    } else if (thresholds.criticalLow !== undefined && raw <= thresholds.criticalLow) {
      handle.alertEl.setAttribute('data-severity', 'critical');
      handle.alertEl.textContent = `CRITICAL LOW (<= ${thresholds.criticalLow}${unit})`;
      handle.alertEl.hidden = false;
    } else if (thresholds.high !== undefined && raw > thresholds.high) {
      handle.alertEl.setAttribute('data-severity', 'warning');
      handle.alertEl.textContent = `Elevated (> ${thresholds.high}${unit})`;
      handle.alertEl.hidden = false;
    } else if (thresholds.low !== undefined && raw < thresholds.low) {
      handle.alertEl.setAttribute('data-severity', 'warning');
      handle.alertEl.textContent = `Abnormal Low (< ${thresholds.low}${unit})`;
      handle.alertEl.hidden = false;
    } else {
      handle.alertEl.hidden = true;
      handle.alertEl.textContent = '';
    }
  }
}

function resolveTerminologyPrefix(system: string): string {
  if (system.includes('id.who.int/icd/release/11') || system.includes('id.who.int/icd/entity')) {
    return 'ICD-11';
  }
  if (system.includes('snomed.info')) {
    return 'SNOMED';
  }
  if (system.includes('loinc.org')) {
    return 'LOINC';
  }
  if (system.includes('dicom.nema.org')) {
    return 'DICOM';
  }
  if (system.includes('cvx')) {
    return 'CVX';
  }
  return 'CODE';
}

export function evaluateCondition(
  condition: ZarishCondition,
  values: Record<string, unknown>,
  context: FormRenderContext,
): boolean {
  if ('all' in condition && Array.isArray(condition.all)) {
    return condition.all.every((sub) => evaluateCondition(sub, values, context));
  }
  if ('any' in condition && Array.isArray(condition.any)) {
    return condition.any.some((sub) => evaluateCondition(sub, values, context));
  }

  const leaf = condition as SkipLeafCondition;
  const lhs = leaf.field
    ? values[leaf.field]
    : leaf.context
      ? resolveDotPath(context, leaf.context)
      : undefined;
  const rhs = leaf.value;

  switch (leaf.operator) {
    case 'EQ':
      return lhs === rhs;
    case 'NEQ':
      return lhs !== rhs;
    case 'GT':
      return typeof lhs === 'number' && typeof rhs === 'number' && lhs > rhs;
    case 'GTE':
      return typeof lhs === 'number' && typeof rhs === 'number' && lhs >= rhs;
    case 'LT':
      return typeof lhs === 'number' && typeof rhs === 'number' && lhs < rhs;
    case 'LTE':
      return typeof lhs === 'number' && typeof rhs === 'number' && lhs <= rhs;
    case 'IN':
      return Array.isArray(rhs) && rhs.includes(lhs);
    case 'NOT_IN':
      return Array.isArray(rhs) && !rhs.includes(lhs);
    case 'BETWEEN':
      return (
        typeof lhs === 'number' &&
        Array.isArray(rhs) &&
        rhs.length === 2 &&
        typeof rhs[0] === 'number' &&
        typeof rhs[1] === 'number' &&
        lhs >= rhs[0] &&
        lhs <= rhs[1]
      );
    case 'CONTAINS':
      return typeof lhs === 'string' && typeof rhs === 'string' && lhs.includes(rhs);
  }
}

function resolveDotPath(root: Record<string, unknown>, path: string): unknown {
  let cursor: unknown = root;
  for (const seg of path.split('.')) {
    if (cursor === null || typeof cursor !== 'object') {
      return undefined;
    }
    cursor = (cursor as Record<string, unknown>)[seg];
  }
  return cursor;
}

function validateFieldValue(
  name: string,
  schema: ZarishFieldSchema,
  raw: unknown,
  isRequired: boolean,
  locale: LocaleCode,
): string | null {
  const empty = raw === undefined || raw === null || raw === '';
  if (isRequired && (empty || (schema.type === 'boolean' && raw === undefined))) {
    return locale === 'bn' ? `${name}: এই ঘরটি পূরণ করা আবশ্যক` : 'This field is required.';
  }
  if (empty) {
    return null;
  }

  if (schema.type === 'string') {
    const s = String(raw);
    if (schema.minLength !== undefined && s.length < schema.minLength) {
      return `Minimum length is ${schema.minLength} characters.`;
    }
    if (schema.maxLength !== undefined && s.length > schema.maxLength) {
      return `Maximum length is ${schema.maxLength} characters.`;
    }
    if (schema.enum && !schema.enum.includes(s)) {
      return 'Selected value is not in allowed schema options.';
    }
  } else if (schema.type === 'number' || schema.type === 'integer') {
    const n = Number(raw);
    if (!Number.isFinite(n)) {
      return 'Must be a valid number.';
    }
    if (schema.type === 'integer' && !Number.isInteger(n)) {
      return 'Must be a whole integer.';
    }
    if (schema.minimum !== undefined && n < schema.minimum) {
      return `Value must be at least ${schema.minimum}.`;
    }
    if (schema.maximum !== undefined && n > schema.maximum) {
      return `Value must not exceed ${schema.maximum}.`;
    }
  }

  return null;
}

// CSP-safe recursive-descent expression evaluator for `x-zh-calculations` (zero eval / Function)
type Token =
  | { kind: 'num'; value: number }
  | { kind: 'str'; value: string }
  | { kind: 'bool'; value: boolean }
  | { kind: 'ident'; value: string }
  | { kind: 'op'; value: string };

export function evaluateFormula(
  formula: string,
  values: Record<string, unknown>,
): number | null {
  try {
    const tokens = tokenizeFormula(formula);
    let idx = 0;

    const peek = (): Token | undefined => tokens[idx];
    const consume = (): Token => {
      const tok = tokens[idx];
      if (!tok) {
        throw new Error('Unexpected end of formula');
      }
      idx += 1;
      return tok;
    };

    const matchOp = (op: string): boolean => {
      const tok = peek();
      if (tok?.kind === 'op' && tok.value === op) {
        idx += 1;
        return true;
      }
      return false;
    };

    const parseExpr = (): unknown => parseTernary();

    const parseTernary = (): unknown => {
      const cond = parseOr();
      if (matchOp('?')) {
        const truthy = parseExpr();
        if (!matchOp(':')) {
          throw new Error('Expected : in ternary expression');
        }
        const falsy = parseExpr();
        return Boolean(cond) ? truthy : falsy;
      }
      return cond;
    };

    const parseOr = (): unknown => {
      let left = parseAnd();
      while (matchOp('||')) {
        const right = parseAnd();
        left = Boolean(left) || Boolean(right);
      }
      return left;
    };

    const parseAnd = (): unknown => {
      let left = parseEquality();
      while (matchOp('&&')) {
        const right = parseEquality();
        left = Boolean(left) && Boolean(right);
      }
      return left;
    };

    const parseEquality = (): unknown => {
      let left = parseRelational();
      while (true) {
        if (matchOp('==')) {
          left = left === parseRelational();
        } else if (matchOp('!=')) {
          left = left !== parseRelational();
        } else {
          return left;
        }
      }
    };

    const parseRelational = (): unknown => {
      let left = parseAdditive();
      while (true) {
        if (matchOp('<=')) {
          left = Number(left) <= Number(parseAdditive());
        } else if (matchOp('>=')) {
          left = Number(left) >= Number(parseAdditive());
        } else if (matchOp('<')) {
          left = Number(left) < Number(parseAdditive());
        } else if (matchOp('>')) {
          left = Number(left) > Number(parseAdditive());
        } else {
          return left;
        }
      }
    };

    const parseAdditive = (): unknown => {
      let left = parseMultiplicative();
      while (true) {
        if (matchOp('+')) {
          left = Number(left) + Number(parseMultiplicative());
        } else if (matchOp('-')) {
          left = Number(left) - Number(parseMultiplicative());
        } else {
          return left;
        }
      }
    };

    const parseMultiplicative = (): unknown => {
      let left = parseUnary();
      while (true) {
        if (matchOp('*')) {
          left = Number(left) * Number(parseUnary());
        } else if (matchOp('/')) {
          const denom = Number(parseUnary());
          left = denom === 0 ? NaN : Number(left) / denom;
        } else {
          return left;
        }
      }
    };

    const parseUnary = (): unknown => {
      if (matchOp('!')) {
        return !Boolean(parseUnary());
      }
      if (matchOp('-')) {
        return -Number(parseUnary());
      }
      return parsePrimary();
    };

    const parsePrimary = (): unknown => {
      const tok = consume();
      if (tok.kind === 'num' || tok.kind === 'str' || tok.kind === 'bool') {
        return tok.value;
      }
      if (tok.kind === 'op' && tok.value === '(') {
        const inner = parseExpr();
        if (!matchOp(')')) {
          throw new Error('Expected )');
        }
        return inner;
      }
      if (tok.kind === 'ident') {
        if (tok.value === 'round' && matchOp('(')) {
          const val = Number(parseExpr());
          let decimals = 0;
          if (matchOp(',')) {
            decimals = Number(parseExpr());
          }
          if (!matchOp(')')) {
            throw new Error('Expected ) after round(...)');
          }
          if (!Number.isFinite(val)) {
            return NaN;
          }
          const factor = 10 ** Math.max(0, Math.min(6, Math.trunc(decimals)));
          return Math.round(val * factor) / factor;
        }
        return values[tok.value] ?? 0;
      }
      throw new Error(`Unexpected token in formula`);
    };

    const out = parseExpr();
    if (typeof out === 'number' && Number.isFinite(out)) {
      return out;
    }
    return null;
  } catch {
    return null;
  }
}

function tokenizeFormula(input: string): Token[] {
  const tokens: Token[] = [];
  let i = 0;

  while (i < input.length) {
    const ch = input[i];
    if (ch === undefined || /\s/.test(ch)) {
      i += 1;
      continue;
    }

    const twoChar = input.slice(i, i + 2);
    if (['==', '!=', '<=', '>=', '&&', '||'].includes(twoChar)) {
      tokens.push({ kind: 'op', value: twoChar });
      i += 2;
      continue;
    }

    if ('+-*/()?:,<>!'.includes(ch)) {
      tokens.push({ kind: 'op', value: ch });
      i += 1;
      continue;
    }

    if (ch === "'" || ch === '"') {
      const quote = ch;
      i += 1;
      let str = '';
      while (i < input.length && input[i] !== quote) {
        str += input[i];
        i += 1;
      }
      i += 1;
      tokens.push({ kind: 'str', value: str });
      continue;
    }

    if (/[0-9.]/.test(ch)) {
      let numStr = '';
      while (i < input.length && /[0-9.]/.test(input[i] ?? '')) {
        numStr += input[i];
        i += 1;
      }
      tokens.push({ kind: 'num', value: Number(numStr) });
      continue;
    }

    if (/[a-zA-Z_]/.test(ch)) {
      let ident = '';
      while (i < input.length && /[a-zA-Z0-9_]/.test(input[i] ?? '')) {
        ident += input[i];
        i += 1;
      }
      if (ident === 'true') {
        tokens.push({ kind: 'bool', value: true });
      } else if (ident === 'false') {
        tokens.push({ kind: 'bool', value: false });
      } else {
        tokens.push({ kind: 'ident', value: ident });
      }
      continue;
    }

    throw new Error(`Unsupported formula character: ${ch}`);
  }

  return tokens;
}

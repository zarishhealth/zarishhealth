import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import { BUNDLED_FORMS } from '@shell/config-data';
import type { FormRenderer, ZarishFieldSchema, ZarishFormSchema } from '@shell/form-renderer';
import type { AppContext } from '@shell/types';

interface PaletteTemplate {
  kind: string;
  label: string;
  type: ZarishFieldSchema['type'];
  unit?: string;
  terminologySystem?: string;
}

const PALETTE: PaletteTemplate[] = [
  { kind: 'text', label: 'Text Input', type: 'string' },
  { kind: 'number', label: 'Numeric Measurement', type: 'number', unit: 'units' },
  { kind: 'select', label: 'Dropdown Select', type: 'string' },
  { kind: 'boolean', label: 'Yes / No Toggle', type: 'boolean' },
  {
    kind: 'icd11',
    label: 'WHO ICD-11 MMS Lookup',
    type: 'string',
    terminologySystem: 'http://id.who.int/icd/release/11/mms',
  },
  {
    kind: 'snomed',
    label: 'SNOMED CT GPS Finding',
    type: 'string',
    terminologySystem: 'http://snomed.info/sct',
  },
  { kind: 'geo', label: 'Admin 0-5 / Camp Cascade', type: 'string' },
  { kind: 'gs1', label: 'GS1 DataMatrix Scanner', type: 'string' },
];

const bridge = createLifecycleBridge('zh-mfe-form-builder', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  let previewForm: FormRenderer | null = null;

  const schemas: ZarishFormSchema[] = BUNDLED_FORMS.map((s) => JSON.parse(JSON.stringify(s)) as ZarishFormSchema);
  try {
    const remote = await context.apiClient.listFormSchemas();
    for (const rec of remote) {
      const parsed = JSON.parse(rec.schema_json) as ZarishFormSchema;
      if (!schemas.some((s) => s['x-zh-form'].formId === parsed['x-zh-form'].formId)) {
        schemas.push(parsed);
      }
    }
  } catch {
    // Offline fallback uses bundled config/forms/*.json schemas
  }
  if (disposed) return;

  let activeSchema: ZarishFormSchema = schemas[0] ?? {
    $schema: 'https://json-schema.org/draft/2020-12/schema',
    title: 'Custom Clinical Form',
    type: 'object',
    'x-zh-form': {
      formId: 'zh-form-custom-001',
      version: '1.0.0',
      domain: 'EHR',
      fhirResourceType: 'Observation',
      labels: { en: 'Custom Clinical Form', bn: 'কাস্টম ক্লিনিক্যাল ফর্ম' },
    },
    properties: {},
    required: [],
  };

  let selectedKey: string | null = Object.keys(activeSchema.properties)[0] ?? null;
  let draggedTemplateKind: string | null = null;
  let draggedFieldKey: string | null = null;

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const headerControls = document.createElement('div');
  headerControls.className = 'zh-toolbar-row';

  const select = document.createElement('select');
  select.className = 'zh-select zh-select-compact';
  for (const s of schemas) {
    const opt = document.createElement('option');
    opt.value = s['x-zh-form'].formId;
    opt.textContent = `${s['x-zh-form'].formId} (${s['x-zh-form'].domain})`;
    select.append(opt);
  }

  const saveSchemaBtn = document.createElement('button');
  saveSchemaBtn.type = 'button';
  saveSchemaBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  saveSchemaBtn.textContent = 'Publish Schema';

  headerControls.append(select, saveSchemaBtn);

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ড্র্যাগ-অ্যান্ড-ড্রপ ফর্ম নির্মাতা' : 'Visual Drag-and-Drop JSON Schema Builder',
      `${schemas.length} bilingual schemas loaded (EHR / ERP / NGO) — edit, preview live, and publish`,
      headerControls,
    ),
  );

  const statusBox = document.createElement('div');

  const dndLayout = document.createElement('div');
  dndLayout.className = 'zh-dnd-layout';

  const paletteCol = document.createElement('div');
  paletteCol.className = 'zh-dnd-palette';
  paletteCol.innerHTML = `<strong class="zh-section-title">Field Palette</strong><span class="zh-meta-line">Drag onto canvas or click +</span>`;

  const workspaceCol = document.createElement('div');
  workspaceCol.className = 'zh-stack-col';

  const canvasEl = document.createElement('div');
  canvasEl.className = 'zh-dnd-canvas';
  canvasEl.setAttribute('aria-label', 'Form Schema Drop Canvas');

  const inspectorEl = document.createElement('div');
  inspectorEl.className = 'zh-panel';

  const previewContainer = document.createElement('div');

  const addFieldFromTemplate = (tpl: PaletteTemplate): void => {
    const idx = Object.keys(activeSchema.properties).length + 1;
    const key = `${tpl.kind}_field_${idx}`;
    const nextField: ZarishFieldSchema = {
      type: tpl.type,
      'x-zh-labels': {
        en: `${tpl.label} ${idx}`,
        bn: `${tpl.label} ${idx}`,
      },
    };
    if (tpl.unit) {
      nextField['x-zh-unit'] = tpl.unit;
    }
    if (tpl.terminologySystem) {
      nextField['x-zh-terminology'] = {
        system: tpl.terminologySystem,
        code: 'dynamic',
        display: `${tpl.label} Lookup`,
      };
    }
    if (tpl.kind === 'geo') {
      nextField['x-zh-widget'] = 'geo-cascade';
    }
    if (tpl.kind === 'gs1') {
      nextField['x-zh-widget'] = 'gs1-barcode';
    }
    if (tpl.kind === 'select') {
      nextField.enum = ['option_a', 'option_b'];
      nextField['x-zh-options'] = {
        option_a: { en: 'Option A', bn: 'বিকল্প ক' },
        option_b: { en: 'Option B', bn: 'বিকল্প খ' },
      };
    }
    activeSchema.properties[key] = nextField;
    selectedKey = key;
    refreshAll();
  };

  for (const tpl of PALETTE) {
    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = 'zh-dnd-chip';
    chip.draggable = true;
    chip.innerHTML = `<span>${tpl.label}</span><span>+</span>`;
    chip.addEventListener('dragstart', (ev) => {
      draggedTemplateKind = tpl.kind;
      draggedFieldKey = null;
      ev.dataTransfer?.setData('text/plain', `tpl:${tpl.kind}`);
    });
    chip.addEventListener('click', () => addFieldFromTemplate(tpl));
    paletteCol.append(chip);
  }

  canvasEl.addEventListener('dragover', (ev) => {
    ev.preventDefault();
    canvasEl.classList.add('is-drag-over');
  });
  canvasEl.addEventListener('dragleave', () => {
    canvasEl.classList.remove('is-drag-over');
  });
  canvasEl.addEventListener('drop', (ev) => {
    ev.preventDefault();
    canvasEl.classList.remove('is-drag-over');
    if (draggedTemplateKind) {
      const tpl = PALETTE.find((p) => p.kind === draggedTemplateKind);
      draggedTemplateKind = null;
      if (tpl) addFieldFromTemplate(tpl);
    }
  });

  const reorderKeys = (sourceKey: string, targetKey: string): void => {
    if (sourceKey === targetKey) return;
    const entries = Object.entries(activeSchema.properties);
    const fromIdx = entries.findIndex(([k]) => k === sourceKey);
    const toIdx = entries.findIndex(([k]) => k === targetKey);
    if (fromIdx < 0 || toIdx < 0) return;
    const moved = entries.splice(fromIdx, 1)[0];
    if (!moved) return;
    entries.splice(toIdx, 0, moved);
    activeSchema.properties = Object.fromEntries(entries);
    refreshAll();
  };

  const renderCanvas = (): void => {
    canvasEl.replaceChildren();
    const entries = Object.entries(activeSchema.properties);
    const requiredSet = new Set(activeSchema.required ?? []);

    if (entries.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'zh-empty-state';
      empty.textContent = 'Drop field widgets here to build your clinical or survey schema.';
      canvasEl.append(empty);
      return;
    }

    for (const [key, field] of entries) {
      const item = document.createElement('div');
      item.className = 'zh-dnd-item';
      item.draggable = true;
      if (key === selectedKey) {
        item.style.borderColor = 'var(--accent-primary)';
      }

      const info = document.createElement('div');
      const title = document.createElement('strong');
      title.textContent = field['x-zh-labels']?.[context.locale] ?? field['x-zh-labels']?.['en'] ?? key;
      const meta = document.createElement('div');
      meta.className = 'zh-meta-line zh-num';
      const hint = field.enum ? 'select' : field['x-zh-terminology'] ? 'terminology' : field['x-zh-unit'] ?? '';
      meta.textContent = `${key} · ${field.type}${hint ? ` (${hint})` : ''}${requiredSet.has(key) ? ' · Required' : ''}`;
      info.append(title, meta);

      const btns = document.createElement('div');
      btns.style.display = 'flex';
      btns.style.gap = '6px';

      const editBtn = document.createElement('button');
      editBtn.type = 'button';
      editBtn.className = 'zh-btn zh-btn-compact';
      editBtn.textContent = 'Edit';
      editBtn.addEventListener('click', () => {
        selectedKey = key;
        renderCanvas();
        renderInspector();
      });

      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'zh-btn zh-btn-compact zh-btn-danger';
      delBtn.textContent = 'Remove';
      delBtn.addEventListener('click', () => {
        delete activeSchema.properties[key];
        activeSchema.required = (activeSchema.required ?? []).filter((r) => r !== key);
        if (selectedKey === key) {
          selectedKey = Object.keys(activeSchema.properties)[0] ?? null;
        }
        refreshAll();
      });

      btns.append(editBtn, delBtn);
      item.append(info, btns);

      item.addEventListener('dragstart', (ev) => {
        draggedFieldKey = key;
        draggedTemplateKind = null;
        ev.dataTransfer?.setData('text/plain', `field:${key}`);
      });
      item.addEventListener('dragover', (ev) => ev.preventDefault());
      item.addEventListener('drop', (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        if (draggedFieldKey) {
          const src = draggedFieldKey;
          draggedFieldKey = null;
          reorderKeys(src, key);
        } else if (draggedTemplateKind) {
          const tpl = PALETTE.find((p) => p.kind === draggedTemplateKind);
          draggedTemplateKind = null;
          if (tpl) addFieldFromTemplate(tpl);
        }
      });

      canvasEl.append(item);
    }
  };

  const renderInspector = (): void => {
    inspectorEl.replaceChildren();
    const field = selectedKey ? activeSchema.properties[selectedKey] : undefined;
    if (!selectedKey || !field) {
      const emptyNote = document.createElement('div');
      emptyNote.className = 'zh-meta-line';
      emptyNote.textContent = 'Select a field on the canvas to edit its labels and validation rules.';
      inspectorEl.append(emptyNote);
      return;
    }

    const reqSet = new Set(activeSchema.required ?? []);
    const enLabel = field['x-zh-labels']?.['en'] ?? selectedKey;
    const bnLabel = field['x-zh-labels']?.['bn'] ?? enLabel;

    const heading = document.createElement('h3');
    heading.className = 'zh-section-title';
    heading.style.marginBottom = '10px';
    heading.textContent = 'Field Inspector: ';
    const keySpan = document.createElement('span');
    keySpan.className = 'zh-num';
    keySpan.textContent = selectedKey;
    heading.append(keySpan);

    const grid = document.createElement('div');
    grid.className = 'zh-form-grid';

    const enField = document.createElement('div');
    enField.className = 'zh-field';
    const enLbl = document.createElement('label');
    enLbl.className = 'zh-label';
    enLbl.textContent = 'English Label';
    const enInput = document.createElement('input');
    enInput.className = 'zh-input';
    enInput.value = enLabel;
    enField.append(enLbl, enInput);

    const bnField = document.createElement('div');
    bnField.className = 'zh-field';
    const bnLbl = document.createElement('label');
    bnLbl.className = 'zh-label';
    bnLbl.textContent = 'Bengali Label (বাংলা)';
    const bnInput = document.createElement('input');
    bnInput.className = 'zh-input';
    bnInput.value = bnLabel;
    bnField.append(bnLbl, bnInput);

    const reqField = document.createElement('div');
    reqField.className = 'zh-field';
    const reqLbl = document.createElement('label');
    reqLbl.className = 'zh-checkbox-row';
    const reqInput = document.createElement('input');
    reqInput.type = 'checkbox';
    reqInput.checked = reqSet.has(selectedKey);
    const reqSpan = document.createElement('span');
    reqSpan.textContent = 'Required Field';
    reqLbl.append(reqInput, reqSpan);
    reqField.append(reqLbl);

    grid.append(enField, bnField, reqField);
    inspectorEl.append(heading, grid);

    const syncLabels = () => {
      field['x-zh-labels'] = {
        en: enInput.value,
        bn: bnInput.value,
      };
      renderCanvas();
      renderPreview();
    };
    enInput.addEventListener('input', syncLabels);
    bnInput.addEventListener('input', syncLabels);
    reqInput.addEventListener('change', () => {
      if (!selectedKey) return;
      const set = new Set(activeSchema.required ?? []);
      if (reqInput.checked) set.add(selectedKey);
      else set.delete(selectedKey);
      activeSchema.required = Array.from(set);
      renderCanvas();
      renderPreview();
    });
  };

  const renderPreview = (): void => {
    previewForm?.destroy();
    previewForm = new context.formRenderer(previewContainer, {
      schema: activeSchema,
      locale: context.locale,
      wasmDb: context.wasmDb,
      apiClient: context.apiClient,
      context: { patient: { gender: 'female', ageYears: 4, ageMonths: 48 } },
      onSubmit: async () => {
        await optimisticWrite(context, 'POST', '/api/v1/platform/config/forms', {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          schema_json: activeSchema,
        });
      },
    });
  };

  const refreshAll = (): void => {
    renderCanvas();
    renderInspector();
    renderPreview();
  };

  select.addEventListener('change', () => {
    const found = schemas.find((s) => s['x-zh-form'].formId === select.value);
    if (found) {
      activeSchema = found;
      selectedKey = Object.keys(activeSchema.properties)[0] ?? null;
      refreshAll();
    }
  });

  saveSchemaBtn.addEventListener('click', async () => {
    saveSchemaBtn.disabled = true;
    statusBox.replaceChildren();
    try {
      const res = await optimisticWrite(context, 'POST', '/api/v1/platform/config/forms', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        schema_json: activeSchema,
      });
      if (!disposed) {
        const alert = document.createElement('div');
        alert.className = 'zh-alert';
        alert.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        alert.textContent = res.syncedToNode
          ? `Schema ${activeSchema['x-zh-form'].formId} published to local SQLite node.`
          : `Schema ${activeSchema['x-zh-form'].formId} saved optimistically in OPFS offline queue.`;
        statusBox.append(alert);
      }
    } catch (err) {
      if (!disposed) {
        const alert = document.createElement('div');
        alert.className = 'zh-alert';
        alert.setAttribute('data-tone', 'crit');
        alert.textContent = err instanceof Error ? err.message : String(err);
        statusBox.append(alert);
      }
    } finally {
      saveSchemaBtn.disabled = false;
    }
  });

  workspaceCol.append(canvasEl, inspectorEl, previewContainer);
  dndLayout.append(paletteCol, workspaceCol);
  panel.append(statusBox, dndLayout);
  container.append(panel);

  refreshAll();

  return () => {
    disposed = true;
    previewForm?.destroy();
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

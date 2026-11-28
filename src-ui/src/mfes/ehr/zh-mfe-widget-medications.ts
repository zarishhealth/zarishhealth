import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-widget-medications', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const patientUid = context.params['patientUid'] ?? 'ZH-BD-PAT-000001';
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'চলমান ওষুধ ও প্রেসক্রিপশন' : 'Active Medications & Prescriptions',
      `Patient: ${patientUid} · FHIR R5 MedicationRequest`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.style.marginBottom = 'var(--space-4)';

  const grid = document.createElement('div');
  grid.className = 'zh-form-grid';

  const itemWrap = document.createElement('div');
  itemWrap.className = 'zh-field';
  itemWrap.innerHTML = `<label class="zh-field-label">Medication Item Code</label><input class="zh-input zh-num" name="medication_code" required placeholder="e.g. AMOX-500-CAP" />`;

  const nameWrap = document.createElement('div');
  nameWrap.className = 'zh-field';
  nameWrap.innerHTML = `<label class="zh-field-label">Medication Name</label><input class="zh-input" name="medication_display" required placeholder="Amoxicillin 500mg Capsule" />`;

  const dosageWrap = document.createElement('div');
  dosageWrap.className = 'zh-field';
  dosageWrap.innerHTML = `<label class="zh-field-label">Dosage Instructions</label><input class="zh-input" name="dosage_instruction" required placeholder="500mg PO TID x 7 days" />`;

  const qtyWrap = document.createElement('div');
  qtyWrap.className = 'zh-field';
  qtyWrap.innerHTML = `<label class="zh-field-label">Quantity</label><input class="zh-input zh-num" name="quantity_requested" type="number" min="1" step="1" required value="21" />`;

  grid.append(itemWrap, nameWrap, dosageWrap, qtyWrap);

  const feedback = document.createElement('div');
  const submitRow = document.createElement('div');
  submitRow.className = 'zh-form-actions';
  const submitBtn = document.createElement('button');
  submitBtn.type = 'submit';
  submitBtn.className = 'zh-btn zh-btn-primary';
  submitBtn.textContent = 'Prescribe Medication';
  submitRow.append(submitBtn);

  form.append(grid, feedback, submitRow);

  const listHost = document.createElement('div');
  panel.append(form, listHost);
  container.append(panel);

  const medsCache = new Map<string, Array<Record<string, unknown>>>();
  const cacheKey = `meds_${patientUid}`;
  const cols = [
    { key: 'uid', label: 'Rx UID' },
    { key: 'medication_code', label: 'Code' },
    { key: 'medication_display', label: 'Medication' },
    { key: 'dosage_instruction', label: 'Sig' },
    { key: 'quantity_requested', label: 'Qty', numeric: true },
    { key: 'status', label: 'Status' },
  ];

  const loadMeds = async (): Promise<void> => {
    listHost.innerHTML = `<div class="zh-skeleton-row"></div>`;
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        `/api/v1/ehr/patients/${encodeURIComponent(patientUid)}/medications`,
      );
      if (disposed) return;
      medsCache.set(cacheKey, rows);
      listHost.replaceChildren(
        createDataTable(cols, rows, 'No active medication prescriptions found for this patient.'),
      );
    } catch {
      if (disposed) return;
      const cached = medsCache.get(cacheKey) ?? [];
      listHost.replaceChildren(
        createDataTable(
          cols,
          cached,
          'Offline medication list empty — newly prescribed orders are saved in OPFS.',
        ),
      );
    }
  };

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite(context, 'POST', '/api/v1/ehr/medications/prescribe', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: patientUid,
        encounter_uid: null,
        medication_code: String(fd.get('medication_code') ?? '').trim(),
        medication_display: String(fd.get('medication_display') ?? '').trim(),
        dosage_instruction: String(fd.get('dosage_instruction') ?? '').trim(),
        quantity_requested: Number(fd.get('quantity_requested') ?? 1),
      });
      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? 'Medication prescribed and ready in Pharmacy Dispensing queue.'
          : 'Offline mode: Prescription saved optimistically in OPFS.';
        feedback.append(ok);
        await loadMeds();
      }
    } catch (err) {
      if (!disposed) {
        const errBox = document.createElement('div');
        errBox.className = 'zh-alert';
        errBox.setAttribute('data-tone', 'crit');
        errBox.textContent = err instanceof Error ? err.message : String(err);
        feedback.append(errBox);
      }
    } finally {
      submitBtn.disabled = false;
    }
  });

  await loadMeds();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

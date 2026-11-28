import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-widget-conditions', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const patientUid = context.params['patientUid'] ?? 'ZH-BD-PAT-000001';
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'রোগ নির্ণয় ও অ্যালার্জি' : 'Conditions & Allergies',
      `Patient: ${patientUid} · FHIR R5 Condition & AllergyIntolerance`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.style.marginBottom = 'var(--space-4)';

  const grid = document.createElement('div');
  grid.className = 'zh-form-grid';

  const codeWrap = document.createElement('div');
  codeWrap.className = 'zh-field';
  codeWrap.innerHTML = `<label class="zh-field-label">ICD-10 Code</label><input class="zh-input zh-num" name="icd10_code" required placeholder="e.g. J06.9 or E11.9" />`;

  const displayWrap = document.createElement('div');
  displayWrap.className = 'zh-field';
  displayWrap.innerHTML = `<label class="zh-field-label">Clinical Description</label><input class="zh-input" name="display" required placeholder="Acute upper respiratory infection" />`;

  const statusWrap = document.createElement('div');
  statusWrap.className = 'zh-field';
  statusWrap.innerHTML = `<label class="zh-field-label">Clinical Status</label><select class="zh-select" name="clinical_status"><option value="active">Active</option><option value="resolved">Resolved</option></select>`;

  grid.append(codeWrap, displayWrap, statusWrap);

  const feedback = document.createElement('div');
  const submitRow = document.createElement('div');
  submitRow.className = 'zh-form-actions';
  const submitBtn = document.createElement('button');
  submitBtn.type = 'submit';
  submitBtn.className = 'zh-btn zh-btn-primary';
  submitBtn.textContent = 'Record Diagnosis';
  submitRow.append(submitBtn);

  form.append(grid, feedback, submitRow);

  const listHost = document.createElement('div');
  panel.append(form, listHost);
  container.append(panel);

  const problemsCache = new Map<string, Array<Record<string, unknown>>>();
  const cacheKey = `problems_${patientUid}`;
  const cols = [
    { key: 'uid', label: 'Problem UID' },
    { key: 'resource_type', label: 'FHIR Resource' },
    { key: 'code', label: 'Code' },
    { key: 'display', label: 'Condition / Allergy' },
    { key: 'clinical_status', label: 'Status' },
    { key: 'recorded_at', label: 'Recorded' },
  ];

  const loadProblems = async (): Promise<void> => {
    listHost.innerHTML = `<div class="zh-skeleton-row"></div>`;
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        `/api/v1/ehr/patients/${encodeURIComponent(patientUid)}/problems`,
      );
      if (disposed) return;
      problemsCache.set(cacheKey, rows);
      listHost.replaceChildren(
        createDataTable(cols, rows, 'No active conditions or allergies recorded for this patient.'),
      );
    } catch {
      if (disposed) return;
      const cached = problemsCache.get(cacheKey) ?? [];
      listHost.replaceChildren(
        createDataTable(
          cols,
          cached,
          'Offline problem list empty — newly recorded diagnoses are preserved in OPFS.',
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
      const res = await optimisticWrite(context, 'POST', '/api/v1/ehr/conditions', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: patientUid,
        encounter_uid: null,
        icd10_code: String(fd.get('icd10_code') ?? '').trim(),
        display: String(fd.get('display') ?? '').trim(),
        clinical_status: String(fd.get('clinical_status') ?? 'active'),
      });
      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? 'Condition recorded to patient chart and queued for sync.'
          : 'Offline mode: Condition saved optimistically in OPFS.';
        feedback.append(ok);
        await loadProblems();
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

  await loadProblems();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

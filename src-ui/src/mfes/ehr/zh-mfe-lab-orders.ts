import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-lab-orders', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const resultsBtn = document.createElement('button');
  resultsBtn.type = 'button';
  resultsBtn.className = 'zh-btn zh-btn-compact';
  resultsBtn.textContent = 'View Critical Results';
  resultsBtn.addEventListener('click', () => context.navigate('/ehr/lab/results'));

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ল্যাব পরীক্ষা অর্ডার' : 'Laboratory Orders (ServiceRequest)',
      `${context.hierarchy.site?.name ?? siteUid} · LOINC Diagnostic Requisitions`,
      resultsBtn,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Patient UID</label>
        <input class="zh-input zh-num" name="patient_uid" required placeholder="ZH-BD-PAT-000001" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">LOINC Test Code</label>
        <input class="zh-input zh-num" name="loinc_code" required placeholder="58410-2" value="58410-2" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Test Panel Name</label>
        <input class="zh-input" name="test_name" required placeholder="Complete Blood Count (CBC)" value="Complete Blood Count (CBC)" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Priority</label>
        <select class="zh-select" name="priority">
          <option value="routine">Routine</option>
          <option value="urgent">Urgent</option>
          <option value="stat">STAT</option>
        </select>
      </div>
    </div>
    <div class="zh-lab-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Create Lab Requisition & Barcode</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-lab-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite<{ uid?: string; specimen_barcode?: string }>(
        context,
        'POST',
        '/api/v1/ehr/lab/orders',
        {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          patient_uid: String(fd.get('patient_uid') ?? '').trim(),
          encounter_uid: null,
          loinc_code: String(fd.get('loinc_code') ?? '').trim(),
          test_name: String(fd.get('test_name') ?? '').trim(),
          priority: String(fd.get('priority') ?? 'routine'),
        },
      );
      if (!disposed) {
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Order ${res.response?.uid ?? ''} created · Specimen Barcode: ${res.response?.specimen_barcode ?? 'Generated'}.`
          : 'Offline mode: Lab order requisition queued optimistically in OPFS.';
        feedback.append(ok);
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

  panel.append(form);
  container.append(panel);

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-immunization', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
  const today = new Date().toISOString().slice(0, 10);

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'টিকা কার্যক্রম ও বকেয়া তালিকা (EPI)' : 'EPI Immunization & Overdue Tracking',
      `${context.hierarchy.site?.name ?? siteUid} · FHIR R5 Immunization`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.style.marginBottom = 'var(--space-4)';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Patient UID</label>
        <input class="zh-input zh-num" name="patient_uid" required placeholder="ZH-BD-PAT-000001" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Vaccine Code</label>
        <input class="zh-input zh-num" name="vaccine_code" required value="PENTA" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Vaccine Display Name</label>
        <input class="zh-input" name="vaccine_display" required value="Pentavalent (DTP-HepB-Hib)" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Dose Number</label>
        <input class="zh-input zh-num" name="dose_number" type="number" min="1" max="5" required value="1" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Vaccine Lot Number</label>
        <input class="zh-input zh-num" name="lot_number" required placeholder="LOT-EPI-2026A" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Administered Date</label>
        <input class="zh-input zh-num" name="administered_date" type="date" required />
      </div>
    </div>
    <div class="zh-epi-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Record Vaccine Dose</button>
    </div>
  `;

  const dateInput = form.querySelector('input[name="administered_date"]') as HTMLInputElement;
  dateInput.value = today;
  const feedback = form.querySelector('.zh-epi-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;
  const overdueHost = document.createElement('div');

  panel.append(form, overdueHost);
  container.append(panel);

  const epiCache = new Map<string, Array<Record<string, unknown>>>();
  const cacheKey = `epi_overdue_${siteUid}`;
  const cols = [
    { key: 'uid', label: 'Record UID' },
    { key: 'patient_uid', label: 'Patient UID' },
    { key: 'vaccine_code', label: 'Vaccine' },
    { key: 'dose_number', label: 'Dose', numeric: true },
    { key: 'next_due_date', label: 'Due Date' },
  ];

  const loadOverdue = async (): Promise<void> => {
    overdueHost.innerHTML = `<div class="zh-skeleton-row"></div>`;
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        '/api/v1/ehr/immunizations/overdue',
      );
      if (disposed) return;
      epiCache.set(cacheKey, rows);
      overdueHost.replaceChildren(createDataTable(cols, rows, 'No overdue EPI doses flagged at this site.'));
    } catch {
      if (disposed) return;
      const cached = epiCache.get(cacheKey) ?? [];
      overdueHost.replaceChildren(
        createDataTable(cols, cached, 'Offline EPI mode — vaccine doses recorded here are cached in OPFS.'),
      );
    }
  };

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite(context, 'POST', '/api/v1/ehr/immunizations', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: String(fd.get('patient_uid') ?? '').trim(),
        vaccine_code: String(fd.get('vaccine_code') ?? '').trim(),
        vaccine_display: String(fd.get('vaccine_display') ?? '').trim(),
        dose_number: Number(fd.get('dose_number') ?? 1),
        lot_number: String(fd.get('lot_number') ?? '').trim(),
        administered_date: String(fd.get('administered_date') ?? today),
      });
      if (!disposed) {
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? 'EPI immunization recorded and next due date computed.'
          : 'Offline mode: EPI dose saved optimistically in OPFS.';
        feedback.append(ok);
        await loadOverdue();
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

  await loadOverdue();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

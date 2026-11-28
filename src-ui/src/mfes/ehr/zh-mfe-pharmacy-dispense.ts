import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-pharmacy-dispense', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const stockBtn = document.createElement('button');
  stockBtn.type = 'button';
  stockBtn.className = 'zh-btn zh-btn-compact';
  stockBtn.textContent = 'View FEFO Stock';
  stockBtn.addEventListener('click', () => context.navigate('/erp/inventory'));

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ফার্মেসি ওষুধ বিতরণ (FEFO)' : 'Pharmacy Dispensing (FHIR R5 -> FEFO Stock)',
      `${context.hierarchy.site?.name ?? siteUid} · Automatic MedicationDispensed event bus deduction`,
      stockBtn,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Medication Request UID</label>
        <input class="zh-input zh-num" name="medication_request_uid" required placeholder="ZH-BD-RX-000001" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Quantity Dispensed</label>
        <input class="zh-input zh-num" name="quantity_dispensed" type="number" min="1" step="1" required value="10" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Override Batch UID (Optional)</label>
        <input class="zh-input zh-num" name="batch_uid" placeholder="Leave blank for automatic FEFO batch" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Counseling Notes</label>
        <input class="zh-input" name="notes" placeholder="Take with food; finish full course" />
      </div>
    </div>
    <div class="zh-pharm-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Dispense & Deduct FEFO Stock</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-pharm-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    const batchRaw = String(fd.get('batch_uid') ?? '').trim();
    const notesRaw = String(fd.get('notes') ?? '').trim();

    try {
      const res = await optimisticWrite<{ uid?: string; batch_uid?: string }>(
        context,
        'POST',
        '/api/v1/ehr/medications/dispense',
        {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          dispenser_uid: context.session?.user_uid ?? 'SYSTEM',
          medication_request_uid: String(fd.get('medication_request_uid') ?? '').trim(),
          batch_uid: batchRaw.length > 0 ? batchRaw : null,
          quantity_dispensed: Number(fd.get('quantity_dispensed') ?? 1),
          notes: notesRaw.length > 0 ? notesRaw : null,
        },
      );
      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Dispense ${res.response?.uid ?? ''} completed (batch ${res.response?.batch_uid ?? 'FEFO'}) and stock ledger updated.`
          : 'Offline mode: Pharmacy dispense queued optimistically in OPFS.';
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

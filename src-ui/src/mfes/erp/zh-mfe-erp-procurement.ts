import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-erp-procurement', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const grantsBtn = document.createElement('button');
  grantsBtn.type = 'button';
  grantsBtn.className = 'zh-btn zh-btn-compact';
  grantsBtn.textContent = 'Check Donor Grants';
  grantsBtn.addEventListener('click', () => context.navigate('/erp/grants'));

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ক্রয় ব্যবস্থাপনা (PR -> PO -> GRN)' : 'Humanitarian Procurement (PR -> RFQ -> PO -> GRN)',
      `${context.hierarchy.site?.name ?? siteUid} · Real-time Donor Grant Budget Gate`,
      grantsBtn,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Donor Grant UID</label>
        <input class="zh-input zh-num" name="grant_uid" required placeholder="ZH-BD-GRNT-000001" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Currency</label>
        <input class="zh-input" name="currency" required value="${context.hierarchy.country?.currency ?? 'USD'}" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Item Code</label>
        <input class="zh-input zh-num" name="item_code" required value="ORS-SACHET-1L" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Description</label>
        <input class="zh-input" name="description" required value="Oral Rehydration Salts (Box of 100)" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Quantity</label>
        <input class="zh-input zh-num" name="quantity" type="number" min="1" required value="50" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Unit Price</label>
        <input class="zh-input zh-num" name="unit_price" type="number" min="0.01" step="0.01" required value="8.50" />
      </div>
    </div>
    <div class="zh-pr-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Submit Purchase Request (Budget Checked)</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-pr-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite<{ uid?: string; stage?: string; total_amount?: number }>(
        context,
        'POST',
        '/api/v1/erp/procurement/pr',
        {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          grant_uid: String(fd.get('grant_uid') ?? '').trim(),
          currency: String(fd.get('currency') ?? 'USD').trim(),
          line_items: [
            {
              item_code: String(fd.get('item_code') ?? '').trim(),
              description: String(fd.get('description') ?? '').trim(),
              quantity: Number(fd.get('quantity') ?? 1),
              unit_price: Number(fd.get('unit_price') ?? 1),
            },
          ],
        },
      );
      if (!disposed) {
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Purchase Request ${res.response?.uid ?? ''} approved (${res.response?.stage ?? 'PR'}) after grant budget verification.`
          : 'Offline mode: Purchase Request queued optimistically in OPFS pending grant verification.';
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

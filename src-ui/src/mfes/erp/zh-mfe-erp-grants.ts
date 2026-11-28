import { createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-erp-grants', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'দাতা অনুদান ও বাজেট যাচাই' : 'Donor Grants & Budget Guardrail',
      `${context.hierarchy.project?.name ?? siteUid} · Real-time restricted fund ceiling check`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Grant UID</label>
        <input class="zh-input zh-num" name="grant_uid" required placeholder="ZH-BD-GRNT-000001" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Requested Amount</label>
        <input class="zh-input zh-num" name="requested_amount" type="number" min="1" step="0.01" required value="500" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Currency</label>
        <input class="zh-input" name="currency" required value="${context.hierarchy.country?.currency ?? 'USD'}" />
      </div>
    </div>
    <div class="zh-grant-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Verify Available Grant Budget</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-grant-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await context.apiClient.requestHttp<{
        approved?: boolean;
        remaining_budget?: number;
        reason?: string;
      }>('POST', '/api/v1/erp/grants/check-budget', {
        grant_uid: String(fd.get('grant_uid') ?? '').trim(),
        requested_amount: Number(fd.get('requested_amount') ?? 0),
        currency: String(fd.get('currency') ?? 'USD').trim(),
      });
      if (!disposed) {
        const ok = Boolean(res.approved);
        const box = document.createElement('div');
        box.className = 'zh-alert';
        box.setAttribute('data-tone', ok ? 'ok' : 'crit');
        box.textContent = ok
          ? `Budget approved · Remaining unrestricted ceiling: ${res.remaining_budget ?? 0}`
          : `Budget rejected: ${res.reason ?? 'Insufficient funds'}`;
        feedback.append(box);
      }
    } catch (err) {
      if (!disposed) {
        const errBox = document.createElement('div');
        errBox.className = 'zh-alert';
        errBox.setAttribute('data-tone', 'warn');
        errBox.textContent = `Grant verification unavailable offline: ${err instanceof Error ? err.message : String(err)}`;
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

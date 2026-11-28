import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-erp-warehouse', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'গুদাম ও কোল্ড চেইন লগ' : 'Warehouse & WHO Cold Chain Telemetry',
      `${context.hierarchy.site?.name ?? siteUid} · Safe EPI Range: 2.0°C – 8.0°C`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Cold Chain Refrigerator Unit</label>
        <input class="zh-input" name="unit_name" required value="ILR-VACCINE-01" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Recorded Temperature (°C)</label>
        <input class="zh-input zh-num" name="temperature_c" type="number" step="0.1" required value="4.2" />
      </div>
    </div>
    <div class="zh-cc-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Log Cold Chain Reading</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-cc-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    const tempVal = Number(fd.get('temperature_c') ?? 4.0);
    const localExcursion = tempVal < 2.0 || tempVal > 8.0;

    try {
      const res = await optimisticWrite<{ excursion?: boolean; temperature_c?: number }>(
        context,
        'POST',
        '/api/v1/erp/warehouse/cold-chain',
        {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          unit_name: String(fd.get('unit_name') ?? '').trim(),
          temperature_c: tempVal,
        },
      );
      if (!disposed) {
        const excursion = res.response?.excursion ?? localExcursion;
        const reportedTemp = res.response?.temperature_c ?? tempVal;
        const box = document.createElement('div');
        box.className = 'zh-alert';
        box.setAttribute('data-tone', excursion ? 'crit' : res.syncedToNode ? 'ok' : 'warn');
        box.textContent = excursion
          ? `EXCURSION ALERT: ${reportedTemp}°C is outside the safe 2.0–8.0°C EPI cold chain window!`
          : res.syncedToNode
            ? `Cold chain log recorded: ${reportedTemp}°C (within WHO 2.0–8.0°C range).`
            : `Offline mode: Cold chain log (${reportedTemp}°C) saved optimistically in OPFS.`;
        feedback.append(box);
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

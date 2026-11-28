import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-erp-fleet', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'অ্যাম্বুলেন্স ও যানবাহন ডিসপ্যাচ' : 'Ambulance & Field Vehicle Dispatch',
      `${context.hierarchy.site?.name ?? siteUid} · Odometer & Referral Transport Log`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Vehicle Callsign</label>
        <input class="zh-input zh-num" name="vehicle_callsign" required value="AMB-CXB-04" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Driver Staff UID</label>
        <input class="zh-input zh-num" name="driver_uid" required placeholder="ZH-BD-HR-000012" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Mission / Purpose</label>
        <input class="zh-input" name="purpose" required placeholder="Emergency obstetric referral to Sadar Hospital" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Odometer Start (km)</label>
        <input class="zh-input zh-num" name="odometer_start_km" type="number" min="0" required value="42150" />
      </div>
    </div>
    <div class="zh-fleet-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Dispatch Vehicle</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-fleet-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite<{ uid?: string; status?: string }>(
        context,
        'POST',
        '/api/v1/erp/fleet/dispatch',
        {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          vehicle_callsign: String(fd.get('vehicle_callsign') ?? '').trim(),
          driver_uid: String(fd.get('driver_uid') ?? '').trim(),
          purpose: String(fd.get('purpose') ?? '').trim(),
          odometer_start_km: Number(fd.get('odometer_start_km') ?? 0),
        },
      );
      if (!disposed) {
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Dispatch ${res.response?.uid ?? ''} active (${res.response?.status ?? 'DISPATCHED'}).`
          : 'Offline mode: Vehicle dispatch saved optimistically in OPFS.';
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

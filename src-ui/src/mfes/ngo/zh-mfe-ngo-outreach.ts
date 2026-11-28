import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const inMemoryOutreachCache = new Map<string, Array<Record<string, unknown>>>();

const bridge = createLifecycleBridge('zh-mfe-ngo-outreach', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const stack = document.createElement('div');
  stack.className = 'zh-mobile-stack';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'কমিউনিটি স্বাস্থ্য সেবা ও রেফারেল (CHW)' : 'Mobile-First CHW Outreach & Referral',
      `${context.hierarchy.site?.name ?? siteUid} · Door-to-Door Field Companion`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-field">
      <label class="zh-field-label">Beneficiary UID</label>
      <input class="zh-input zh-num" name="beneficiary_uid" required placeholder="ZH-BD-BEN-000001" />
    </div>
    <div class="zh-field">
      <label class="zh-field-label">Referral Urgency</label>
      <select class="zh-select" name="referral_urgency">
        <option value="">No clinical referral needed</option>
        <option value="ROUTINE">Routine Health Post Follow-up</option>
        <option value="URGENT">Urgent Same-Day Clinic</option>
        <option value="EMERGENCY">Emergency Stabilization / Ambulance</option>
      </select>
    </div>
    <div class="zh-field">
      <label class="zh-field-label">Destination Health Facility UID</label>
      <input class="zh-input zh-num" name="referred_to_site_uid" />
    </div>
    <div class="zh-field">
      <label class="zh-field-label">Household Visit Observations (MUAC / Fever / ANC)</label>
      <textarea class="zh-textarea" name="visit_notes" rows="3" required placeholder="MUAC screening 11.4cm, referred for SAM stabilization"></textarea>
    </div>
    <div class="zh-grid-2">
      <div class="zh-field">
        <label class="zh-field-label">GPS Latitude</label>
        <input class="zh-input zh-num" name="latitude" type="number" step="0.000001" placeholder="21.214500" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">GPS Longitude</label>
        <input class="zh-input zh-num" name="longitude" type="number" step="0.000001" placeholder="92.154200" />
      </div>
    </div>
    <div style="display:flex;flex-wrap:wrap;gap:10px;">
      <button type="button" class="zh-btn" id="zh-chw-gps-btn">Capture GPS Coordinates</button>
      <button type="submit" class="zh-btn zh-btn-primary">Save Visit & Dispatch Referral</button>
    </div>
    <div class="zh-chw-feedback"></div>
  `;

  const refSiteInput = form.querySelector('input[name="referred_to_site_uid"]') as HTMLInputElement;
  refSiteInput.value = siteUid;
  const gpsBtn = form.querySelector('#zh-chw-gps-btn') as HTMLButtonElement;
  const latInput = form.querySelector('input[name="latitude"]') as HTMLInputElement;
  const lonInput = form.querySelector('input[name="longitude"]') as HTMLInputElement;
  const feedback = form.querySelector('.zh-chw-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  const setWarnFeedback = (msg: string): void => {
    feedback.replaceChildren();
    const warn = document.createElement('div');
    warn.className = 'zh-alert';
    warn.setAttribute('data-tone', 'warn');
    warn.textContent = msg;
    feedback.append(warn);
  };

  gpsBtn.addEventListener('click', () => {
    if (typeof navigator === 'undefined' || !navigator.geolocation) {
      setWarnFeedback('Geolocation unavailable; enter coordinates manually if needed.');
      return;
    }
    gpsBtn.disabled = true;
    navigator.geolocation.getCurrentPosition(
      (pos) => {
        if (!disposed) {
          latInput.value = pos.coords.latitude.toFixed(6);
          lonInput.value = pos.coords.longitude.toFixed(6);
          gpsBtn.disabled = false;
        }
      },
      (err) => {
        if (!disposed) {
          setWarnFeedback(`GPS error: ${err.message}`);
          gpsBtn.disabled = false;
        }
      },
      { enableHighAccuracy: true, timeout: 6000 },
    );
  });

  const referralsPanel = document.createElement('section');
  referralsPanel.className = 'zh-panel';
  referralsPanel.append(
    createPanelHeader(
      'Active Clinic Referrals Queue',
      `${context.hierarchy.site?.name ?? siteUid} · Pending CHW Referrals`,
    ),
  );
  const tableHost = document.createElement('div');
  referralsPanel.append(tableHost);

  const cacheKey = `zh_cache_chw_refs_${siteUid}`;
  const cols = [
    { key: 'uid', label: 'Visit UID' },
    { key: 'beneficiary_uid', label: 'Beneficiary UID' },
    { key: 'referral_urgency', label: 'Urgency' },
    { key: 'visit_notes', label: 'Notes' },
    { key: 'visited_at', label: 'Visited At' },
  ];

  const loadReferrals = async (): Promise<void> => {
    tableHost.replaceChildren();
    const skel = document.createElement('div');
    skel.className = 'zh-skeleton-row';
    tableHost.append(skel);
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        '/api/v1/ngo/outreach/referrals',
      );
      if (disposed) return;
      inMemoryOutreachCache.set(cacheKey, rows);
      tableHost.replaceChildren(
        createDataTable(cols, rows, 'No incoming CHW clinic referrals pending for this site.'),
      );
    } catch {
      if (disposed) return;
      const cached = inMemoryOutreachCache.get(cacheKey) ?? [];
      tableHost.replaceChildren(
        createDataTable(
          cols,
          cached,
          'Offline CHW mode — logged home visits & referrals are stored in OPFS.',
        ),
      );
    }
  };

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    const refSite = String(fd.get('referred_to_site_uid') ?? '').trim();
    const urgency = String(fd.get('referral_urgency') ?? '').trim();
    const latRaw = String(fd.get('latitude') ?? '').trim();
    const lonRaw = String(fd.get('longitude') ?? '').trim();

    try {
      const res = await optimisticWrite(context, 'POST', '/api/v1/ngo/outreach/visits', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        chw_uid: context.session?.user_uid ?? 'SYSTEM',
        beneficiary_uid: String(fd.get('beneficiary_uid') ?? '').trim(),
        visit_notes: String(fd.get('visit_notes') ?? '').trim(),
        referred_to_site_uid: urgency.length > 0 && refSite.length > 0 ? refSite : null,
        referral_urgency: urgency.length > 0 ? urgency : null,
        latitude: latRaw.length > 0 ? Number(latRaw) : null,
        longitude: lonRaw.length > 0 ? Number(lonRaw) : null,
      });
      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? 'CHW home visit and referral logged successfully.'
          : 'Offline CHW mode: Visit & referral saved optimistically in OPFS.';
        feedback.append(ok);
        await loadReferrals();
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
  stack.append(panel, referralsPanel);
  container.append(stack);
  await loadReferrals();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

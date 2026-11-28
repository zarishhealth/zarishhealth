import type { CachedPatientRow } from '@db-wasm/types';
import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext, FhirPatient } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-patient-registration', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;

  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
  const countryCode = context.hierarchy.country?.isoCountryCode ?? 'BD';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'রোগী নিবন্ধন (FHIR R5)' : 'FHIR R5 Patient Registration',
      `${context.hierarchy.site?.name ?? siteUid} · ${countryCode} · Real-Time Deduplication`,
    ),
  );

  const dupBanner = document.createElement('div');
  dupBanner.className = 'zh-alert';
  dupBanner.setAttribute('data-tone', 'warn');
  dupBanner.hidden = true;
  dupBanner.style.marginBottom = '12px';

  const status = document.createElement('div');
  status.className = 'zh-alert';
  status.hidden = true;
  status.style.marginBottom = '12px';

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-given">Given Name *</label>
        <input class="zh-input" id="zh-reg-given" name="given_name" required />
      </div>
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-family">Family Name *</label>
        <input class="zh-input" id="zh-reg-family" name="family_name" required />
      </div>
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-gender">Administrative Gender *</label>
        <select class="zh-select" id="zh-reg-gender" name="gender" required>
          <option value="female">Female</option>
          <option value="male">Male</option>
          <option value="other">Other</option>
          <option value="unknown">Unknown</option>
        </select>
      </div>
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-dob">Birth Date *</label>
        <input class="zh-input zh-num" id="zh-reg-dob" name="birth_date" type="date" required />
      </div>
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-nid">Camp / National ID</label>
        <input class="zh-input zh-num" id="zh-reg-nid" name="national_or_camp_id" />
      </div>
      <div class="zh-field">
        <label class="zh-label" for="zh-reg-phone">Phone Number</label>
        <input class="zh-input zh-num" id="zh-reg-phone" name="phone" />
      </div>
    </div>
    <label class="zh-checkbox-row">
      <input type="checkbox" id="zh-reg-allow-dup" name="allow_possible_duplicate" />
      <span>Confirm patient is distinct if a possible phonetic/ID duplicate warning appears</span>
    </label>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Register FHIR Patient</button>
    </div>
  `;

  const givenEl = form.querySelector<HTMLInputElement>('#zh-reg-given');
  const familyEl = form.querySelector<HTMLInputElement>('#zh-reg-family');
  const nidEl = form.querySelector<HTMLInputElement>('#zh-reg-nid');
  const dupCheckbox = form.querySelector<HTMLInputElement>('#zh-reg-allow-dup');

  const checkDuplicatesRealtime = async (): Promise<void> => {
    const query = (nidEl?.value.trim() || `${givenEl?.value.trim() ?? ''} ${familyEl?.value.trim() ?? ''}`).trim();
    if (query.length < 2) {
      dupBanner.hidden = true;
      return;
    }

    try {
      const wasmRes = await context.wasmDb.searchPatients(siteUid, query, 5);
      if (disposed) return;

      const matches: CachedPatientRow[] = wasmRes.rows;
      if (matches.length === 0) {
        dupBanner.hidden = true;
        return;
      }

      dupBanner.replaceChildren();
      const textSpan = document.createElement('span');
      const top = matches[0];
      textSpan.textContent = `Possible duplicate patient(s) in local edge cache (${matches.length} found): ${top?.givenName ?? ''} ${top?.familyName ?? ''} (${top?.uid ?? ''}, DOB: ${top?.birthDate ?? ''}).`;

      const openBtn = document.createElement('button');
      openBtn.type = 'button';
      openBtn.className = 'zh-btn zh-btn-compact';
      openBtn.textContent = 'Open Existing Chart';
      openBtn.addEventListener('click', () => {
        if (top) context.navigate(`/ehr/patients/${encodeURIComponent(top.uid)}/chart`);
      });

      dupBanner.append(textSpan, openBtn);
      dupBanner.hidden = false;
    } catch {
      dupBanner.hidden = true;
    }
  };

  givenEl?.addEventListener('input', () => {
    void checkDuplicatesRealtime();
  });
  familyEl?.addEventListener('input', () => {
    void checkDuplicatesRealtime();
  });
  nidEl?.addEventListener('input', () => {
    void checkDuplicatesRealtime();
  });

  form.addEventListener('submit', async (evt) => {
    evt.preventDefault();
    const fd = new FormData(form);
    const given = String(fd.get('given_name') ?? '').trim();
    const family = String(fd.get('family_name') ?? '').trim();
    const gender = String(fd.get('gender') ?? 'unknown');
    const birthDate = String(fd.get('birth_date') ?? '');
    const nid = String(fd.get('national_or_camp_id') ?? '').trim() || null;
    const phone = String(fd.get('phone') ?? '').trim() || null;
    const allowDup = Boolean(dupCheckbox?.checked);

    const payload = {
      country_code: countryCode,
      site_uid: siteUid,
      actor_uid: context.session?.user_uid ?? 'SYSTEM',
      national_or_camp_id: nid,
      given_name: given,
      family_name: family,
      gender,
      birth_date: birthDate,
      phone,
      biometric_hash: null,
      allow_possible_duplicate: allowDup,
    };

    try {
      const writeRes = await optimisticWrite<FhirPatient>(
        context,
        'POST',
        '/api/v1/ehr/patients',
        payload,
      );

      const assignedUid = writeRes.response?.id ?? `ZH-${countryCode}-PAT-OFF-${Date.now().toString().slice(-6)}`;
      await context.wasmDb.upsertPatients([
        {
          uid: assignedUid,
          siteUid,
          nationalOrCampId: nid,
          givenName: given,
          familyName: family,
          gender,
          birthDate,
          phone,
          updatedAt: new Date().toISOString(),
        },
      ]);

      if (!disposed) {
        status.setAttribute('data-tone', writeRes.syncedToNode ? 'ok' : 'warn');
        status.textContent = writeRes.syncedToNode
          ? `Registered Patient ${assignedUid} and indexed in local WASM cache.`
          : `Offline optimistic registration saved (${assignedUid}) in OPFS edge cache.`;
        status.hidden = false;
        dupBanner.hidden = true;
        form.reset();
      }
    } catch (err) {
      if (!disposed) {
        status.setAttribute('data-tone', 'crit');
        status.textContent = err instanceof Error ? err.message : String(err);
        status.hidden = false;
      }
    }
  });

  panel.append(dupBanner, status, form);
  container.append(panel);

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

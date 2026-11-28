import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-ngo-beneficiary', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'উপকারভোগী নিবন্ধন ও অনুসন্ধান' : 'NGO Beneficiary Registry & Vulnerability Scoring',
      `${context.hierarchy.site?.name ?? siteUid} · OPFS SQLite-WASM cached lookup`,
    ),
  );

  const searchRow = document.createElement('div');
  searchRow.style.display = 'flex';
  searchRow.style.gap = '8px';
  searchRow.style.marginBottom = 'var(--space-4)';

  const searchInput = document.createElement('input');
  searchInput.className = 'zh-input';
  searchInput.placeholder = 'Search cached households / beneficiary name or UID (<15ms)...';
  searchRow.append(searchInput);

  const searchMeta = document.createElement('div');
  searchMeta.className = 'zh-meta-line zh-num';
  searchMeta.style.marginBottom = 'var(--space-3)';

  const resultsHost = document.createElement('div');
  resultsHost.style.marginBottom = 'var(--space-5)';

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <h2 class="zh-section-title">Enroll Household / Beneficiary</h2>
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Full Name</label>
        <input class="zh-input" name="full_name" required placeholder="Fatema Khatun" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Gender</label>
        <select class="zh-select" name="gender">
          <option value="female">Female</option>
          <option value="male">Male</option>
          <option value="other">Other</option>
        </select>
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Age (Years)</label>
        <input class="zh-input zh-num" name="age_years" type="number" min="0" max="120" required value="29" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Existing Household UID (Optional)</label>
        <input class="zh-input zh-num" name="existing_household_uid" placeholder="Blank creates new Household UID" />
      </div>
      <div class="zh-field zh-field-span-2">
        <label class="zh-field-label">Vulnerability Criteria</label>
        <div style="display:flex;flex-wrap:wrap;gap:12px;">
          <label class="zh-checkbox-row"><input type="checkbox" name="single_female_headed" /> <span>Female-headed HH</span></label>
          <label class="zh-checkbox-row"><input type="checkbox" name="displaced_or_damaged_shelter" /> <span>Displaced / Damaged Shelter</span></label>
          <label class="zh-checkbox-row"><input type="checkbox" name="pregnant_or_lactating" /> <span>Pregnant / Lactating</span></label>
          <label class="zh-checkbox-row"><input type="checkbox" name="acute_malnutrition_in_household" /> <span>SAM / MAM in HH</span></label>
        </div>
      </div>
    </div>
    <div class="zh-ben-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Enroll Beneficiary & Score Vulnerability</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-ben-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  const runWasmSearch = async (query: string): Promise<void> => {
    try {
      const res = await context.wasmDb.searchBeneficiaries(siteUid, query, 20);
      if (disposed) return;
      searchMeta.textContent = `Local OPFS cache: ${res.rows.length} match(es) in ${res.elapsedMs.toFixed(1)}ms`;
      resultsHost.replaceChildren(
        createDataTable(
          [
            { key: 'uid', label: 'Beneficiary UID' },
            { key: 'householdCode', label: 'Household UID' },
            { key: 'headName', label: 'Full Name' },
            { key: 'householdSize', label: 'HH Size', numeric: true },
            { key: 'vulnerabilityScore', label: 'Vulnerability Score', numeric: true },
          ],
          res.rows as unknown as Array<Record<string, unknown>>,
          'No cached beneficiaries match this query.',
        ),
      );
    } catch (err) {
      if (!disposed) {
        searchMeta.textContent = `WASM lookup unavailable: ${err instanceof Error ? err.message : String(err)}`;
      }
    }
  };

  searchInput.addEventListener('input', () => {
    void runWasmSearch(searchInput.value);
  });

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    const hhRaw = String(fd.get('existing_household_uid') ?? '').trim();
    const fullName = String(fd.get('full_name') ?? '').trim();
    const femaleHeaded = fd.get('single_female_headed') !== null;
    const displaced = fd.get('displaced_or_damaged_shelter') !== null;
    const plw = fd.get('pregnant_or_lactating') !== null;
    const sam = fd.get('acute_malnutrition_in_household') !== null;
    const computedScore = (femaleHeaded ? 20 : 0) + (displaced ? 25 : 0) + (plw ? 15 : 0) + (sam ? 30 : 0);

    try {
      const res = await optimisticWrite<{
        uid: string;
        household_uid: string;
        full_name: string;
        gender: string;
        vulnerability_score: number;
        site_uid: string;
      }>(context, 'POST', '/api/v1/ngo/beneficiaries', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        existing_household_uid: hhRaw.length > 0 ? hhRaw : null,
        full_name: fullName,
        gender: String(fd.get('gender') ?? 'female'),
        age_years: Number(fd.get('age_years') ?? 0),
        vulnerability_factors: {
          single_female_headed: femaleHeaded,
          child_or_elderly_headed: false,
          displaced_or_damaged_shelter: displaced,
          chronic_illness_or_disability: false,
          pregnant_or_lactating: plw,
          acute_malnutrition_in_household: sam,
        },
      });

      const enrolled = res.response;
      const benUid = enrolled?.uid ?? `ZH-${context.hierarchy.country?.isoCountryCode ?? 'BD'}-BEN-OFF-${Date.now().toString().slice(-6)}`;
      const hhUid = (enrolled?.household_uid ?? hhRaw) || `HH-${Date.now().toString().slice(-6)}`;
      const score = enrolled?.vulnerability_score ?? computedScore;

      await context.wasmDb.upsertBeneficiaries([
        {
          uid: benUid,
          siteUid: enrolled?.site_uid ?? siteUid,
          householdCode: hhUid,
          headName: enrolled?.full_name ?? fullName,
          householdSize: 1,
          vulnerabilityScore: score,
          updatedAt: new Date().toISOString(),
        },
      ]);

      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Enrolled ${benUid} (Household ${hhUid}) · Vulnerability Score: ${score}.`
          : `Offline mode: Enrolled ${benUid} optimistically into OPFS (Score: ${score}).`;
        feedback.append(ok);
        await runWasmSearch(searchInput.value);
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

  panel.append(searchRow, searchMeta, resultsHost, form);
  container.append(panel);
  await runWasmSearch('');

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

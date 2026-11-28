import type { CachedPatientRow } from '@db-wasm/types';
import { createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-patient-search', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;

  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
  const siteName = context.hierarchy.site?.name ?? siteUid;

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const actions = document.createElement('div');
  actions.style.display = 'flex';
  actions.style.gap = '8px';

  const registerBtn = document.createElement('button');
  registerBtn.type = 'button';
  registerBtn.className = 'zh-btn zh-btn-compact';
  registerBtn.textContent = 'Register Patient';
  registerBtn.addEventListener('click', () => context.navigate('/ehr/patients/register'));

  const syncBtn = document.createElement('button');
  syncBtn.type = 'button';
  syncBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  syncBtn.textContent = 'Sync Site Index to WASM';

  actions.append(registerBtn, syncBtn);

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'রোগী অনুসন্ধান (SQLite-WASM)' : 'Instant Patient Lookup',
      `${siteName} · OPFS / SQLite-WASM Edge Index`,
      actions,
    ),
  );

  const searchRow = document.createElement('div');
  searchRow.className = 'zh-grid-2';

  const searchInput = document.createElement('input');
  searchInput.type = 'search';
  searchInput.className = 'zh-input';
  searchInput.placeholder = 'Search by Name, ZH UID, Camp/NID, or Phone...';
  searchInput.setAttribute('aria-label', 'Search patient directory');

  const timingEl = document.createElement('div');
  timingEl.className = 'zh-meta-line zh-num';
  timingEl.textContent = 'Ready · Sub-15ms edge query';

  searchRow.append(searchInput, timingEl);

  const resultsWrap = document.createElement('div');
  resultsWrap.style.marginTop = '16px';

  const renderRows = (rows: CachedPatientRow[], elapsedMs: number, mode: string): void => {
    timingEl.textContent = `Query: ${elapsedMs} ms · ${rows.length} matches · Storage: ${mode.toUpperCase()}`;
    resultsWrap.replaceChildren();

    if (rows.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'zh-empty-state';
      empty.textContent = 'No cached patients match this search. Try syncing site index or registering a patient.';
      resultsWrap.append(empty);
      return;
    }

    const tableWrap = document.createElement('div');
    tableWrap.className = 'zh-table-wrap';
    const table = document.createElement('table');
    table.className = 'zh-table';
    table.innerHTML = `
      <thead>
        <tr>
          <th>Patient UID</th>
          <th>Full Name</th>
          <th>Gender</th>
          <th>Birth Date</th>
          <th>Camp / NID</th>
          <th>Chart</th>
        </tr>
      </thead>
    `;
    const tbody = document.createElement('tbody');
    for (const row of rows) {
      const tr = document.createElement('tr');

      const tdUid = document.createElement('td');
      tdUid.className = 'zh-num';
      tdUid.textContent = row.uid;

      const tdName = document.createElement('td');
      tdName.textContent = `${row.givenName} ${row.familyName}`.trim();

      const tdGender = document.createElement('td');
      tdGender.textContent = row.gender;

      const tdDob = document.createElement('td');
      tdDob.className = 'zh-num';
      tdDob.textContent = row.birthDate;

      const tdNid = document.createElement('td');
      tdNid.className = 'zh-num';
      tdNid.textContent = row.nationalOrCampId ?? '—';

      const tdAction = document.createElement('td');
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'zh-btn zh-btn-compact';
      btn.textContent = 'Open Chart';
      btn.addEventListener('click', () => {
        context.navigate(`/ehr/patients/${encodeURIComponent(row.uid)}/chart`);
      });
      tdAction.append(btn);
      tr.append(tdUid, tdName, tdGender, tdDob, tdNid, tdAction);
      tbody.append(tr);
    }
    table.append(tbody);
    tableWrap.append(table);
    resultsWrap.append(tableWrap);
  };

  const runLocalSearch = async (): Promise<void> => {
    const res = await context.wasmDb.searchPatients(siteUid, searchInput.value, 25);
    if (!disposed) {
      renderRows(res.rows, res.elapsedMs, res.storageMode);
    }
  };

  const syncFromBackend = async (): Promise<void> => {
    syncBtn.disabled = true;
    try {
      const remote = await context.apiClient.searchPatients('', 100);
      const mapped: CachedPatientRow[] = remote.map((p) => {
        const primaryName = p.name[0];
        const given = primaryName?.given?.join(' ') ?? primaryName?.text ?? '';
        const family = primaryName?.family ?? '';
        const campId = p.identifier?.[0]?.value ?? null;
        const phone = p.telecom?.find((t) => t.system === 'phone')?.value ?? null;
        return {
          uid: p.id,
          siteUid,
          nationalOrCampId: campId,
          givenName: given,
          familyName: family,
          gender: p.gender,
          birthDate: p.birthDate,
          phone,
          updatedAt: new Date().toISOString(),
        };
      });
      await context.wasmDb.upsertPatients(mapped);
      await runLocalSearch();
    } catch (err) {
      if (!disposed) {
        timingEl.textContent = err instanceof Error ? err.message : String(err);
      }
    } finally {
      syncBtn.disabled = false;
    }
  };

  searchInput.addEventListener('input', () => {
    void runLocalSearch();
  });
  syncBtn.addEventListener('click', () => {
    void syncFromBackend();
  });

  panel.append(searchRow, resultsWrap);
  container.append(panel);
  await runLocalSearch();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

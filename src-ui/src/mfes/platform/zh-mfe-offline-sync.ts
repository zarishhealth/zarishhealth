import { createDataTable, createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext, SyncQueueEntry } from '@shell/types';

function prettyJson(raw: string | null): string {
  if (!raw) return '{}';
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

const bridge = createLifecycleBridge('zh-mfe-offline-sync', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const syncNowBtn = document.createElement('button');
  syncNowBtn.type = 'button';
  syncNowBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  syncNowBtn.textContent = 'Trigger FHIR R5 Sync';

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'অফলাইন সিঙ্ক ও সমন্বয়' : 'Offline Sync Queue & Side-by-Side Conflict Merge',
      `${context.hierarchy.site?.name ?? siteUid} · ${siteUid}`,
      syncNowBtn,
    ),
  );

  const statusAlert = document.createElement('div');
  statusAlert.className = 'zh-alert';
  statusAlert.hidden = true;

  const kpiStrip = document.createElement('div');
  kpiStrip.className = 'zh-kpi-strip';

  const conflictsWrap = document.createElement('div');
  conflictsWrap.style.marginTop = '20px';

  const localOutboxWrap = document.createElement('div');
  localOutboxWrap.style.marginTop = '20px';

  const renderConflictCard = (item: SyncQueueEntry, onResolved: () => Promise<void>): HTMLElement => {
    const card = document.createElement('article');
    card.className = 'zh-panel';
    card.style.marginBottom = '12px';

    const top = document.createElement('div');
    top.style.display = 'flex';
    top.style.flexWrap = 'wrap';
    top.style.justifyContent = 'space-between';
    top.style.alignItems = 'center';
    top.style.gap = '12px';

    const titleWrap = document.createElement('div');
    const titleStrong = document.createElement('strong');
    titleStrong.className = 'zh-section-title';
    titleStrong.textContent = `${item.resource_type} / `;
    const titleId = document.createElement('span');
    titleId.className = 'zh-num';
    titleId.textContent = item.resource_id;
    titleStrong.append(titleId);
    const metaLine = document.createElement('div');
    metaLine.className = 'zh-meta-line';
    metaLine.textContent = `${item.domain} · Lamport #${item.lamport_clock} · ${item.last_error ?? 'HTTP 409 Conflict'}`;
    titleWrap.append(titleStrong, metaLine);

    const actWrap = document.createElement('div');
    actWrap.style.display = 'flex';
    actWrap.style.gap = '8px';

    const keepBtn = document.createElement('button');
    keepBtn.type = 'button';
    keepBtn.className = 'zh-btn zh-btn-compact';
    keepBtn.textContent = 'Keep Local Edge Version';
    keepBtn.addEventListener('click', async () => {
      await context.apiClient.resolveSyncConflict(item.id, 'KeepLocal');
      await onResolved();
    });

    const srvBtn = document.createElement('button');
    srvBtn.type = 'button';
    srvBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
    srvBtn.textContent = 'Accept Upstream Server';
    srvBtn.addEventListener('click', async () => {
      await context.apiClient.resolveSyncConflict(item.id, 'AcceptServer');
      await onResolved();
    });

    actWrap.append(keepBtn, srvBtn);
    top.append(titleWrap, actWrap);

    const diffGrid = document.createElement('div');
    diffGrid.className = 'zh-diff-grid';

    const localPane = document.createElement('div');
    localPane.className = 'zh-diff-pane';
    const localTitle = document.createElement('strong');
    localTitle.textContent = 'Local Facility Version';
    const localPre = document.createElement('pre');
    localPre.className = 'zh-code-pre';
    localPre.textContent = prettyJson(item.payload_json);
    localPane.append(localTitle, localPre);

    const serverPane = document.createElement('div');
    serverPane.className = 'zh-diff-pane';
    const serverTitle = document.createElement('strong');
    serverTitle.textContent = 'Upstream Hub Version';
    const serverPre = document.createElement('pre');
    serverPre.className = 'zh-code-pre';
    serverPre.textContent = prettyJson(item.conflict_server_json);
    serverPane.append(serverTitle, serverPre);

    diffGrid.append(localPane, serverPane);
    card.append(top, diffGrid);
    return card;
  };

  const loadData = async (): Promise<void> => {
    try {
      const [summary, conflicts, localWrites] = await Promise.all([
        context.apiClient.getSyncSummary(siteUid),
        context.apiClient.listSyncConflicts(),
        context.wasmDb.listOptimisticWrites(siteUid, undefined, 25).catch(() => []),
      ]);
      if (disposed) return;

      kpiStrip.replaceChildren();
      const kpis: Array<[string, number]> = [
        ['Node Sync Queue', summary.pending_count],
        ['Synced Bundles', summary.synced_count],
        ['Conflicts (409)', summary.conflict_count],
        ['Last Lamport Clock', summary.checkpoint?.last_lamport_clock ?? 0],
      ];
      for (const [label, value] of kpis) {
        const kpiItem = document.createElement('div');
        kpiItem.className = 'zh-kpi-item';
        const lblEl = document.createElement('div');
        lblEl.className = 'zh-kpi-label';
        lblEl.textContent = label;
        const valEl = document.createElement('div');
        valEl.className = 'zh-kpi-value zh-num';
        valEl.textContent = String(value);
        kpiItem.append(lblEl, valEl);
        kpiStrip.append(kpiItem);
      }

      conflictsWrap.replaceChildren();
      if (conflicts.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'zh-empty-state';
        empty.textContent = 'Zero sync conflicts pending side-by-side clinical reconciliation.';
        conflictsWrap.append(empty);
      } else {
        for (const item of conflicts) {
          conflictsWrap.append(renderConflictCard(item, loadData));
        }
      }

      localOutboxWrap.replaceChildren();
      const heading = document.createElement('h2');
      heading.className = 'zh-section-title';
      heading.style.marginBottom = '8px';
      heading.textContent = 'Client OPFS Optimistic Mutation Log (SQLite-WASM)';
      localOutboxWrap.append(
        heading,
        createDataTable(
          [
            { key: 'mfeId', label: 'MFE' },
            { key: 'method', label: 'Method' },
            { key: 'path', label: 'Endpoint' },
            { key: 'syncState', label: 'State' },
            { key: 'createdAt', label: 'Timestamp' },
          ],
          localWrites as unknown as Array<Record<string, unknown>>,
          'No optimistic client-side writes recorded yet in this browser edge database.',
        ),
      );
    } catch (err) {
      if (disposed) return;
      const localWrites = await context.wasmDb.listOptimisticWrites(siteUid, undefined, 25).catch(() => []);
      statusAlert.setAttribute('data-tone', 'warn');
      statusAlert.textContent = `Offline Edge Mode (${err instanceof Error ? err.message : String(err)}) · ${localWrites.length} optimistic browser mutation(s) preserved in OPFS.`;
      statusAlert.hidden = false;
    }
  };

  syncNowBtn.addEventListener('click', async () => {
    syncNowBtn.disabled = true;
    try {
      const rep = await context.apiClient.triggerFhirSync();
      if (disposed) return;
      statusAlert.setAttribute('data-tone', rep.probed_online ? 'ok' : 'warn');
      statusAlert.textContent = rep.probed_online
        ? `Sync cycle complete: ${rep.synced_count} synced, ${rep.conflict_count} conflicts.`
        : 'Hub unreachable (offline mode). Changes remain safely queued in SQLite.';
      statusAlert.hidden = false;
      await loadData();
    } catch (err) {
      if (!disposed) {
        statusAlert.setAttribute('data-tone', 'crit');
        statusAlert.textContent = err instanceof Error ? err.message : String(err);
        statusAlert.hidden = false;
      }
    } finally {
      syncNowBtn.disabled = false;
    }
  });

  panel.append(statusAlert, kpiStrip, conflictsWrap, localOutboxWrap);
  container.append(panel);
  await loadData();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

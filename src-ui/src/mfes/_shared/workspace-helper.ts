import type { OptimisticMutationRow } from '@db-wasm/types';
import type { AppContext, ZarishMfeModule } from '@shell/types';

export interface DomainEndpointSpec {
  id: string;
  subtitle: string;
  listMethod?: 'GET';
  listPath?: string;
  listTitle?: string;
  primaryActionLabel?: string;
  primaryActionRoute?: string;
  columns?: Array<{ key: string; label: string; numeric?: boolean }>;
}

export interface OptimisticWriteResult<T> {
  syncedToNode: boolean;
  mutationId: string;
  response: T | null;
  offlineQueued: boolean;
}

const ENDPOINT_MEMORY_CACHE = new Map<string, Array<Record<string, unknown>>>();

/**
 * Performs an optimistic local write into SQLite-WASM (OPFS) before attempting
 * delivery to the local Rust node (`apiClient`). If the node is temporarily
 * unreachable, the mutation remains safely persisted in OPFS `QUEUED_OFFLINE`.
 */
export async function optimisticWrite<T>(
  context: AppContext,
  method: 'POST' | 'PUT' | 'DELETE',
  path: string,
  payload: unknown,
): Promise<OptimisticWriteResult<T>> {
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
  const mutationId =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `opt-${Date.now()}-${Math.random().toString(16).slice(2, 8)}`;
  const nowIso = new Date().toISOString();
  const payloadJson = JSON.stringify(payload ?? {});

  const baseRow: OptimisticMutationRow = {
    id: mutationId,
    mfeId: context.module.id,
    siteUid,
    method,
    path,
    payloadJson,
    syncState: 'QUEUED_OFFLINE',
    createdAt: nowIso,
  };

  try {
    await context.wasmDb.recordOptimisticWrite(baseRow);
  } catch {
    // Non-fatal if browser environment blocks Web Workers
  }

  try {
    const response = await context.apiClient.requestHttp<T>(method, path, payload);
    try {
      await context.wasmDb.recordOptimisticWrite({
        ...baseRow,
        syncState: 'SYNCED_NODE',
      });
    } catch {
      // Ignore worker state update error
    }
    return {
      syncedToNode: true,
      mutationId,
      response,
      offlineQueued: false,
    };
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    const isConnectivityError =
      message.includes('Failed to fetch') ||
      message.includes('NetworkError') ||
      message.includes('AbortError') ||
      message.includes('unreachable') ||
      message.includes('Authentication required');

    if (isConnectivityError) {
      return {
        syncedToNode: false,
        mutationId,
        response: null,
        offlineQueued: true,
      };
    }
    throw err;
  }
}

export function createPanelHeader(
  titleText: string,
  metaText: string,
  actionEl?: HTMLElement,
): HTMLElement {
  const header = document.createElement('div');
  header.className = 'zh-panel-header';

  const left = document.createElement('div');
  const h1 = document.createElement('h1');
  h1.className = 'zh-page-title';
  h1.textContent = titleText;

  const meta = document.createElement('div');
  meta.className = 'zh-meta-line';
  meta.textContent = metaText;

  left.append(h1, meta);
  header.append(left);
  if (actionEl) {
    header.append(actionEl);
  }
  return header;
}

export function createDataTable(
  columns: Array<{ key: string; label: string; numeric?: boolean }>,
  rows: Array<Record<string, unknown>>,
  emptyMessage: string,
): HTMLElement {
  if (rows.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'zh-empty-state';
    empty.textContent = emptyMessage;
    return empty;
  }

  const wrap = document.createElement('div');
  wrap.className = 'zh-table-wrap';

  const table = document.createElement('table');
  table.className = 'zh-table';

  const thead = document.createElement('thead');
  const trHead = document.createElement('tr');
  for (const col of columns) {
    const th = document.createElement('th');
    th.textContent = col.label;
    if (col.numeric) {
      th.className = 'is-numeric';
    }
    trHead.append(th);
  }
  thead.append(trHead);

  const tbody = document.createElement('tbody');
  for (const row of rows) {
    const tr = document.createElement('tr');
    for (const col of columns) {
      const td = document.createElement('td');
      const val = row[col.key];
      td.textContent = val === null || val === undefined ? '—' : String(val);
      if (col.numeric) {
        td.className = 'is-numeric';
      }
      tr.append(td);
    }
    tbody.append(tr);
  }

  table.append(thead, tbody);
  wrap.append(table);
  return wrap;
}

export function createLifecycleBridge(
  id: string,
  mountImpl: (container: HTMLElement, context: AppContext) => Promise<(() => void) | void> | (() => void) | void,
): {
  mount: (container: HTMLElement, context: AppContext) => Promise<void>;
  unmount: () => void;
  defaultModule: ZarishMfeModule;
} {
  let activeCleanup: (() => void) | null = null;
  let activeContainer: HTMLElement | null = null;

  const unmount = (): void => {
    if (activeCleanup) {
      try {
        activeCleanup();
      } finally {
        activeCleanup = null;
      }
    }
    if (activeContainer) {
      activeContainer.replaceChildren();
      activeContainer = null;
    }
  };

  const mount = async (container: HTMLElement, context: AppContext): Promise<void> => {
    unmount();
    activeContainer = container;
    const cleanup = await mountImpl(container, context);
    if (typeof cleanup === 'function') {
      activeCleanup = cleanup;
    }
  };

  return {
    mount,
    unmount,
    defaultModule: {
      id,
      mount,
      unmount,
    },
  };
}

export function createEndpointMfe(spec: DomainEndpointSpec): {
  mount: (container: HTMLElement, context: AppContext) => Promise<void>;
  unmount: () => void;
  module: ZarishMfeModule;
} {
  let disposed = false;
  let mountedContainer: HTMLElement | null = null;

  const unmount = (): void => {
    disposed = true;
    mountedContainer?.replaceChildren();
    mountedContainer = null;
  };

  const mount = async (container: HTMLElement, context: AppContext): Promise<void> => {
    unmount();
    disposed = false;
    mountedContainer = container;

    const render = async (): Promise<void> => {
      if (disposed || !mountedContainer) return;
      mountedContainer.replaceChildren();
      const panel = document.createElement('section');
      panel.className = 'zh-panel';

      const siteName = context.hierarchy.site?.name ?? context.session?.site_uid ?? 'Active Site';
      const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'Unscoped';
      const label =
        context.module.labels[context.locale] ?? context.module.labels['en'] ?? spec.id;

      const actionsWrap = document.createElement('div');
      actionsWrap.style.display = 'flex';
      actionsWrap.style.gap = '8px';

      const refreshBtn = document.createElement('button');
      refreshBtn.type = 'button';
      refreshBtn.className = 'zh-btn zh-btn-compact';
      refreshBtn.textContent = context.locale === 'bn' ? 'রিফ্রেশ' : 'Refresh';
      refreshBtn.addEventListener('click', () => {
        void render();
      });
      actionsWrap.append(refreshBtn);

      if (spec.primaryActionLabel && spec.primaryActionRoute) {
        const actionBtn = document.createElement('button');
        actionBtn.type = 'button';
        actionBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
        actionBtn.textContent = spec.primaryActionLabel;
        const target = spec.primaryActionRoute;
        actionBtn.addEventListener('click', () => context.navigate(target));
        actionsWrap.append(actionBtn);
      }

      panel.append(
        createPanelHeader(
          label,
          `${siteName} · ${siteUid} · ${spec.subtitle}`,
          actionsWrap,
        ),
      );

      const body = document.createElement('div');
      if (!spec.listPath) {
        const info = document.createElement('div');
        info.className = 'zh-alert';
        info.setAttribute('data-tone', 'info');
        info.textContent = `Module ${spec.id} ready for ${siteName} (${context.module.domain}).`;
        body.append(info);
        panel.append(body);
        mountedContainer.append(panel);
        return;
      }

      body.innerHTML = `<div class="zh-skeleton-row"></div><div class="zh-skeleton-row"></div>`;
      panel.append(body);
      mountedContainer.append(panel);

      const cacheKey = `${spec.id}::${siteUid}`;
      try {
        const resolvedPath = spec.listPath.replace(
          ':siteUid',
          encodeURIComponent(siteUid),
        );
        const data = await context.apiClient.requestHttp<unknown>('GET', resolvedPath);
        if (disposed) {
          return;
        }
        const rows = normalizeRecordArray(data);
        ENDPOINT_MEMORY_CACHE.set(cacheKey, rows);
        body.replaceChildren();
        const cols = spec.columns ?? inferColumns(rows);
        body.append(
          createDataTable(
            cols,
            rows,
            context.locale === 'bn'
              ? 'এই সাইটে এখনও কোনো তথ্য রেকর্ড করা হয়নি।'
              : `No ${spec.listTitle ?? 'records'} found for ${siteName}.`,
          ),
        );
      } catch (err) {
        if (disposed) {
          return;
        }
        body.replaceChildren();
        const cachedRows = ENDPOINT_MEMORY_CACHE.get(cacheKey) ?? [];

        const alert = document.createElement('div');
        alert.className = 'zh-alert';
        alert.setAttribute('data-tone', cachedRows.length > 0 ? 'info' : 'warn');
        const msg = err instanceof Error ? err.message : String(err);
        alert.textContent =
          cachedRows.length > 0
            ? `Offline snapshot active (${cachedRows.length} cached rows) · ${msg}`
            : `Local node unreachable or unauthorized: ${msg}`;
        body.append(alert);

        if (cachedRows.length > 0) {
          const cols = spec.columns ?? inferColumns(cachedRows);
          body.append(createDataTable(cols, cachedRows, ''));
        }
      }
    };

    await render();
  };

  return {
    mount,
    unmount,
    module: {
      id: spec.id,
      mount,
      unmount,
    },
  };
}

function normalizeRecordArray(raw: unknown): Array<Record<string, unknown>> {
  if (Array.isArray(raw)) {
    return raw.filter((x): x is Record<string, unknown> => x !== null && typeof x === 'object');
  }
  if (raw !== null && typeof raw === 'object') {
    const rec = raw as Record<string, unknown>;
    for (const key of ['sites', 'users', 'entries', 'items']) {
      if (Array.isArray(rec[key])) {
        return (rec[key] as unknown[]).filter(
          (x): x is Record<string, unknown> => x !== null && typeof x === 'object',
        );
      }
    }
    return [rec];
  }
  return [];
}

function inferColumns(
  rows: Array<Record<string, unknown>>,
): Array<{ key: string; label: string; numeric?: boolean }> {
  const first = rows[0];
  if (!first) {
    return [{ key: 'uid', label: 'UID' }];
  }
  return Object.keys(first)
    .slice(0, 6)
    .map((key) => ({
      key,
      label: key.replace(/_/g, ' '),
      numeric: typeof first[key] === 'number',
    }));
}

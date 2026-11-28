import { createDataTable, createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const IN_MEMORY_INVENTORY_CACHE = new Map<string, Array<Record<string, unknown>>>();

const bridge = createLifecycleBridge('zh-mfe-erp-inventory', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const refreshBtn = document.createElement('button');
  refreshBtn.type = 'button';
  refreshBtn.className = 'zh-btn zh-btn-compact';
  refreshBtn.textContent = 'Refresh Stock';

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ওষুধ ও মালামাল মজুত (FEFO)' : 'Site Inventory & FEFO Batch Ledger',
      `${context.hierarchy.site?.name ?? siteUid} · First-Expired-First-Out allocation`,
      refreshBtn,
    ),
  );

  const alertsBox = document.createElement('div');
  const stockBox = document.createElement('div');
  panel.append(alertsBox, stockBox);
  container.append(panel);

  const cacheKey = `zh_cache_erp_stock_${siteUid}`;
  const cols = [
    { key: 'uid', label: 'Batch UID' },
    { key: 'item_code', label: 'Item Code' },
    { key: 'item_name', label: 'Commodity / Drug' },
    { key: 'lot_number', label: 'Lot #' },
    { key: 'expiry_date', label: 'Expiry' },
    { key: 'quantity_on_hand', label: 'On Hand', numeric: true },
    { key: 'reorder_level', label: 'Reorder Min', numeric: true },
  ];

  const loadAll = async (): Promise<void> => {
    stockBox.innerHTML = `<div class="zh-skeleton-row"></div><div class="zh-skeleton-row"></div>`;
    alertsBox.replaceChildren();
    try {
      const [stockRows, alertRows] = await Promise.all([
        context.apiClient.requestHttp<Array<Record<string, unknown>>>('GET', '/api/v1/erp/inventory/stock'),
        context.apiClient.requestHttp<Array<Record<string, unknown>>>(
          'GET',
          '/api/v1/erp/inventory/alerts?near_expiry_days=60',
        ),
      ]);
      if (disposed) return;

      IN_MEMORY_INVENTORY_CACHE.set(cacheKey, stockRows);

      if (alertRows.length > 0) {
        const warn = document.createElement('div');
        warn.className = 'zh-alert';
        warn.setAttribute('data-tone', 'warn');
        warn.style.marginBottom = 'var(--space-3)';
        warn.textContent = `${alertRows.length} low-stock or near-expiry batch alert(s) detected within 60 days.`;
        alertsBox.append(warn);
      }

      stockBox.replaceChildren(
        createDataTable(cols, stockRows, 'No stock batches received at this site yet.'),
      );
    } catch (err) {
      if (disposed) return;
      const cached = IN_MEMORY_INVENTORY_CACHE.get(cacheKey) ?? [];
      const warn = document.createElement('div');
      warn.className = 'zh-alert';
      warn.setAttribute('data-tone', cached.length > 0 ? 'info' : 'warn');
      warn.style.marginBottom = 'var(--space-3)';
      warn.textContent =
        cached.length > 0
          ? `Offline inventory snapshot (${cached.length} batches)`
          : `Could not fetch site inventory: ${err instanceof Error ? err.message : String(err)}`;
      alertsBox.append(warn);
      stockBox.replaceChildren(
        createDataTable(cols, cached, 'No cached inventory batches available offline.'),
      );
    }
  };

  refreshBtn.addEventListener('click', () => {
    void loadAll();
  });

  await loadAll();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

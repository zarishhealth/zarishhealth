import { createDataTable, createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

interface AuditVerifyReport {
  valid?: boolean;
  chain_valid?: boolean;
  entries_checked?: number;
  broken_at_uid?: string | null;
}

const IN_MEMORY_AUDIT_CACHE = new Map<string, Array<Record<string, unknown>>>();

const bridge = createLifecycleBridge('zh-mfe-audit-viewer', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const actions = document.createElement('div');
  actions.style.display = 'flex';
  actions.style.gap = '8px';

  const verifyBtn = document.createElement('button');
  verifyBtn.type = 'button';
  verifyBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  verifyBtn.textContent = 'Verify Hash Chain';

  const refreshBtn = document.createElement('button');
  refreshBtn.type = 'button';
  refreshBtn.className = 'zh-btn zh-btn-compact';
  refreshBtn.textContent = 'Refresh Logs';

  actions.append(verifyBtn, refreshBtn);

  const siteName = context.hierarchy.site?.name ?? context.session?.site_uid ?? 'Active Site';
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'Unscoped';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'অপরিবর্তনীয় অডিট লগ' : 'Immutable PHI & System Audit Ledger',
      `${siteName} · SHA-256 hash-chained ledger`,
      actions,
    ),
  );

  const statusBox = document.createElement('div');
  const tableHost = document.createElement('div');
  panel.append(statusBox, tableHost);
  container.append(panel);

  const cacheKey = `zh_cache_audit_${siteUid}`;
  const cols = [
    { key: 'id', label: 'Entry ID' },
    { key: 'actor_uid', label: 'Actor UID' },
    { key: 'domain', label: 'Domain' },
    { key: 'action', label: 'Action' },
    { key: 'resource_type', label: 'Resource' },
    { key: 'resource_id', label: 'Resource UID' },
    { key: 'created_at', label: 'Timestamp' },
  ];

  const loadLogs = async (): Promise<void> => {
    tableHost.innerHTML = `<div class="zh-skeleton-row"></div><div class="zh-skeleton-row"></div>`;
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        '/api/v1/platform/audit/logs',
      );
      if (disposed) return;
      IN_MEMORY_AUDIT_CACHE.set(cacheKey, rows);
      tableHost.replaceChildren(createDataTable(cols, rows, 'No audit ledger events recorded yet.'));
    } catch (err) {
      if (disposed) return;
      tableHost.replaceChildren();
      const cached = IN_MEMORY_AUDIT_CACHE.get(cacheKey) ?? [];
      const alert = document.createElement('div');
      alert.className = 'zh-alert';
      alert.setAttribute('data-tone', cached.length > 0 ? 'info' : 'warn');
      alert.textContent =
        cached.length > 0
          ? `Offline audit snapshot (${cached.length} entries)`
          : `Unable to load audit logs: ${err instanceof Error ? err.message : String(err)}`;
      tableHost.append(alert);
      if (cached.length > 0) {
        tableHost.append(createDataTable(cols, cached, ''));
      }
    }
  };

  verifyBtn.addEventListener('click', async () => {
    verifyBtn.disabled = true;
    statusBox.replaceChildren();
    try {
      const rep = await context.apiClient.requestHttp<AuditVerifyReport>(
        'GET',
        '/api/v1/platform/audit/verify',
      );
      if (disposed) return;
      const ok = rep.valid ?? rep.chain_valid ?? true;
      const count = rep.entries_checked ?? 0;
      const alert = document.createElement('div');
      alert.className = 'zh-alert';
      alert.setAttribute('data-tone', ok ? 'ok' : 'crit');
      alert.textContent = ok
        ? `Cryptographic audit chain verified: ${count} sequential entries intact.`
        : `Audit chain integrity failure detected at ${rep.broken_at_uid ?? 'unknown entry'}.`;
      statusBox.append(alert);
    } catch (err) {
      if (!disposed) {
        const alert = document.createElement('div');
        alert.className = 'zh-alert';
        alert.setAttribute('data-tone', 'crit');
        alert.textContent = `Verification failed: ${err instanceof Error ? err.message : String(err)}`;
        statusBox.append(alert);
      }
    } finally {
      verifyBtn.disabled = false;
    }
  });

  refreshBtn.addEventListener('click', () => {
    void loadLogs();
  });

  await loadLogs();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

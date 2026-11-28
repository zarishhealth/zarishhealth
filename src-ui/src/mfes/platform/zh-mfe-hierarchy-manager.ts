import { createDataTable, createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import { buildBundledHierarchyTree } from '@shell/config-data';
import type { AppContext, HierarchyTree } from '@shell/types';

let inMemoryHierarchyTreeCache: HierarchyTree | null = null;

const bridge = createLifecycleBridge('zh-mfe-hierarchy-manager', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;

  const render = async (): Promise<void> => {
    if (disposed) return;
    container.replaceChildren();
    const panel = document.createElement('section');
    panel.className = 'zh-panel';

    const refreshBtn = document.createElement('button');
    refreshBtn.type = 'button';
    refreshBtn.className = 'zh-btn zh-btn-compact';
    refreshBtn.textContent = context.locale === 'bn' ? 'রিফ্রেশ' : 'Refresh Tree';
    refreshBtn.addEventListener('click', () => {
      void render();
    });

    panel.append(
      createPanelHeader(
        context.locale === 'bn' ? 'সাংগঠনিক কাঠামো (৫-স্তর)' : '5-Tier Organizational Hierarchy',
        'Organization > Country Mission > Project Office > Department > Site',
        refreshBtn,
      ),
    );

    const body = document.createElement('div');
    body.innerHTML = `<div class="zh-skeleton-row"></div><div class="zh-skeleton-row"></div>`;
    panel.append(body);
    container.append(panel);

    let tree: HierarchyTree;
    let offlineMode = false;
    try {
      tree = await context.apiClient.getHierarchyTree();
      inMemoryHierarchyTreeCache = tree;
    } catch {
      offlineMode = true;
      tree = inMemoryHierarchyTreeCache ?? buildBundledHierarchyTree();
    }

    if (disposed) return;
    body.replaceChildren();

    const summary = document.createElement('div');
    summary.className = 'zh-alert';
    summary.setAttribute('data-tone', offlineMode ? 'warn' : 'info');
    summary.textContent = `${offlineMode ? 'Offline Seed Tree · ' : ''}Loaded ${tree.organizations.length} organization(s), ${tree.countryMissions.length} country mission(s), ${tree.projectOffices.length} project office(s), ${tree.departments.length} department(s), and ${tree.sites.length} operational site(s).`;
    body.append(summary);

    const siteRows = tree.sites.map((site) => {
      const dept = tree.departments.find((d) => d.uid === site.departmentUid);
      const proj = dept ? tree.projectOffices.find((p) => p.uid === dept.projectUid) : undefined;
      const country = proj ? tree.countryMissions.find((c) => c.uid === proj.countryUid) : undefined;
      return {
        uid: site.uid,
        name: site.name,
        siteType: site.siteType,
        department: dept ? `${dept.name} (${dept.uid})` : site.departmentUid,
        project: proj ? proj.name : '—',
        country: country ? `${country.name} (${country.isoCountryCode})` : '—',
        status: site.status,
      };
    });

    body.append(
      createDataTable(
        [
          { key: 'uid', label: 'Site UID' },
          { key: 'name', label: 'Site Name' },
          { key: 'siteType', label: 'Type' },
          { key: 'department', label: 'Department' },
          { key: 'project', label: 'Project Office' },
          { key: 'country', label: 'Country Mission' },
          { key: 'status', label: 'Status' },
        ],
        siteRows,
        'No organizational sites found.',
      ),
    );
  };

  await render();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

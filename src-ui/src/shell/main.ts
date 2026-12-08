import { wasmEdgeCache } from '@db-wasm/client';
import type { LocaleCode } from '@db-wasm/types';
import { apiClient } from './api-client';
import {
  BUNDLED_IMPORTMAP,
  buildBundledHierarchyTree,
  resolveContextFromSite,
} from './config-data';
import { FormRenderer } from './form-renderer';
import { isModuleVisibleForContext, loadMfeModule, matchModuleRoute, normalizeRoute } from './router';
import type {
  ActiveHierarchyContext,
  AuthSession,
  HierarchyTree,
  ImportMapManifest,
  ImportMapModule,
  MfeMountContext,
  SyncSummary,
  ThemeMode,
  ZarishMfeHandle,
} from './types';

interface ShellState {
  manifest: ImportMapManifest;
  hierarchyTree: HierarchyTree;
  activeContext: ActiveHierarchyContext;
  session: AuthSession | null;
  locale: LocaleCode;
  theme: ThemeMode;
  currentRoute: string;
  online: boolean;
  syncSummary: SyncSummary | null;
  sidebarOpen: boolean;
}

const NAV_GROUP_TITLES: Record<string, Record<LocaleCode, string>> = {
  ehr: { en: 'Clinical Care (EHR)', bn: 'ক্লিনিক্যাল সেবা (EHR)' },
  erp: { en: 'Humanitarian ERP', bn: 'মানবিক ইআরপি (ERP)' },
  ngo: { en: 'Community & MEAL (NGO)', bn: 'কমিউনিটি ও মূল্যায়ন (NGO)' },
  platform: { en: 'Platform & Governance', bn: 'প্ল্যাটফর্ম ও প্রশাসন' },
};

const NAV_GROUP_ORDER = ['ehr', 'erp', 'ngo', 'platform'] as const;

class ZarishAppShell {
  private state: ShellState;
  private activeMfeHandle: ZarishMfeHandle | null = null;
  private mountContainerEl: HTMLElement | null = null;
  private sidebarEl: HTMLElement | null = null;
  private backdropEl: HTMLElement | null = null;
  private syncPillEl: HTMLButtonElement | null = null;
  private authBtnEl: HTMLButtonElement | null = null;
  private tierSelects: {
    org?: HTMLSelectElement;
    country?: HTMLSelectElement;
    project?: HTMLSelectElement;
    dept?: HTMLSelectElement;
    site?: HTMLSelectElement;
  } = {};

  public constructor() {
    const bundledTree = buildBundledHierarchyTree();
    const initialSession = apiClient.getSession();
    const activeContext = resolveContextFromSite(bundledTree, initialSession?.site_uid);

    this.state = {
      manifest: BUNDLED_IMPORTMAP,
      hierarchyTree: bundledTree,
      activeContext,
      session: initialSession,
      locale: 'en',
      theme: 'daylight',
      currentRoute: initialSession ? BUNDLED_IMPORTMAP.shell.defaultRoute : '/auth/login',
      online: false,
      syncSummary: null,
      sidebarOpen: false,
    };
  }

  public async start(root: HTMLElement): Promise<void> {
    this.applyTheme('daylight');
    this.renderShellChrome(root);

    // Initialize client-side SQLite-WASM + OPFS edge cache asynchronously
    void wasmEdgeCache.init();

    // Load live importmap manifest if loopback/IPC is reachable
    try {
      this.state.manifest = await apiClient.getImportMap();
    } catch {
      this.state.manifest = BUNDLED_IMPORTMAP;
    }

    if (this.state.session) {
      await this.hydrateLiveHierarchyAndSync();
    } else {
      await this.refreshTelemetry();
    }

    this.renderHierarchySelectors();
    this.renderSidebar();
    this.syncSessionUi();

    apiClient.subscribeSession(async (nextSession) => {
      const prevUserUid = this.state.session?.user_uid;
      this.state.session = nextSession;
      this.syncSessionUi();

      if (!nextSession || (prevUserUid && prevUserUid !== nextSession.user_uid)) {
        try {
          await wasmEdgeCache.clearPhiCache();
        } catch {
          // Ignore worker unavailable during headless unit testing
        }
      }

      if (nextSession) {
        await this.hydrateLiveHierarchyAndSync();
        this.state.activeContext = resolveContextFromSite(
          this.state.hierarchyTree,
          nextSession.site_uid,
        );
        this.renderHierarchySelectors();
        this.renderSidebar();
        await this.navigate(this.state.manifest.shell.defaultRoute);
      } else {
        this.state.syncSummary = null;
        this.updateSyncPill();
        this.renderSidebar();
        await this.navigate('/auth/login');
      }
    });

    window.addEventListener('hashchange', () => {
      const target = normalizeRoute(window.location.hash || this.state.manifest.shell.defaultRoute);
      void this.mountRoute(target);
    });

    globalThis.setInterval(() => {
      void this.refreshTelemetry();
    }, 15_000);

    const initialHash = window.location.hash
      ? normalizeRoute(window.location.hash)
      : this.state.currentRoute;
    await this.navigate(initialHash);
  }

  private renderShellChrome(root: HTMLElement): void {
    root.replaceChildren();

    const shell = document.createElement('div');
    shell.className = 'zh-shell';

    // Top Navigation Bar (Clean 3-Zone Contract)
    const header = document.createElement('header');
    header.className = 'zh-topbar';

    const leftZone = document.createElement('div');
    leftZone.className = 'zh-topbar-left';

    const mobileMenuBtn = document.createElement('button');
    mobileMenuBtn.type = 'button';
    mobileMenuBtn.className = 'zh-btn zh-btn-compact zh-mobile-menu-btn';
    mobileMenuBtn.textContent = 'Menu';
    mobileMenuBtn.setAttribute('aria-label', 'Toggle navigation menu');
    mobileMenuBtn.addEventListener('click', () => this.toggleSidebar());

    const brand = document.createElement('a');
    brand.className = 'zh-brand-wordmark';
    brand.href = '#/ehr/queue';
    brand.textContent = 'Zarish Health';
    brand.addEventListener('click', (evt) => {
      evt.preventDefault();
      void this.navigate(this.state.session ? this.state.manifest.shell.defaultRoute : '/auth/login');
    });

    leftZone.append(mobileMenuBtn, brand);

    const topNav = document.createElement('nav');
    topNav.className = 'zh-topbar-nav';
    topNav.setAttribute('aria-label', 'Primary workspaces');

    const quickLinks: Array<{ label: string; route: string }> = [
      { label: 'Queue', route: '/ehr/queue' },
      { label: 'Patients', route: '/ehr/patients/search' },
      { label: 'Inventory', route: '/erp/inventory' },
      { label: 'MEAL', route: '/ngo/meal' },
      { label: 'Sync', route: '/platform/sync' },
    ];
    for (const item of quickLinks) {
      const link = document.createElement('a');
      link.className = 'zh-topbar-link';
      link.href = `#${item.route}`;
      link.textContent = item.label;
      link.addEventListener('click', (evt) => {
        evt.preventDefault();
        void this.navigate(item.route);
      });
      topNav.append(link);
    }

    const rightZone = document.createElement('div');
    rightZone.className = 'zh-topbar-actions';

    const syncPill = document.createElement('button');
    syncPill.type = 'button';
    syncPill.className = 'zh-sync-pill';
    syncPill.setAttribute('data-state', 'offline');
    syncPill.addEventListener('click', () => {
      void this.navigate('/platform/sync');
    });
    this.syncPillEl = syncPill;
    this.updateSyncPill();

    const authBtn = document.createElement('button');
    authBtn.type = 'button';
    authBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
    authBtn.addEventListener('click', async () => {
      if (this.state.session) {
        await apiClient.logout();
      } else {
        await this.navigate('/auth/login');
      }
    });
    this.authBtnEl = authBtn;

    rightZone.append(syncPill, authBtn);
    header.append(leftZone, topNav, rightZone);

    // 5-Tier Organizational Context Switcher Bar
    const contextBar = document.createElement('section');
    contextBar.className = 'zh-context-bar';
    contextBar.setAttribute('aria-label', 'Organizational Context Switcher');

    const trail = document.createElement('div');
    trail.className = 'zh-hierarchy-trail';

    const orgSelect = this.createTierSelect('Org', 'Organization', (uid) =>
      this.onSelectOrg(uid),
    );
    const countrySelect = this.createTierSelect('Country', 'Country Mission', (uid) =>
      this.onSelectCountry(uid),
    );
    const projectSelect = this.createTierSelect('Project', 'Project Office', (uid) =>
      this.onSelectProject(uid),
    );
    const deptSelect = this.createTierSelect('Dept', 'Department', (uid) =>
      this.onSelectDept(uid),
    );
    const siteSelect = this.createTierSelect('Site', 'Facility Site', (uid) =>
      this.onSelectSite(uid),
    );

    this.tierSelects = {
      org: orgSelect.select,
      country: countrySelect.select,
      project: projectSelect.select,
      dept: deptSelect.select,
      site: siteSelect.select,
    };

    trail.append(
      orgSelect.wrap,
      this.createSeparator(),
      countrySelect.wrap,
      this.createSeparator(),
      projectSelect.wrap,
      this.createSeparator(),
      deptSelect.wrap,
      this.createSeparator(),
      siteSelect.wrap,
    );

    const contextControls = document.createElement('div');
    contextControls.className = 'zh-context-controls';

    const langGroup = document.createElement('div');
    langGroup.className = 'zh-segmented';
    langGroup.setAttribute('role', 'group');
    langGroup.setAttribute('aria-label', 'Language selector');

    const btnEn = document.createElement('button');
    btnEn.type = 'button';
    btnEn.className = 'zh-segmented-btn';
    btnEn.textContent = 'EN';
    btnEn.setAttribute('aria-pressed', 'true');

    const btnBn = document.createElement('button');
    btnBn.type = 'button';
    btnBn.className = 'zh-segmented-btn';
    btnBn.textContent = 'বাংলা';
    btnBn.setAttribute('aria-pressed', 'false');

    const setLang = (loc: LocaleCode) => {
      this.state.locale = loc;
      btnEn.setAttribute('aria-pressed', loc === 'en' ? 'true' : 'false');
      btnBn.setAttribute('aria-pressed', loc === 'bn' ? 'true' : 'false');
      this.renderSidebar();
      void this.mountRoute(this.state.currentRoute);
    };
    btnEn.addEventListener('click', () => setLang('en'));
    btnBn.addEventListener('click', () => setLang('bn'));
    langGroup.append(btnEn, btnBn);

    const themeSelect = document.createElement('select');
    themeSelect.className = 'zh-select zh-select-compact';
    themeSelect.setAttribute('aria-label', 'Display contrast mode');
    themeSelect.innerHTML = `
      <option value="daylight">Daylight Contrast</option>
      <option value="sunlight">Direct Sunlight</option>
      <option value="night">Night Shift</option>
    `;
    themeSelect.addEventListener('change', () => {
      this.applyTheme(themeSelect.value as ThemeMode);
    });

    contextControls.append(langGroup, themeSelect);
    contextBar.append(trail, contextControls);

    // Sidebar Navigation & Backdrop
    const backdrop = document.createElement('div');
    backdrop.className = 'zh-sidebar-backdrop';
    backdrop.addEventListener('click', () => this.toggleSidebar(false));
    this.backdropEl = backdrop;

    const sidebar = document.createElement('aside');
    sidebar.className = 'zh-sidebar';
    sidebar.setAttribute('aria-label', 'Domain Modules');
    this.sidebarEl = sidebar;

    // Main MFE Viewport
    const main = document.createElement('main');
    main.className = 'zh-workspace';

    const workspaceInner = document.createElement('div');
    workspaceInner.className = 'zh-workspace-inner';
    workspaceInner.id = 'zh-mfe-mount';
    this.mountContainerEl = workspaceInner;

    main.append(workspaceInner);
    shell.append(header, contextBar, backdrop, sidebar, main);
    root.append(shell);
  }

  private createTierSelect(
    shortLabel: string,
    ariaLabel: string,
    onChange: (uid: string) => void,
  ): { wrap: HTMLDivElement; select: HTMLSelectElement } {
    const wrap = document.createElement('div');
    wrap.className = 'zh-tier-control';

    const lbl = document.createElement('span');
    lbl.className = 'zh-tier-label';
    lbl.textContent = shortLabel;

    const select = document.createElement('select');
    select.className = 'zh-select zh-select-compact';
    select.setAttribute('aria-label', ariaLabel);
    select.addEventListener('change', () => onChange(select.value));

    wrap.append(lbl, select);
    return { wrap, select };
  }

  private createSeparator(): HTMLSpanElement {
    const sep = document.createElement('span');
    sep.className = 'zh-tier-sep';
    sep.setAttribute('aria-hidden', 'true');
    sep.textContent = '›';
    return sep;
  }

  private renderHierarchySelectors(): void {
    const tree = this.state.hierarchyTree;
    const ctx = this.state.activeContext;

    const fill = (
      sel: HTMLSelectElement | undefined,
      items: Array<{ uid: string; name: string }>,
      selectedUid: string | undefined,
    ) => {
      if (!sel) {
        return;
      }
      sel.replaceChildren();
      for (const item of items) {
        const opt = document.createElement('option');
        opt.value = item.uid;
        opt.textContent = item.name;
        sel.append(opt);
      }
      if (selectedUid) {
        sel.value = selectedUid;
      }
    };

    fill(this.tierSelects.org, tree.organizations, ctx.organization?.uid);

    const countries = ctx.organization
      ? tree.countryMissions.filter((c) => c.organizationUid === ctx.organization?.uid)
      : tree.countryMissions;
    fill(this.tierSelects.country, countries, ctx.country?.uid);

    const projects = ctx.country
      ? tree.projectOffices.filter((p) => p.countryUid === ctx.country?.uid)
      : tree.projectOffices;
    fill(this.tierSelects.project, projects, ctx.project?.uid);

    const depts = ctx.project
      ? tree.departments.filter((d) => d.projectUid === ctx.project?.uid)
      : tree.departments;
    fill(this.tierSelects.dept, depts, ctx.department?.uid);

    const sites = ctx.department
      ? tree.sites.filter((s) => s.departmentUid === ctx.department?.uid)
      : tree.sites;
    fill(this.tierSelects.site, sites, ctx.site?.uid);
  }

  private onSelectOrg(uid: string): void {
    const org = this.state.hierarchyTree.organizations.find((o) => o.uid === uid) ?? null;
    const country =
      this.state.hierarchyTree.countryMissions.find((c) => c.organizationUid === uid) ?? null;
    const project = country
      ? this.state.hierarchyTree.projectOffices.find((p) => p.countryUid === country.uid) ?? null
      : null;
    const department = project
      ? this.state.hierarchyTree.departments.find((d) => d.projectUid === project.uid) ?? null
      : null;
    const site = department
      ? this.state.hierarchyTree.sites.find((s) => s.departmentUid === department.uid) ?? null
      : null;
    this.applyHierarchyContext({ organization: org, country, project, department, site });
  }

  private onSelectCountry(uid: string): void {
    const country = this.state.hierarchyTree.countryMissions.find((c) => c.uid === uid) ?? null;
    const project =
      this.state.hierarchyTree.projectOffices.find((p) => p.countryUid === uid) ?? null;
    const department = project
      ? this.state.hierarchyTree.departments.find((d) => d.projectUid === project.uid) ?? null
      : null;
    const site = department
      ? this.state.hierarchyTree.sites.find((s) => s.departmentUid === department.uid) ?? null
      : null;
    this.applyHierarchyContext({
      ...this.state.activeContext,
      country,
      project,
      department,
      site,
    });
  }

  private onSelectProject(uid: string): void {
    const project = this.state.hierarchyTree.projectOffices.find((p) => p.uid === uid) ?? null;
    const department =
      this.state.hierarchyTree.departments.find((d) => d.projectUid === uid) ?? null;
    const site = department
      ? this.state.hierarchyTree.sites.find((s) => s.departmentUid === department.uid) ?? null
      : null;
    this.applyHierarchyContext({
      ...this.state.activeContext,
      project,
      department,
      site,
    });
  }

  private onSelectDept(uid: string): void {
    const department = this.state.hierarchyTree.departments.find((d) => d.uid === uid) ?? null;
    const site =
      this.state.hierarchyTree.sites.find((s) => s.departmentUid === uid) ?? null;
    this.applyHierarchyContext({
      ...this.state.activeContext,
      department,
      site,
    });
  }

  private onSelectSite(uid: string): void {
    const site = this.state.hierarchyTree.sites.find((s) => s.uid === uid) ?? null;
    this.applyHierarchyContext({
      ...this.state.activeContext,
      site,
    });
  }

  private applyHierarchyContext(next: ActiveHierarchyContext): void {
    this.state.activeContext = next;
    this.renderHierarchySelectors();
    this.renderSidebar();
    if (this.activeMfeHandle?.updateContext && this.mountContainerEl) {
      const matched = matchModuleRoute(this.state.manifest, this.state.currentRoute);
      if (matched) {
        this.activeMfeHandle.updateContext(this.buildMfeContext(matched.module, matched.params));
        return;
      }
    }
    void this.mountRoute(this.state.currentRoute);
  }

  private renderSidebar(): void {
    const sidebar = this.sidebarEl;
    if (!sidebar) {
      return;
    }
    sidebar.replaceChildren();

    const roleCode = this.state.session?.role_code ?? 'CLINICIAN';
    const siteType = this.state.activeContext.site?.siteType ?? 'CLINIC';

    for (const groupKey of NAV_GROUP_ORDER) {
      const modules = this.state.manifest.modules.filter(
        (m) =>
          m.navGroup === groupKey &&
          m.mountSlot === 'primary-workspace' &&
          isModuleVisibleForContext(m, roleCode, siteType),
      );

      if (modules.length === 0) {
        continue;
      }

      const section = document.createElement('section');
      const heading = document.createElement('h2');
      heading.className = 'zh-nav-group-title';
      heading.textContent = NAV_GROUP_TITLES[groupKey]?.[this.state.locale] ?? groupKey;

      const list = document.createElement('ul');
      list.className = 'zh-nav-list';

      for (const mod of modules) {
        const li = document.createElement('li');
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'zh-nav-item';
        if (normalizeRoute(this.state.currentRoute) === normalizeRoute(mod.route)) {
          btn.setAttribute('aria-current', 'page');
        }

        const labelSpan = document.createElement('span');
        labelSpan.className = 'zh-nav-item-label';
        labelSpan.textContent = mod.labels[this.state.locale] ?? mod.labels['en'] ?? mod.id;

        btn.append(labelSpan);
        btn.addEventListener('click', () => {
          this.toggleSidebar(false);
          void this.navigate(mod.route);
        });
        li.append(btn);
        list.append(li);
      }

      section.append(heading, list);
      sidebar.append(section);
    }
  }

  private toggleSidebar(force?: boolean): void {
    const next = force ?? !this.state.sidebarOpen;
    this.state.sidebarOpen = next;
    this.sidebarEl?.classList.toggle('is-open', next);
    this.backdropEl?.classList.toggle('is-open', next);
  }

  private applyTheme(mode: ThemeMode): void {
    this.state.theme = mode;
    document.documentElement.setAttribute('data-theme', mode);
  }

  private syncSessionUi(): void {
    if (!this.authBtnEl) {
      return;
    }
    if (this.state.session) {
      this.authBtnEl.textContent = `Sign Out (${this.state.session.username})`;
    } else {
      this.authBtnEl.textContent = 'Sign In';
    }
  }

  private async hydrateLiveHierarchyAndSync(): Promise<void> {
    try {
      const tree = await apiClient.getHierarchyTree();
      if (tree.sites.length > 0) {
        this.state.hierarchyTree = tree;
        this.state.activeContext = resolveContextFromSite(
          tree,
          this.state.session?.site_uid ?? this.state.activeContext.site?.uid,
        );
      }
    } catch {
      // Keep bundled hierarchy tree when offline or unauthenticated
    }
    await this.refreshTelemetry();
  }

  private async refreshTelemetry(): Promise<void> {
    const online = await apiClient.probeConnectivity();
    this.state.online = online;

    if (online && this.state.session) {
      try {
        this.state.syncSummary = await apiClient.getSyncSummary(
          this.state.activeContext.site?.uid,
        );
      } catch {
        this.state.syncSummary = null;
      }
    }
    this.updateSyncPill();
  }

  private updateSyncPill(): void {
    const pill = this.syncPillEl;
    if (!pill) {
      return;
    }
    pill.replaceChildren();

    const indicator = document.createElement('span');
    indicator.className = 'zh-sync-indicator';
    indicator.setAttribute('aria-hidden', 'true');

    const text = document.createElement('span');
    const summary = this.state.syncSummary;

    if (summary && summary.conflict_count > 0) {
      pill.setAttribute('data-state', 'conflict');
      text.textContent = `Conflict · ${summary.conflict_count}`;
    } else if (this.state.online) {
      pill.setAttribute('data-state', 'online');
      text.textContent =
        summary && summary.pending_count > 0
          ? `Online · ${summary.pending_count} Pending`
          : 'Online · Synced';
    } else {
      pill.setAttribute('data-state', 'offline');
      text.textContent = 'Offline · Local Edge';
    }

    pill.append(indicator, text);
  }

  public async navigate(route: string): Promise<void> {
    const normalized = normalizeRoute(route);
    if (normalizeRoute(window.location.hash) !== normalized) {
      window.location.hash = `#${normalized}`;
      return;
    }
    await this.mountRoute(normalized);
  }

  private async mountRoute(route: string): Promise<void> {
    const container = this.mountContainerEl;
    if (!container) {
      return;
    }

    const effectiveRoute =
      !this.state.session && route !== '/auth/login' ? '/auth/login' : route;

    this.state.currentRoute = effectiveRoute;
    this.renderSidebar();

    const match =
      matchModuleRoute(this.state.manifest, effectiveRoute) ??
      matchModuleRoute(this.state.manifest, this.state.manifest.shell.defaultRoute);

    if (!match) {
      container.replaceChildren();
      const notFoundPanel = document.createElement('section');
      notFoundPanel.className = 'zh-panel';
      const title = document.createElement('h1');
      title.className = 'zh-page-title';
      title.textContent = 'Route Not Found';
      const pathMeta = document.createElement('p');
      pathMeta.className = 'zh-meta-line';
      pathMeta.textContent = effectiveRoute;
      notFoundPanel.append(title, pathMeta);
      container.append(notFoundPanel);
      return;
    }

    if (this.activeMfeHandle) {
      try {
        this.activeMfeHandle.unmount();
      } catch {
        // Ignore MFE cleanup errors
      }
      this.activeMfeHandle = null;
    }

    container.innerHTML = `
      <section class="zh-panel" aria-busy="true">
        <div class="zh-skeleton-row"></div>
        <div class="zh-skeleton-row"></div>
      </section>
    `;

    try {
      const mfeModule = await loadMfeModule(match.module, this.state.manifest);
      const ctx = this.buildMfeContext(match.module, match.params);
      const handle = await mfeModule.mount(container, ctx);
      if (handle) {
        this.activeMfeHandle = handle;
      } else if (mfeModule.unmount) {
        const modUnmount = mfeModule.unmount;
        this.activeMfeHandle = {
          unmount: () => modUnmount(),
        };
      } else {
        this.activeMfeHandle = {
          unmount: () => container.replaceChildren(),
        };
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      container.replaceChildren();
      const errPanel = document.createElement('section');
      errPanel.className = 'zh-panel';
      errPanel.innerHTML = `<h1 class="zh-page-title">Module Load Error</h1>`;
      const alert = document.createElement('div');
      alert.className = 'zh-alert';
      alert.setAttribute('data-tone', 'crit');
      alert.textContent = msg;
      errPanel.append(alert);
      container.append(errPanel);
    }
  }

  private buildMfeContext(
    module: ImportMapModule,
    params: Record<string, string>,
  ): MfeMountContext {
    return {
      module,
      params,
      locale: this.state.locale,
      session: this.state.session,
      hierarchy: this.state.activeContext,
      apiClient,
      wasmDb: wasmEdgeCache,
      formRenderer: FormRenderer,
      navigate: (r: string) => {
        void this.navigate(r);
      },
      onSessionChange: () => {
        this.syncSessionUi();
      },
    };
  }
}

let activeShellRoot: HTMLElement | null = null;
let activeShellInstance: ZarishAppShell | null = null;

export async function mount(container: HTMLElement, _context?: MfeMountContext): Promise<void> {
  unmount();
  activeShellRoot = container;
  activeShellInstance = new ZarishAppShell();
  await activeShellInstance.start(container);
}

export function unmount(): void {
  if (activeShellRoot) {
    activeShellRoot.replaceChildren();
    activeShellRoot = null;
  }
  activeShellInstance = null;
}

const rootEl = document.getElementById('zh-shell-root');
if (rootEl) {
  void mount(rootEl);
}

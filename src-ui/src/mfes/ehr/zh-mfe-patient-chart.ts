import { createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext, FhirPatient } from '@shell/types';
import * as conditionsWidget from './zh-mfe-widget-conditions';
import * as medicationsWidget from './zh-mfe-widget-medications';
import * as vitalsWidget from './zh-mfe-widget-vitals';

type ChartViewKey = 'grid' | 'vitals' | 'conditions' | 'medications';

const bridge = createLifecycleBridge('zh-mfe-patient-chart', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  let currentView: ChartViewKey = 'grid';
  const patientUid = context.params['patientUid'] ?? 'ZH-BD-PAT-000001';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const actions = document.createElement('div');
  actions.style.display = 'flex';
  actions.style.gap = '8px';

  const lookupBtn = document.createElement('button');
  lookupBtn.type = 'button';
  lookupBtn.className = 'zh-btn zh-btn-compact';
  lookupBtn.textContent = 'Patient Lookup';
  lookupBtn.addEventListener('click', () => context.navigate('/ehr/patients/search'));

  const encounterBtn = document.createElement('button');
  encounterBtn.type = 'button';
  encounterBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  encounterBtn.textContent = 'New SOAP Encounter';
  encounterBtn.addEventListener('click', () => context.navigate('/ehr/encounters/new'));

  actions.append(lookupBtn, encounterBtn);

  const headerPlaceholder = document.createElement('div');
  const bannerEl = document.createElement('div');
  const tabsEl = document.createElement('div');
  tabsEl.className = 'zh-segmented';
  tabsEl.setAttribute('role', 'tablist');
  tabsEl.setAttribute('aria-label', 'Clinical Chart Views');
  tabsEl.style.marginBottom = 'var(--space-4)';

  const widgetMount = document.createElement('div');
  widgetMount.id = 'zh-patient-chart-widget-slot';

  panel.append(headerPlaceholder, bannerEl, tabsEl, widgetMount);
  container.append(panel);

  const formatName = (p: FhirPatient): string => {
    const n = p.name?.[0];
    if (!n) return patientUid;
    if (n.text) return n.text;
    return `${(n.given ?? []).join(' ')} ${n.family ?? ''}`.trim() || patientUid;
  };

  try {
    const patient = await context.apiClient.getPatient(patientUid);
    if (disposed) return;
    const fullName = formatName(patient);
    const idStr = (patient.identifier ?? []).map((i) => i.value).filter(Boolean).join(' · ') || 'No external ID';
    headerPlaceholder.replaceWith(
      createPanelHeader(
        fullName,
        `Patient UID: ${patient.id} · ${patient.gender.toUpperCase()} · DOB: ${patient.birthDate} · ${idStr}`,
        actions,
      ),
    );
  } catch (err) {
    if (disposed) return;
    const wasmMatch = await context.wasmDb
      .searchPatients(context.hierarchy.site?.uid ?? 'ZH-BD-SITE-000104', patientUid, 1)
      .catch(() => null);
    const cached = wasmMatch?.rows[0];
    const displayName = cached ? `${cached.givenName} ${cached.familyName}` : `Patient Chart · ${patientUid}`;
    headerPlaceholder.replaceWith(
      createPanelHeader(
        displayName,
        cached
          ? `OPFS Offline Chart · ${cached.gender.toUpperCase()} · DOB: ${cached.birthDate}`
          : 'Local FHIR R5 Record',
        actions,
      ),
    );
    if (!cached) {
      const warn = document.createElement('div');
      warn.className = 'zh-alert';
      warn.setAttribute('data-tone', 'warn');
      warn.style.marginBottom = 'var(--space-3)';
      warn.textContent = `Could not load full patient banner: ${err instanceof Error ? err.message : String(err)}`;
      bannerEl.append(warn);
    }
  }

  const unmountWidgets = (): void => {
    vitalsWidget.unmount();
    conditionsWidget.unmount();
    medicationsWidget.unmount();
    widgetMount.replaceChildren();
  };

  const views: Array<{ key: ChartViewKey; label: string }> = [
    { key: 'grid', label: 'Longitudinal Widget Grid' },
    { key: 'vitals', label: 'Vitals & Anthropometry' },
    { key: 'conditions', label: 'Conditions & Allergies' },
    { key: 'medications', label: 'Active Medications' },
  ];

  const mountView = async (viewKey: ChartViewKey): Promise<void> => {
    currentView = viewKey;
    for (const child of Array.from(tabsEl.children)) {
      const btn = child as HTMLButtonElement;
      btn.setAttribute('aria-pressed', btn.dataset['tab'] === currentView ? 'true' : 'false');
    }

    unmountWidgets();
    const widgetCtx: AppContext = { ...context, params: { ...context.params, patientUid } };

    if (viewKey === 'grid') {
      const grid = document.createElement('div');
      grid.className = 'zh-chart-grid';
      const vitalsSlot = document.createElement('div');
      const condSlot = document.createElement('div');
      const medsSlot = document.createElement('div');
      grid.append(vitalsSlot, condSlot, medsSlot);
      widgetMount.append(grid);

      await Promise.all([
        vitalsWidget.mount(vitalsSlot, widgetCtx),
        conditionsWidget.mount(condSlot, widgetCtx),
        medicationsWidget.mount(medsSlot, widgetCtx),
      ]);
      return;
    }

    if (viewKey === 'vitals') {
      await vitalsWidget.mount(widgetMount, widgetCtx);
    } else if (viewKey === 'conditions') {
      await conditionsWidget.mount(widgetMount, widgetCtx);
    } else {
      await medicationsWidget.mount(widgetMount, widgetCtx);
    }
  };

  for (const v of views) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'zh-segmented-btn';
    btn.dataset['tab'] = v.key;
    btn.textContent = v.label;
    btn.setAttribute('aria-pressed', v.key === currentView ? 'true' : 'false');
    btn.addEventListener('click', () => {
      void mountView(v.key);
    });
    tabsEl.append(btn);
  }

  await mountView('grid');

  return () => {
    disposed = true;
    unmountWidgets();
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

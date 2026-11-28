import { createDataTable, createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

interface MealSnapshot {
  period_label?: string;
  total_patients?: number;
  total_encounters?: number;
  red_triage_cases?: number;
  immunizations_given?: number;
  beneficiaries_enrolled?: number;
  outbreak_signals?: number;
}

const bridge = createLifecycleBridge('zh-mfe-ngo-meal', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
  const siteName = context.hierarchy.site?.name ?? siteUid;
  const projectUid = context.hierarchy.project?.uid ?? 'ZH-BD-PROJ-000010';
  const countryCode = context.hierarchy.country?.isoCountryCode ?? 'BD';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';

  const actions = document.createElement('div');
  actions.style.display = 'flex';
  actions.style.gap = '8px';

  const aggregateBtn = document.createElement('button');
  aggregateBtn.type = 'button';
  aggregateBtn.className = 'zh-btn zh-btn-compact zh-btn-primary';
  aggregateBtn.textContent = 'Compute Site KPIs';

  const sitrepBtn = document.createElement('button');
  sitrepBtn.type = 'button';
  sitrepBtn.className = 'zh-btn zh-btn-compact';
  sitrepBtn.textContent = 'Generate Automated SitRep';

  actions.append(aggregateBtn, sitrepBtn);

  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'মূল্যায়ন (MEAL) ও সিটরেপ ড্যাশবোর্ড' : 'MEAL KPIs, SitReps & EWARS Outbreak Alerts',
      `${siteName} · Real-time cross-domain indicator rollup`,
      actions,
    ),
  );

  const kpiStrip = document.createElement('div');
  kpiStrip.className = 'zh-kpi-strip';
  kpiStrip.style.marginBottom = 'var(--space-4)';

  const sitrepBox = document.createElement('div');
  sitrepBox.style.marginBottom = 'var(--space-4)';

  const outbreakHost = document.createElement('div');
  panel.append(kpiStrip, sitrepBox, outbreakHost);
  container.append(panel);

  const renderKpiCards = (snap: MealSnapshot, labelNote: string): void => {
    const cards: Array<{ label: string; value: number | string }> = [
      { label: 'Active Patients', value: snap.total_patients ?? 0 },
      { label: 'Clinical Encounters', value: snap.total_encounters ?? 0 },
      { label: 'RED Triage Cases', value: snap.red_triage_cases ?? 0 },
      { label: 'EPI Doses Given', value: snap.immunizations_given ?? 0 },
      { label: 'Beneficiaries Enrolled', value: snap.beneficiaries_enrolled ?? 0 },
      { label: `Period (${labelNote})`, value: snap.period_label ?? new Date().toISOString().slice(0, 7) },
    ];
    kpiStrip.replaceChildren();
    for (const c of cards) {
      const card = document.createElement('div');
      card.className = 'zh-kpi-item';
      const lbl = document.createElement('div');
      lbl.className = 'zh-kpi-label';
      lbl.textContent = c.label;
      const val = document.createElement('div');
      val.className = 'zh-kpi-value zh-num';
      val.textContent = String(c.value);
      card.append(lbl, val);
      kpiStrip.append(card);
    }
  };

  renderKpiCards({}, 'Ready');

  const loadOutbreaks = async (): Promise<void> => {
    outbreakHost.innerHTML = `<div class="zh-skeleton-row"></div>`;
    try {
      const rows = await context.apiClient.requestHttp<Array<Record<string, unknown>>>(
        'GET',
        '/api/v1/ngo/sitrep/outbreaks',
      );
      if (disposed) return;
      outbreakHost.replaceChildren(
        createDataTable(
          [
            { key: 'condition_code', label: 'ICD-10' },
            { key: 'condition_name', label: 'Syndromic Signal' },
            { key: 'case_count', label: 'Cases', numeric: true },
            { key: 'threshold', label: 'EWARS Threshold', numeric: true },
            { key: 'severity', label: 'Alert Level' },
          ],
          rows,
          'No epidemiological outbreak thresholds exceeded at this site.',
        ),
      );
    } catch (err) {
      if (!disposed) {
        outbreakHost.replaceChildren();
        const warn = document.createElement('div');
        warn.className = 'zh-alert';
        warn.setAttribute('data-tone', 'warn');
        warn.textContent = `Offline surveillance mode: ${err instanceof Error ? err.message : String(err)}`;
        outbreakHost.append(warn);
      }
    }
  };

  const renderCritAlert = (message: string): void => {
    sitrepBox.replaceChildren();
    const errEl = document.createElement('div');
    errEl.className = 'zh-alert';
    errEl.setAttribute('data-tone', 'crit');
    errEl.textContent = message;
    sitrepBox.append(errEl);
  };

  aggregateBtn.addEventListener('click', async () => {
    aggregateBtn.disabled = true;
    try {
      const periodLabel = new Date().toISOString().slice(0, 7);
      const res = await optimisticWrite<MealSnapshot>(context, 'POST', '/api/v1/ngo/meal/aggregate', {
        country_code: countryCode,
        project_uid: projectUid,
        period_label: periodLabel,
      });
      if (!disposed) {
        const snap = res.response ?? { period_label: periodLabel };
        renderKpiCards(snap, res.syncedToNode ? 'Live Node' : 'OPFS Cached');
      }
    } catch (err) {
      if (!disposed) {
        renderCritAlert(err instanceof Error ? err.message : String(err));
      }
    } finally {
      aggregateBtn.disabled = false;
    }
  });

  sitrepBtn.addEventListener('click', async () => {
    sitrepBtn.disabled = true;
    sitrepBox.replaceChildren();
    const reportingPeriod = new Date().toISOString().slice(0, 7);
    try {
      const res = await optimisticWrite<{ uid?: string; summary_markdown?: string; total_encounters?: number }>(
        context,
        'POST',
        '/api/v1/ngo/sitrep/generate',
        {
          country_code: countryCode,
          project_uid: projectUid,
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          reporting_period: reportingPeriod,
        },
      );
      if (!disposed) {
        const rep = res.response;
        const markdown =
          rep?.summary_markdown ??
          `# Zarish Health Situation Report (${reportingPeriod})\n- Site: ${siteName} (${siteUid})\n- Project: ${projectUid}\n- Status: ${res.syncedToNode ? 'Compiled from SQLite ledger' : 'Queued offline in OPFS'}`;

        const card = document.createElement('div');
        card.className = 'zh-diff-pane';
        const heading = document.createElement('strong');
        heading.textContent = `Automated SitRep ${rep?.uid ?? '(Offline Draft)'}`;
        const pre = document.createElement('pre');
        pre.className = 'zh-code-pre';
        pre.textContent = markdown;
        card.append(heading, pre);
        sitrepBox.append(card);
      }
    } catch (err) {
      if (!disposed) {
        renderCritAlert(err instanceof Error ? err.message : String(err));
      }
    } finally {
      sitrepBtn.disabled = false;
    }
  });

  await loadOutbreaks();

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

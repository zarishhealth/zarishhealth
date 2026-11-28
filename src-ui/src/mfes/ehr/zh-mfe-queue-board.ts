import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import { BUNDLED_FORMS } from '@shell/config-data';
import type { FormRenderer } from '@shell/form-renderer';
import type { AppContext, VisitQueueItem } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-queue-board', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  let activeForm: FormRenderer | null = null;

  const siteName = context.hierarchy.site?.name ?? 'Active Site';
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const queuePanel = document.createElement('section');
  queuePanel.className = 'zh-panel';

  const refreshBtn = document.createElement('button');
  refreshBtn.type = 'button';
  refreshBtn.className = 'zh-btn zh-btn-compact';
  refreshBtn.textContent = context.locale === 'bn' ? 'সারি রিফ্রেশ' : 'Refresh Queue';
  queuePanel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ট্রায়াজ ও অপেক্ষমাণ সারি' : 'Triage & Waiting Queue',
      `${siteName} · ${siteUid}`,
      refreshBtn,
    ),
  );

  const queueBody = document.createElement('div');
  queuePanel.append(queueBody);

  const renderQueueItems = (items: VisitQueueItem[]): void => {
    queueBody.replaceChildren();
    if (items.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'zh-empty-state';
      empty.textContent =
        context.locale === 'bn'
          ? 'বর্তমানে কোনো রোগী অপেক্ষমাণ সারিতে নেই।'
          : 'No active patients waiting in the triage queue.';
      queueBody.append(empty);
      return;
    }

    const wrap = document.createElement('div');
    wrap.className = 'zh-table-wrap';
    const table = document.createElement('table');
    table.className = 'zh-table';
    table.innerHTML = `
      <thead>
        <tr>
          <th>Visit UID</th>
          <th>Patient UID</th>
          <th>Acuity</th>
          <th>Status</th>
          <th>Chief Complaint</th>
          <th>Checked In</th>
        </tr>
      </thead>
    `;
    const tbody = document.createElement('tbody');
    for (const item of items) {
      const tr = document.createElement('tr');
      const tdVisit = document.createElement('td');
      tdVisit.className = 'zh-num';
      tdVisit.textContent = item.uid;

      const tdPat = document.createElement('td');
      tdPat.className = 'zh-num';
      tdPat.textContent = item.patient_uid;

      const tdAcuity = document.createElement('td');
      const tag = document.createElement('span');
      tag.className = 'zh-acuity-tag';
      tag.setAttribute('data-acuity', item.triage_acuity);
      tag.textContent = item.triage_acuity;
      tdAcuity.append(tag);

      const tdStatus = document.createElement('td');
      tdStatus.textContent = item.queue_status;

      const tdComp = document.createElement('td');
      tdComp.textContent = item.chief_complaint;

      const tdTime = document.createElement('td');
      tdTime.className = 'zh-num';
      tdTime.textContent = item.checked_in_at.slice(0, 19).replace('T', ' ');

      tr.append(tdVisit, tdPat, tdAcuity, tdStatus, tdComp, tdTime);
      tbody.append(tr);
    }
    table.append(tbody);
    wrap.append(table);
    queueBody.append(wrap);
  };

  const queueCache = new Map<string, VisitQueueItem[]>();
  const cacheKey = `queue_${siteUid}`;
  const loadQueue = async (): Promise<void> => {
    queueBody.innerHTML = `<div class="zh-skeleton-row"></div><div class="zh-skeleton-row"></div>`;
    try {
      const items = await context.apiClient.getWaitingQueue();
      if (disposed) return;
      queueCache.set(cacheKey, items);
      renderQueueItems(items);
    } catch (err) {
      if (disposed) return;
      const cached = queueCache.get(cacheKey) ?? [];
      renderQueueItems(cached);
      if (cached.length === 0) {
        const alert = document.createElement('div');
        alert.className = 'zh-alert';
        alert.setAttribute('data-tone', 'warn');
        alert.style.marginTop = '12px';
        alert.textContent = err instanceof Error ? err.message : String(err);
        queueBody.append(alert);
      }
    }
  };

  refreshBtn.addEventListener('click', () => {
    void loadQueue();
  });

  const triageFormMount = document.createElement('div');
  const triageSchema = BUNDLED_FORMS.find((f) => f['x-zh-form'].formId === 'zh-form-clinical-triage');
  if (triageSchema) {
    activeForm = new context.formRenderer(triageFormMount, {
      schema: triageSchema,
      locale: context.locale,
      wasmDb: context.wasmDb,
      apiClient: context.apiClient,
      context: { patient: { gender: 'female', ageYears: 24, ageMonths: 288 } },
      submitLabel: context.locale === 'bn' ? 'ট্রায়াজ সংরক্ষণ' : 'Record Triage Acuity',
      onSubmit: async (values) => {
        let targetPatientUid = 'ZH-BD-PAT-000001';
        try {
          const patList = await context.apiClient.searchPatients('', 1);
          if (patList[0]?.id) {
            targetPatientUid = patList[0].id;
          }
        } catch {
          const wasmPat = await context.wasmDb.searchPatients(siteUid, '', 1).catch(() => null);
          if (wasmPat?.rows[0]?.uid) {
            targetPatientUid = wasmPat.rows[0].uid;
          }
        }

        const acuityRaw = String(values['triage_acuity'] ?? 'GREEN');
        const acuity =
          acuityRaw === 'RED' || acuityRaw === 'YELLOW' ? acuityRaw : 'GREEN';
        await optimisticWrite(context, 'POST', '/api/v1/ehr/visits/check-in', {
          country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
          site_uid: siteUid,
          actor_uid: context.session?.user_uid ?? 'SYSTEM',
          patient_uid: targetPatientUid,
          triage_acuity: acuity,
          chief_complaint: String(values['chief_complaint_text'] ?? values['chief_complaint_icd10'] ?? 'Triage'),
        });
        await loadQueue();
      },
    });
  }

  container.append(queuePanel, triageFormMount);
  await loadQueue();

  return () => {
    disposed = true;
    activeForm?.destroy();
    activeForm = null;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-encounter-entry', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ক্লিনিক্যাল কনসালটেশন (SOAP)' : 'Clinical Encounter & SOAP Note',
      `${context.hierarchy.site?.name ?? siteUid} · FHIR R5 Encounter`,
    ),
  );

  const form = document.createElement('form');
  form.className = 'zh-form';
  form.innerHTML = `
    <div class="zh-form-grid">
      <div class="zh-field">
        <label class="zh-field-label">Patient UID</label>
        <input class="zh-input zh-num" name="patient_uid" required placeholder="ZH-BD-PAT-000001" value="${context.params['patientUid'] ?? ''}" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Encounter Type</label>
        <select class="zh-select" name="encounter_type">
          <option value="AMB">Outpatient Ambulatory (AMB)</option>
          <option value="EMER">Emergency Stabilization (EMER)</option>
          <option value="HH">Community Outreach (HH)</option>
        </select>
      </div>
      <div class="zh-field zh-field-span-2">
        <label class="zh-field-label">Subjective (Chief Complaint & History)</label>
        <textarea class="zh-textarea" name="subjective" rows="3" required placeholder="Patient presents with fever and productive cough for 3 days..."></textarea>
      </div>
      <div class="zh-field zh-field-span-2">
        <label class="zh-field-label">Objective (Exam Findings)</label>
        <textarea class="zh-textarea" name="objective" rows="2" required placeholder="Temp 38.4C, SpO2 97%, bilateral clear breath sounds..."></textarea>
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Assessment / Differential</label>
        <input class="zh-input" name="assessment" required placeholder="Acute bronchitis, rule out pneumonia" />
      </div>
      <div class="zh-field">
        <label class="zh-field-label">Care Plan</label>
        <input class="zh-input" name="plan" required placeholder="Hydration, paracetamol PRN, return if dyspnea worsens" />
      </div>
    </div>
    <div class="zh-encounter-feedback"></div>
    <div class="zh-form-actions">
      <button type="submit" class="zh-btn zh-btn-primary">Sign & Complete Encounter</button>
    </div>
  `;

  const feedback = form.querySelector('.zh-encounter-feedback') as HTMLElement;
  const submitBtn = form.querySelector('button[type="submit"]') as HTMLButtonElement;

  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(form);
    submitBtn.disabled = true;
    feedback.replaceChildren();
    try {
      const res = await optimisticWrite<{ uid?: string }>(context, 'POST', '/api/v1/ehr/encounters', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: String(fd.get('patient_uid') ?? '').trim(),
        visit_uid: null,
        encounter_type: String(fd.get('encounter_type') ?? 'AMB'),
        subjective: String(fd.get('subjective') ?? '').trim(),
        objective: String(fd.get('objective') ?? '').trim(),
        assessment: String(fd.get('assessment') ?? '').trim(),
        plan: String(fd.get('plan') ?? '').trim(),
      });
      if (!disposed) {
        form.reset();
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Encounter ${res.response?.uid ?? ''} signed and queued for FHIR R5 synchronization.`
          : 'Offline mode: Clinical SOAP encounter saved optimistically in OPFS.';
        feedback.append(ok);
      }
    } catch (err) {
      if (!disposed) {
        const errBox = document.createElement('div');
        errBox.className = 'zh-alert';
        errBox.setAttribute('data-tone', 'crit');
        errBox.textContent = err instanceof Error ? err.message : String(err);
        feedback.append(errBox);
      }
    } finally {
      submitBtn.disabled = false;
    }
  });

  panel.append(form);
  container.append(panel);

  return () => {
    disposed = true;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

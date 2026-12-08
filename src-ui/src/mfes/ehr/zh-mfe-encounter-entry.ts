import { createLifecycleBridge, createPanelHeader, optimisticWrite } from '@mfes/_shared/workspace-helper';
import { resolveLiveFormSchema } from '@shell/config-data';
import type { FormRenderer } from '@shell/form-renderer';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-encounter-entry', async (container: HTMLElement, context: AppContext) => {
  let disposed = false;
  let formHandle: FormRenderer | null = null;
  const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';

  const panel = document.createElement('section');
  panel.className = 'zh-panel';
  panel.append(
    createPanelHeader(
      context.locale === 'bn' ? 'ক্লিনিক্যাল কনসালটেশন (SOAP · ICD-11)' : 'Clinical Encounter & SOAP Note (ICD-11)',
      `${context.hierarchy.site?.name ?? siteUid} · FHIR R5 Encounter`,
    ),
  );

  const patientBar = document.createElement('div');
  patientBar.className = 'zh-form-grid';
  const patientField = document.createElement('div');
  patientField.className = 'zh-field';
  const patientLabel = document.createElement('label');
  patientLabel.className = 'zh-field-label';
  patientLabel.setAttribute('for', 'zh-enc-patient-uid');
  patientLabel.textContent = context.locale === 'bn' ? 'রোগীর UID' : 'Patient UID';
  const patientInput = document.createElement('input');
  patientInput.id = 'zh-enc-patient-uid';
  patientInput.className = 'zh-input zh-num';
  patientInput.required = true;
  patientInput.placeholder = 'ZH-BD-PAT-000001';
  patientInput.value = context.params['patientUid'] ?? '';
  patientField.append(patientLabel, patientInput);
  patientBar.append(patientField);

  const formMount = document.createElement('div');
  const feedback = document.createElement('div');
  feedback.className = 'zh-encounter-feedback';

  panel.append(patientBar, formMount, feedback);
  container.append(panel);

  const schema = await resolveLiveFormSchema(context.apiClient, 'zh-form-opd-consultation-soap');
  if (disposed) return;

  if (!schema) {
    const errBox = document.createElement('div');
    errBox.className = 'zh-alert';
    errBox.setAttribute('data-tone', 'crit');
    errBox.textContent = 'OPD Consultation SOAP schema (zh-form-opd-consultation-soap) not found.';
    feedback.append(errBox);
    return;
  }

  formHandle = new context.formRenderer(formMount, {
    schema,
    locale: context.locale,
    wasmDb: context.wasmDb,
    apiClient: context.apiClient,
    onSubmit: async (values) => {
      feedback.replaceChildren();
      const patientUid = patientInput.value.trim();
      if (!patientUid) {
        const errBox = document.createElement('div');
        errBox.className = 'zh-alert';
        errBox.setAttribute('data-tone', 'crit');
        errBox.textContent = 'Patient UID is required before signing an encounter.';
        feedback.append(errBox);
        throw new Error('Patient UID is required');
      }

      const primaryDx = String(values['primary_diagnosis_icd11'] ?? '').trim();
      const secondaryDx = String(values['secondary_diagnosis_icd11'] ?? '').trim();
      const icdCodes = [primaryDx, secondaryDx].filter((c) => c.length > 0);
      const assessmentText = [
        primaryDx ? `Primary ICD-11: ${primaryDx}` : '',
        secondaryDx ? `Secondary ICD-11: ${secondaryDx}` : '',
        String(values['clinical_assessment'] ?? '').trim(),
      ]
        .filter((part) => part.length > 0)
        .join(' | ');

      const res = await optimisticWrite<{ uid?: string }>(context, 'POST', '/api/v1/ehr/encounters', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: patientUid,
        visit_uid: null,
        encounter_type: String(values['encounter_class'] ?? 'AMB'),
        subjective: String(values['subjective_hpi'] ?? values['chief_complaint'] ?? '').trim(),
        objective: String(values['objective_exam'] ?? '').trim(),
        assessment: assessmentText || 'Clinical OPD evaluation',
        plan: String(values['treatment_plan'] ?? '').trim(),
        icd10_codes: icdCodes,
      });

      if (!disposed) {
        const ok = document.createElement('div');
        ok.className = 'zh-alert';
        ok.setAttribute('data-tone', res.syncedToNode ? 'ok' : 'warn');
        ok.textContent = res.syncedToNode
          ? `Encounter ${res.response?.uid ?? ''} signed (ICD-11) and queued for FHIR R5 sync.`
          : 'Offline mode: Clinical SOAP encounter queued for sync.';
        feedback.append(ok);
      }
    },
  });

  return () => {
    disposed = true;
    formHandle?.destroy();
    formHandle = null;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

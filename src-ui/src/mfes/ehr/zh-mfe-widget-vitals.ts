import { createLifecycleBridge, optimisticWrite } from '@mfes/_shared/workspace-helper';
import { BUNDLED_FORMS } from '@shell/config-data';
import type { FormRenderer } from '@shell/form-renderer';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-widget-vitals', async (container: HTMLElement, context: AppContext) => {
  let formHandle: FormRenderer | null = null;
  const schema = BUNDLED_FORMS.find((f) => f['x-zh-form'].formId === 'zh-form-vitals-capture');

  if (!schema) {
    container.textContent = 'Vitals form schema not found.';
    return;
  }

  formHandle = new context.formRenderer(container, {
    schema,
    locale: context.locale,
    wasmDb: context.wasmDb,
    apiClient: context.apiClient,
    context: { patient: { ageYears: 24, ageMonths: 288 } },
    onSubmit: async (values) => {
      const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
      await optimisticWrite(context, 'POST', '/api/v1/ehr/observations', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        patient_uid: context.params['patientUid'] ?? 'ZH-BD-PAT-000001',
        encounter_uid: null,
        loinc_code: '8310-5',
        display: 'Vital Signs Panel',
        value_numeric: Number(values['body_temperature_c'] ?? 37.0),
        unit: 'Cel',
        category: 'vital-signs',
        vitals_payload: values,
      });
    },
  });

  return () => {
    formHandle?.destroy();
    formHandle = null;
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;

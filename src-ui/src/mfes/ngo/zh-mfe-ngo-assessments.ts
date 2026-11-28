import { createLifecycleBridge, optimisticWrite } from '@mfes/_shared/workspace-helper';
import { BUNDLED_FORMS } from '@shell/config-data';
import type { FormRenderer } from '@shell/form-renderer';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-ngo-assessments', async (container: HTMLElement, context: AppContext) => {
  let formHandle: FormRenderer | null = null;
  const schema = BUNDLED_FORMS.find(
    (f) => f['x-zh-form'].formId === 'zh-form-household-assessment',
  );

  if (!schema) {
    container.textContent = 'Household assessment schema not found.';
    return;
  }

  formHandle = new context.formRenderer(container, {
    schema,
    locale: context.locale,
    wasmDb: context.wasmDb,
    apiClient: context.apiClient,
    onSubmit: async (values) => {
      const siteUid = context.hierarchy.site?.uid ?? context.session?.site_uid ?? 'ZH-BD-SITE-000104';
      await optimisticWrite(context, 'POST', '/api/v1/ngo/assessments', {
        country_code: context.hierarchy.country?.isoCountryCode ?? 'BD',
        site_uid: siteUid,
        actor_uid: context.session?.user_uid ?? 'SYSTEM',
        household_code: `HH-${Date.now()}`,
        latitude: values['gps_latitude'] ?? null,
        longitude: values['gps_longitude'] ?? null,
        responses_json: values,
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

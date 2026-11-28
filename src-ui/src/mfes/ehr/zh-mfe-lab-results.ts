import { createEndpointMfe } from '@mfes/_shared/workspace-helper';

const endpoint = createEndpointMfe({
  id: 'zh-mfe-lab-results',
  subtitle: 'Diagnostic Reports & Critical Panic Value Alerts',
  listPath: '/api/v1/ehr/lab/critical',
  listTitle: 'critical laboratory results',
  primaryActionLabel: 'Create Lab Order',
  primaryActionRoute: '/ehr/lab/orders',
  columns: [
    { key: 'uid', label: 'Report UID' },
    { key: 'patient_uid', label: 'Patient UID' },
    { key: 'loinc_code', label: 'LOINC' },
    { key: 'test_name', label: 'Test Name' },
    { key: 'result_value', label: 'Result' },
    { key: 'interpretation', label: 'Flag' },
    { key: 'reported_at', label: 'Reported At' },
  ],
});

export const mount = endpoint.mount;
export const unmount = endpoint.unmount;
export default endpoint.module;

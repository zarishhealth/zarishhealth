import { createEndpointMfe } from '@mfes/_shared/workspace-helper';

const endpoint = createEndpointMfe({
  id: 'zh-mfe-care-programs',
  subtitle: 'Vertical Care Cohorts (TB DOTS · HIV ART · CMAM · NCD)',
  listPath: '/api/v1/ehr/programs',
  listTitle: 'active care program enrollments',
  columns: [
    { key: 'uid', label: 'Enrollment UID' },
    { key: 'patient_uid', label: 'Patient UID' },
    { key: 'program_kind', label: 'Program' },
    { key: 'outcome_status', label: 'Outcome Status' },
    { key: 'enrolled_at', label: 'Enrolled Date' },
  ],
});

export const mount = endpoint.mount;
export const unmount = endpoint.unmount;
export default endpoint.module;

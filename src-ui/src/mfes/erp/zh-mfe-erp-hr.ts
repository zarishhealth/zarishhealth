import { createEndpointMfe } from '@mfes/_shared/workspace-helper';

const endpoint = createEndpointMfe({
  id: 'zh-mfe-erp-hr',
  subtitle: 'Field Staff Directory, Duty Rosters & Attendance',
  listPath: '/api/v1/erp/hr/staff',
  listTitle: 'field staff members',
  columns: [
    { key: 'uid', label: 'Staff UID' },
    { key: 'full_name', label: 'Full Name' },
    { key: 'role_title', label: 'Role / Cadre' },
    { key: 'shift_roster', label: 'Shift Roster' },
    { key: 'leave_balance_days', label: 'Leave Days', numeric: true },
    { key: 'status', label: 'Status' },
  ],
});

export const mount = endpoint.mount;
export const unmount = endpoint.unmount;
export default endpoint.module;

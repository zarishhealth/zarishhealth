import { createEndpointMfe } from '@mfes/_shared/workspace-helper';

const endpoint = createEndpointMfe({
  id: 'zh-mfe-admin-console',
  subtitle: 'Site Identity Directory & Role-Based Access Control',
  listPath: '/api/v1/platform/identity/sites/:siteUid/users',
  listTitle: 'site practitioners and operators',
  columns: [
    { key: 'uid', label: 'User UID' },
    { key: 'username', label: 'Username' },
    { key: 'full_name', label: 'Full Name' },
    { key: 'role_code', label: 'Role' },
    { key: 'department_uid', label: 'Department UID' },
    { key: 'status', label: 'Status' },
  ],
});

export const mount = endpoint.mount;
export const unmount = endpoint.unmount;
export default endpoint.module;

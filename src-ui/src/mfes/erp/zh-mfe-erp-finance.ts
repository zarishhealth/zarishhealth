import { createEndpointMfe } from '@mfes/_shared/workspace-helper';

const endpoint = createEndpointMfe({
  id: 'zh-mfe-erp-finance',
  subtitle: 'Multi-Currency Site Ledger & Petty Cash Vouchers',
  listPath: '/api/v1/erp/finance/ledger',
  listTitle: 'financial ledger entries',
  primaryActionLabel: 'View Grants',
  primaryActionRoute: '/erp/grants',
  columns: [
    { key: 'uid', label: 'Voucher UID' },
    { key: 'grant_uid', label: 'Grant UID' },
    { key: 'voucher_type', label: 'Type' },
    { key: 'category', label: 'Category' },
    { key: 'amount', label: 'Amount', numeric: true },
    { key: 'currency', label: 'Currency' },
    { key: 'posted_at', label: 'Posted' },
  ],
});

export const mount = endpoint.mount;
export const unmount = endpoint.unmount;
export default endpoint.module;

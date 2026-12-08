export type LocaleCode = 'en' | 'bn';

export interface CachedPatientRow {
  uid: string;
  siteUid: string;
  nationalOrCampId: string | null;
  givenName: string;
  familyName: string;
  gender: string;
  birthDate: string;
  phone: string | null;
  updatedAt: string;
}

export interface CachedBeneficiaryRow {
  uid: string;
  siteUid: string;
  householdCode: string;
  headName: string;
  householdSize: number;
  vulnerabilityScore: number;
  updatedAt: string;
}

export interface CachedTerminologyRow {
  uid: string;
  system: string;
  code: string;
  display: string;
  displayBn: string | null;
  category: string;
}

export interface OptimisticMutationRow {
  id: string;
  mfeId: string;
  siteUid: string;
  method: string;
  path: string;
  payloadJson: string;
  syncState: 'SYNCED_NODE' | 'QUEUED_OFFLINE';
  createdAt: string;
}

export interface WasmSearchResult<T> {
  rows: T[];
  elapsedMs: number;
  storageMode: 'opfs' | 'memory';
}

export interface WasmCacheStats {
  initialized: boolean;
  storageMode: 'opfs' | 'memory';
  phiStorageMode: 'memory';
  patientCount: number;
  beneficiaryCount: number;
  terminologyCount: number;
  optimisticQueueCount?: number;
}

export type WorkerCommand =
  | { id: number; type: 'INIT' }
  | { id: number; type: 'UPSERT_PATIENTS'; rows: CachedPatientRow[] }
  | { id: number; type: 'SEARCH_PATIENTS'; siteUid: string; query: string; limit: number }
  | { id: number; type: 'UPSERT_BENEFICIARIES'; rows: CachedBeneficiaryRow[] }
  | { id: number; type: 'SEARCH_BENEFICIARIES'; siteUid: string; query: string; limit: number }
  | { id: number; type: 'UPSERT_TERMINOLOGY'; rows: CachedTerminologyRow[] }
  | { id: number; type: 'SEARCH_TERMINOLOGY'; query: string; system?: string; limit: number }
  | { id: number; type: 'RECORD_OPTIMISTIC'; row: OptimisticMutationRow }
  | { id: number; type: 'LIST_OPTIMISTIC'; siteUid: string; mfeId?: string; limit: number }
  | { id: number; type: 'CLEAR_PHI_CACHE' }
  | { id: number; type: 'STATS' };

export type WorkerResponse =
  | { id: number; ok: true; payload: unknown }
  | { id: number; ok: false; error: string };

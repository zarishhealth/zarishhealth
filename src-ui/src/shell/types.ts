import type { WasmEdgeCache } from '@db-wasm/client';
import type { LocaleCode } from '@db-wasm/types';
import type { ZarishApiClient } from './api-client';
import type { FormRenderer } from './form-renderer';

export type ThemeMode = 'daylight' | 'sunlight' | 'night';

export type DomainKind = 'PLATFORM' | 'EHR' | 'ERP' | 'NGO';

export interface AuthSession {
  token: string;
  user_uid: string;
  username: string;
  full_name: string;
  role_code: string;
  site_uid: string;
  department_uid: string;
  issued_at: string;
  expires_at: string;
}

export interface OrganizationNode {
  uid: string;
  code: string;
  name: string;
  legalType: string;
  headquartersCountry: string;
  defaultLocale: string;
  status: string;
}

export interface CountryMissionNode {
  uid: string;
  organizationUid: string;
  isoCountryCode: string;
  name: string;
  currency: string;
  timezone: string;
  supportedLocalesJson?: string;
  supportedLocales?: string[];
  fhirHubEndpoint: string | null;
  status: string;
}

export interface ProjectOfficeNode {
  uid: string;
  countryUid: string;
  name: string;
  grantCode: string | null;
  startDate: string;
  endDate: string | null;
  status: string;
}

export interface DepartmentNode {
  uid: string;
  projectUid: string;
  code: string;
  name: string;
  status?: string;
}

export interface SiteNode {
  uid: string;
  departmentUid: string;
  name: string;
  siteType: string;
  offlineSyncScope: boolean | number;
  latitude: number | null;
  longitude: number | null;
  status: string;
}

export interface HierarchyTree {
  organizations: OrganizationNode[];
  countryMissions: CountryMissionNode[];
  projectOffices: ProjectOfficeNode[];
  departments: DepartmentNode[];
  sites: SiteNode[];
}

export interface ActiveHierarchyContext {
  organization: OrganizationNode | null;
  country: CountryMissionNode | null;
  project: ProjectOfficeNode | null;
  department: DepartmentNode | null;
  site: SiteNode | null;
}

export interface ImportMapShell {
  id: string;
  entry: string;
  mountSlot: string;
  defaultRoute: string;
}

export interface ImportMapModule {
  id: string;
  domain: DomainKind;
  entry: string;
  route: string;
  mountSlot: string;
  navGroup: string;
  labels: Record<string, string>;
  allowedRoles: string[];
  requiredSiteTypes: string[];
  enabled: boolean;
}

export interface ImportMapManifest {
  $schema?: string;
  version: string;
  imports: Record<string, string>;
  shell: ImportMapShell;
  modules: ImportMapModule[];
}

export interface SyncCheckpoint {
  site_uid: string;
  last_lamport_clock: number;
  last_bundle_id: string | null;
  last_synced_at: string | null;
}

export interface SyncSummary {
  site_uid: string;
  pending_count: number;
  synced_count: number;
  conflict_count: number;
  failed_count: number;
  checkpoint: SyncCheckpoint | null;
}

export interface SyncQueueEntry {
  id: string;
  site_uid: string;
  domain: string;
  resource_type: string;
  resource_id: string;
  operation: string;
  lamport_clock: number;
  payload_json: string;
  status: string;
  conflict_server_json: string | null;
  retry_count: number;
  last_error: string | null;
  created_at: string;
  synced_at: string | null;
}

export interface FhirSyncCycleReport {
  probed_online: boolean;
  hub_endpoint: string | null;
  pending_scanned: number;
  synced_count: number;
  conflict_count: number;
  failed_count: number;
  bundle_id: string | null;
}

export interface FormSchemaRecord {
  uid: string;
  form_id: string;
  version: string;
  domain: string;
  fhir_resource_type: string;
  schema_json: string;
  is_active: number;
  updated_at: string;
}

export interface ReferenceConcept {
  uid: string;
  system: string;
  code: string;
  display: string;
  category: string;
}

export interface FhirPatient {
  resourceType: string;
  id: string;
  active: boolean;
  identifier?: Array<{ system?: string; value?: string }>;
  name: Array<{ family?: string; given?: string[]; text?: string }>;
  telecom?: Array<{ system?: string; value?: string }>;
  gender: string;
  birthDate: string;
}

export interface VisitQueueItem {
  uid: string;
  site_uid: string;
  patient_uid: string;
  triage_acuity: 'RED' | 'YELLOW' | 'GREEN';
  queue_status: string;
  chief_complaint: string;
  checked_in_at: string;
  completed_at: string | null;
  fhir_json: string;
}

export interface MfeMountContext {
  module: ImportMapModule;
  params: Record<string, string>;
  locale: LocaleCode;
  session: AuthSession | null;
  hierarchy: ActiveHierarchyContext;
  apiClient: ZarishApiClient;
  wasmDb: WasmEdgeCache;
  formRenderer: typeof FormRenderer;
  navigate: (route: string) => void;
  onSessionChange: (session: AuthSession | null) => void;
}

export type AppContext = MfeMountContext;

export interface ZarishMfeHandle {
  unmount: () => void;
  updateContext?: (ctx: MfeMountContext) => void;
}

export interface ZarishMfeModule {
  id: string;
  mount: (container: HTMLElement, context: AppContext) => Promise<ZarishMfeHandle | void> | ZarishMfeHandle | void;
  unmount?: () => void;
}

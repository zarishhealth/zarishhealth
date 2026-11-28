import type {
  AuthSession,
  FhirPatient,
  FhirSyncCycleReport,
  FormSchemaRecord,
  HierarchyTree,
  ImportMapManifest,
  ReferenceConcept,
  SyncQueueEntry,
  SyncSummary,
  VisitQueueItem,
} from './types';

export type TransportMode = 'tauri-ipc' | 'axum-http';

export interface HealthResponse {
  status: string;
  site_uid?: string;
  siteUid?: string;
  lamport_clock?: number;
  lamportClock?: number;
}

export interface LoginPayload {
  username: string;
  secret: string;
  site_uid: string;
}

export interface RegisterPatientInput {
  country_code: string;
  site_uid: string;
  actor_uid: string;
  national_or_camp_id: string | null;
  given_name: string;
  family_name: string;
  gender: string;
  birth_date: string;
  phone: string | null;
  biometric_hash: string | null;
  allow_possible_duplicate: boolean;
}

export interface CheckInVisitInput {
  country_code: string;
  site_uid: string;
  actor_uid: string;
  patient_uid: string;
  triage_acuity: 'RED' | 'YELLOW' | 'GREEN';
  chief_complaint: string;
}

/**
 * Unified typed API client routing calls seamlessly to native Tauri v2 IPC (`invoke`)
 * when running inside the compiled desktop/mobile shell, or to the embedded `127.0.0.1:8181`
 * Axum loopback server over Bearer-authenticated HTTP.
 */
export class ZarishApiClient {
  private session: AuthSession | null = null;
  private listeners = new Set<(session: AuthSession | null) => void>();
  private readonly loopbackOrigin: string;

  public constructor() {
    if (
      typeof window !== 'undefined' &&
      window.location.hostname === '127.0.0.1' &&
      window.location.port === '8181'
    ) {
      this.loopbackOrigin = window.location.origin;
    } else {
      this.loopbackOrigin = 'http://127.0.0.1:8181';
    }
  }

  public getTransportMode(): TransportMode {
    return this.isTauriRuntime() ? 'tauri-ipc' : 'axum-http';
  }

  public isTauriRuntime(): boolean {
    return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
  }

  public getSession(): AuthSession | null {
    return this.session;
  }

  public subscribeSession(fn: (session: AuthSession | null) => void): () => void {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  }

  private setSession(next: AuthSession | null): void {
    this.session = next;
    for (const listener of this.listeners) {
      listener(next);
    }
  }

  public async invokeIpc<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
    const core = await import('@tauri-apps/api/core');
    return core.invoke<T>(command, args);
  }

  public async requestHttp<T>(
    method: 'GET' | 'POST' | 'PUT' | 'DELETE',
    path: string,
    body?: unknown,
    requireAuth = true,
  ): Promise<T> {
    const headers: Record<string, string> = {
      Accept: 'application/json',
    };

    if (body !== undefined) {
      headers['Content-Type'] = 'application/json';
    }

    if (requireAuth) {
      if (!this.session?.token) {
        throw new Error('Authentication required');
      }
      headers['Authorization'] = `Bearer ${this.session.token}`;
    }

    const controller = new AbortController();
    const timer = globalThis.setTimeout(() => controller.abort(), 12_000);

    try {
      const response = await fetch(`${this.loopbackOrigin}${path}`, {
        method,
        headers,
        body: body !== undefined ? JSON.stringify(body) : null,
        signal: controller.signal,
      });

      if (response.status === 401 && requireAuth) {
        this.setSession(null);
      }

      if (!response.ok) {
        let message = `HTTP ${response.status}`;
        try {
          const errPayload = (await response.json()) as { error?: string };
          if (errPayload.error) {
            message = errPayload.error;
          }
        } catch {
          // Ignore invalid JSON error payload
        }
        throw new Error(message);
      }

      return (await response.json()) as T;
    } finally {
      globalThis.clearTimeout(timer);
    }
  }

  private async call<T>(
    ipcCommand: string,
    ipcArgs: Record<string, unknown>,
    httpMethod: 'GET' | 'POST' | 'PUT' | 'DELETE',
    httpPath: string,
    httpBody?: unknown,
    requireAuth = true,
  ): Promise<T> {
    if (this.isTauriRuntime()) {
      const args = requireAuth
        ? { sessionToken: this.requireSessionToken(), ...ipcArgs }
        : ipcArgs;
      return this.invokeIpc<T>(ipcCommand, args);
    }
    return this.requestHttp<T>(httpMethod, httpPath, httpBody, requireAuth);
  }

  private requireSessionToken(): string {
    if (!this.session?.token) {
      throw new Error('Active local session required');
    }
    return this.session.token;
  }

  public async healthCheck(): Promise<HealthResponse> {
    return this.call<HealthResponse>(
      'ipc_health_check',
      {},
      'GET',
      '/api/health',
      undefined,
      false,
    );
  }

  public async probeConnectivity(): Promise<boolean> {
    try {
      await this.healthCheck();
      return true;
    } catch {
      return false;
    }
  }

  public async loginOffline(payload: LoginPayload): Promise<AuthSession> {
    const session = await this.call<AuthSession>(
      'ipc_auth_login',
      { payload },
      'POST',
      '/api/v1/platform/auth/login',
      payload,
      false,
    );
    this.setSession(session);
    return session;
  }

  public async logout(): Promise<void> {
    if (!this.session) {
      return;
    }
    try {
      await this.call<unknown>(
        'ipc_auth_logout',
        {},
        'POST',
        '/api/v1/platform/auth/logout',
        {},
        true,
      );
    } finally {
      this.setSession(null);
    }
  }

  public async getImportMap(): Promise<ImportMapManifest> {
    return this.call<ImportMapManifest>(
      'ipc_config_get_importmap',
      {},
      'GET',
      '/api/v1/platform/config/importmap',
      undefined,
      false,
    );
  }

  public async getHierarchyTree(): Promise<HierarchyTree> {
    return this.call<HierarchyTree>(
      'ipc_hierarchy_get_tree',
      {},
      'GET',
      '/api/v1/platform/hierarchy/tree',
      undefined,
      true,
    );
  }

  public async listFormSchemas(domain?: string): Promise<FormSchemaRecord[]> {
    const query = domain ? `?domain=${encodeURIComponent(domain)}` : '';
    return this.call<FormSchemaRecord[]>(
      'ipc_config_list_form_schemas',
      { domain: domain ?? null },
      'GET',
      `/api/v1/platform/config/forms${query}`,
      undefined,
      true,
    );
  }

  public async upsertFormSchema(
    countryCode: string,
    schemaJson: Record<string, unknown>,
  ): Promise<FormSchemaRecord> {
    return this.call<FormSchemaRecord>(
      'ipc_config_upsert_form_schema',
      { countryCode, schemaJson },
      'POST',
      '/api/v1/platform/config/forms',
      { country_code: countryCode, schema_json: schemaJson },
      true,
    );
  }

  public async searchReferenceConcepts(
    query: string,
    system?: string,
    limit = 20,
  ): Promise<ReferenceConcept[]> {
    const params = new URLSearchParams({ q: query, limit: String(limit) });
    if (system) {
      params.set('system', system);
    }
    return this.call<ReferenceConcept[]>(
      'ipc_reference_search',
      { system: system ?? null, query, limit },
      'GET',
      `/api/v1/platform/reference/search?${params.toString()}`,
      undefined,
      true,
    );
  }

  public async getSyncSummary(siteUid?: string): Promise<SyncSummary> {
    return this.call<SyncSummary>(
      'ipc_sync_summary',
      { siteUid: siteUid ?? null },
      'GET',
      '/api/v1/platform/sync/summary',
      undefined,
      true,
    );
  }

  public async listSyncConflicts(): Promise<SyncQueueEntry[]> {
    return this.call<SyncQueueEntry[]>(
      'ipc_sync_list_conflicts',
      {},
      'GET',
      '/api/v1/platform/sync/conflicts',
      undefined,
      true,
    );
  }

  public async resolveSyncConflict(
    queueId: string,
    strategy: 'KeepLocal' | 'AcceptServer',
  ): Promise<SyncQueueEntry> {
    const body = { strategy };
    return this.call<SyncQueueEntry>(
      'ipc_sync_resolve_conflict',
      { queueId, strategy: body },
      'POST',
      `/api/v1/platform/sync/conflicts/${encodeURIComponent(queueId)}/resolve`,
      body,
      true,
    );
  }

  public async triggerFhirSync(hubBaseUrl?: string): Promise<FhirSyncCycleReport> {
    return this.call<FhirSyncCycleReport>(
      'ipc_sync_trigger_now',
      { hubBaseUrl: hubBaseUrl ?? null },
      'POST',
      '/api/v1/platform/sync/trigger',
      { hub_base_url: hubBaseUrl ?? null },
      true,
    );
  }

  public async searchPatients(query: string, limit = 25): Promise<FhirPatient[]> {
    const params = new URLSearchParams({ q: query, limit: String(limit) });
    return this.call<FhirPatient[]>(
      'ipc_ehr_patient_search',
      { query, limit },
      'GET',
      `/api/v1/ehr/patients?${params.toString()}`,
      undefined,
      true,
    );
  }

  public async registerPatient(req: RegisterPatientInput): Promise<FhirPatient> {
    return this.call<FhirPatient>(
      'ipc_ehr_patient_register',
      { req },
      'POST',
      '/api/v1/ehr/patients',
      req,
      true,
    );
  }

  public async getPatient(patientUid: string): Promise<FhirPatient> {
    return this.call<FhirPatient>(
      'ipc_ehr_patient_get',
      { patientUid },
      'GET',
      `/api/v1/ehr/patients/${encodeURIComponent(patientUid)}`,
      undefined,
      true,
    );
  }

  public async getWaitingQueue(): Promise<VisitQueueItem[]> {
    return this.call<VisitQueueItem[]>(
      'ipc_ehr_visit_waiting_queue',
      {},
      'GET',
      '/api/v1/ehr/visits/queue',
      undefined,
      true,
    );
  }

  public async checkInVisit(input: CheckInVisitInput): Promise<VisitQueueItem> {
    return this.call<VisitQueueItem>(
      'ipc_ehr_visit_check_in',
      { input },
      'POST',
      '/api/v1/ehr/visits/check-in',
      input,
      true,
    );
  }
}

export const apiClient = new ZarishApiClient();

import type {
  CachedBeneficiaryRow,
  CachedPatientRow,
  CachedTerminologyRow,
  OptimisticMutationRow,
  WasmCacheStats,
  WasmSearchResult,
  WorkerCommand,
  WorkerResponse,
} from './types';

type PendingRequest = {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
};

/**
 * Typed client orchestrating the dedicated SQLite-WASM + OPFS Web Worker
 * for sub-15ms client-side patient lookup, beneficiary caching, and ICD-10/LOINC search.
 */
export class WasmEdgeCache {
  private worker: Worker | null = null;
  private nextId = 1;
  private pending = new Map<number, PendingRequest>();
  private initPromise: Promise<WasmCacheStats> | null = null;

  public async init(): Promise<WasmCacheStats> {
    if (this.initPromise) {
      return this.initPromise;
    }

    this.initPromise = (async () => {
      if (typeof Worker === 'undefined') {
        return {
          initialized: false,
          storageMode: 'memory',
          phiStorageMode: 'memory',
          patientCount: 0,
          beneficiaryCount: 0,
          terminologyCount: 0,
        };
      }

      if (!this.worker) {
        this.worker = new Worker(new URL('./sqlite-worker.ts', import.meta.url), {
          type: 'module',
          name: 'zh-sqlite-wasm-opfs',
        });

        this.worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
          const msg = event.data;
          const entry = this.pending.get(msg.id);
          if (!entry) {
            return;
          }
          this.pending.delete(msg.id);
          if (msg.ok) {
            entry.resolve(msg.payload);
          } else {
            entry.reject(new Error(msg.error));
          }
        };

        this.worker.onerror = (err: ErrorEvent) => {
          const reason = new Error(err.message || 'SQLite-WASM worker failure');
          for (const entry of this.pending.values()) {
            entry.reject(reason);
          }
          this.pending.clear();
        };
      }

      return this.send<WasmCacheStats>({ id: 0, type: 'INIT' });
    })();

    return this.initPromise;
  }

  public async upsertPatients(rows: CachedPatientRow[]): Promise<number> {
    await this.init();
    return this.send<number>({ id: 0, type: 'UPSERT_PATIENTS', rows });
  }

  public async searchPatients(
    siteUid: string,
    query: string,
    limit = 25,
  ): Promise<WasmSearchResult<CachedPatientRow>> {
    await this.init();
    return this.send<WasmSearchResult<CachedPatientRow>>({
      id: 0,
      type: 'SEARCH_PATIENTS',
      siteUid,
      query,
      limit,
    });
  }

  public async upsertBeneficiaries(rows: CachedBeneficiaryRow[]): Promise<number> {
    await this.init();
    return this.send<number>({ id: 0, type: 'UPSERT_BENEFICIARIES', rows });
  }

  public async searchBeneficiaries(
    siteUid: string,
    query: string,
    limit = 25,
  ): Promise<WasmSearchResult<CachedBeneficiaryRow>> {
    await this.init();
    return this.send<WasmSearchResult<CachedBeneficiaryRow>>({
      id: 0,
      type: 'SEARCH_BENEFICIARIES',
      siteUid,
      query,
      limit,
    });
  }

  public async upsertTerminology(rows: CachedTerminologyRow[]): Promise<number> {
    await this.init();
    return this.send<number>({ id: 0, type: 'UPSERT_TERMINOLOGY', rows });
  }

  public async searchTerminology(
    query: string,
    system?: string,
    limit = 15,
  ): Promise<WasmSearchResult<CachedTerminologyRow>> {
    await this.init();
    const cmd: WorkerCommand =
      system !== undefined
        ? { id: 0, type: 'SEARCH_TERMINOLOGY', query, system, limit }
        : { id: 0, type: 'SEARCH_TERMINOLOGY', query, limit };
    return this.send<WasmSearchResult<CachedTerminologyRow>>(cmd);
  }

  public async recordOptimisticWrite(row: OptimisticMutationRow): Promise<OptimisticMutationRow> {
    await this.init();
    return this.send<OptimisticMutationRow>({ id: 0, type: 'RECORD_OPTIMISTIC', row });
  }

  public async listOptimisticWrites(
    siteUid: string,
    mfeId?: string,
    limit = 25,
  ): Promise<OptimisticMutationRow[]> {
    await this.init();
    const cmd: WorkerCommand =
      mfeId !== undefined
        ? { id: 0, type: 'LIST_OPTIMISTIC', siteUid, mfeId, limit }
        : { id: 0, type: 'LIST_OPTIMISTIC', siteUid, limit };
    return this.send<OptimisticMutationRow[]>(cmd);
  }

  public async getStats(): Promise<WasmCacheStats> {
    await this.init();
    return this.send<WasmCacheStats>({ id: 0, type: 'STATS' });
  }

  public async clearPhiCache(): Promise<boolean> {
    if (!this.worker) {
      return true;
    }
    return this.send<boolean>({ id: 0, type: 'CLEAR_PHI_CACHE' });
  }

  private send<T>(command: WorkerCommand): Promise<T> {
    const worker = this.worker;
    if (!worker) {
      return Promise.reject(new Error('SQLite-WASM worker is unavailable'));
    }

    const id = this.nextId++;
    const payload = { ...command, id };

    return new Promise<T>((resolve, reject) => {
      const timer = globalThis.setTimeout(() => {
        if (this.pending.has(id)) {
          this.pending.delete(id);
          reject(new Error(`SQLite-WASM worker timed out for ${command.type}`));
        }
      }, 10_000);

      this.pending.set(id, {
        resolve: (value: unknown) => {
          globalThis.clearTimeout(timer);
          resolve(value as T);
        },
        reject: (err: Error) => {
          globalThis.clearTimeout(timer);
          reject(err);
        },
      });

      worker.postMessage(payload);
    });
  }
}

export const wasmEdgeCache = new WasmEdgeCache();

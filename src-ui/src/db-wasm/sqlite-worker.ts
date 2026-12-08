import sqlite3InitModule, { type Sqlite3Static, type SqlValue } from '@sqlite.org/sqlite-wasm';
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

type WasmDbInstance = InstanceType<Sqlite3Static['oo1']['DB']>;

const workerScope = globalThis as unknown as DedicatedWorkerGlobalScope;

/**
 * Strict Zero-Persistent-Browser-PHI Architecture:
 * - `refDb` (OPFS `/zarish-nonphi-reference.sqlite3` or `:memory:`): stores ONLY non-PHI
 *   clinical terminologies (WHO ICD-11 MMS, SNOMED CT GPS, LOINC, DICOM, GS1/EML).
 * - `phiMemDb` (ALWAYS `:memory:`): holds volatile session-scoped patient/beneficiary
 *   search indexes and is wiped immediately on logout or user switch via `CLEAR_PHI_CACHE`.
 */
let refDb: WasmDbInstance | null = null;
let phiMemDb: WasmDbInstance | null = null;
let refStorageMode: 'opfs' | 'memory' = 'memory';

const SEED_TERMINOLOGY: CachedTerminologyRow[] = [
  // WHO ICD-11 MMS (Primary Diagnostic Coding Standard)
  { uid: 'ZH-GL-TERM-000001', system: 'http://id.who.int/icd/release/11/mms', code: '1A00', display: 'Cholera / Acute watery diarrhoea (ICD-10: A00/A09)', displayBn: 'কলেরা / তীব্র পানিবাহিত ডায়রিয়া', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000002', system: 'http://id.who.int/icd/release/11/mms', code: '1A40', display: 'Gastroenteritis or colitis of infectious origin (ICD-10: A09)', displayBn: 'সংক্রামক গ্যাস্ট্রোএন্টেরাইটিস / ডায়রিয়া', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000003', system: 'http://id.who.int/icd/release/11/mms', code: 'CA07.0', display: 'Acute upper respiratory infection, unspecified (ICD-10: J06.9)', displayBn: 'তীব্র শ্বাসনালীর সংক্রমণ', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000004', system: 'http://id.who.int/icd/release/11/mms', code: 'CA40.Z', display: 'Pneumonia, organism unspecified (ICD-10: J18.9)', displayBn: 'সন্দেহভাজন নিউমোনিয়া', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000005', system: 'http://id.who.int/icd/release/11/mms', code: 'MG26', display: 'Fever of other or unknown origin (ICD-10: R50.9)', displayBn: 'অনির্দিষ্ট জ্বর', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000006', system: 'http://id.who.int/icd/release/11/mms', code: '1F4Z', display: 'Malaria, unspecified (ICD-10: B54)', displayBn: 'সন্দেহভাজন ম্যালেরিয়া', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000007', system: 'http://id.who.int/icd/release/11/mms', code: '1D2Z', display: 'Dengue, unspecified (ICD-10: A97)', displayBn: 'ডেঙ্গু জ্বর', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000008', system: 'http://id.who.int/icd/release/11/mms', code: '5B51', display: 'Wasting / Severe acute malnutrition (SAM) (ICD-10: E43)', displayBn: 'তীব্র অপুষ্টি (SAM)', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000009', system: 'http://id.who.int/icd/release/11/mms', code: 'BA00', display: 'Essential hypertension (ICD-10: I10)', displayBn: 'উচ্চ রক্তচাপ', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000010', system: 'http://id.who.int/icd/release/11/mms', code: '5A11', display: 'Type 2 diabetes mellitus (ICD-10: E11.9)', displayBn: 'টাইপ ২ ডায়াবেটিস', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000011', system: 'http://id.who.int/icd/release/11/mms', code: 'QA43', display: 'Antenatal / obstetric health care contact (ICD-10: Z34/O80)', displayBn: 'গর্ভকালীন ও প্রসূতি সেবা', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000012', system: 'http://id.who.int/icd/release/11/mms', code: '1F03', display: 'Measles (ICD-10: B05.9)', displayBn: 'হাম (সন্দেহভাজন/নিশ্চিত)', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000013', system: 'http://id.who.int/icd/release/11/mms', code: '1B10', display: 'Tuberculosis of the respiratory system (ICD-10: A15.0)', displayBn: 'ফুসফুসের যক্ষ্মা', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000014', system: 'http://id.who.int/icd/release/11/mms', code: '1C1G', display: 'Acute jaundice syndrome / Viral hepatitis (ICD-10: B15/B17.2)', displayBn: 'তীব্র জন্ডিস সিনড্রোম / হেপাটাইটিস', category: 'ICD-11' },
  { uid: 'ZH-GL-TERM-000015', system: 'http://id.who.int/icd/release/11/mms', code: 'ND56', display: 'Unspecified trauma or acute injury (ICD-10: T14.90)', displayBn: 'তীব্র আঘাত বা ট্রমা', category: 'ICD-11' },
  // SNOMED CT Global Patient Set (GPS) — Allergies & Clinical Findings
  { uid: 'ZH-GL-TERM-000021', system: 'http://snomed.info/sct', code: '91936005', display: 'Allergy to penicillin', displayBn: 'পেনিসিলিন অ্যালার্জি', category: 'SNOMED-GPS' },
  { uid: 'ZH-GL-TERM-000022', system: 'http://snomed.info/sct', code: '91939003', display: 'Allergy to sulfonamide', displayBn: 'সালফোনামাইড অ্যালার্জি', category: 'SNOMED-GPS' },
  { uid: 'ZH-GL-TERM-000023', system: 'http://snomed.info/sct', code: '293586001', display: 'Allergy to aspirin / NSAID', displayBn: 'অ্যাসপিরিন অ্যালার্জি', category: 'SNOMED-GPS' },
  { uid: 'ZH-GL-TERM-000024', system: 'http://snomed.info/sct', code: '418634005', display: 'Allergic reaction to substance', displayBn: 'অ্যালার্জিক প্রতিক্রিয়া', category: 'SNOMED-GPS' },
  { uid: 'ZH-GL-TERM-000025', system: 'http://snomed.info/sct', code: '195967001', display: 'Asthma', displayBn: 'অ্যাজমা / হাঁপানি', category: 'SNOMED-GPS' },
  // LOINC — Vitals, Anthropometry & Laboratory Panels
  { uid: 'ZH-GL-TERM-000031', system: 'http://loinc.org', code: '8310-5', display: 'Body temperature', displayBn: 'শরীরের তাপমাত্রা', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000032', system: 'http://loinc.org', code: '8867-4', display: 'Heart rate', displayBn: 'হৃৎস্পন্দন', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000033', system: 'http://loinc.org', code: '9279-1', display: 'Respiratory rate', displayBn: 'শ্বাস-প্রশ্বাসের হার', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000034', system: 'http://loinc.org', code: '2708-6', display: 'Oxygen saturation in Arterial blood (SpO2)', displayBn: 'অক্সিজেন মাত্রা SpO2', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000035', system: 'http://loinc.org', code: '56072-2', display: 'Mid-upper arm circumference (MUAC)', displayBn: 'বাহুর মধ্যভাগের পরিমাপ', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000036', system: 'http://loinc.org', code: '15074-8', display: 'Random blood glucose [Moles/volume]', displayBn: 'রক্তের শর্করা', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000037', system: 'http://loinc.org', code: '58410-2', display: 'Complete blood count (CBC) panel', displayBn: 'কমপ্লিট ব্লাড কাউন্ট (CBC)', category: 'LOINC' },
  { uid: 'ZH-GL-TERM-000038', system: 'http://loinc.org', code: '51587-4', display: 'Malaria rapid diagnostic test (RDT)', displayBn: 'ম্যালেরিয়া র‍্যাপিড টেস্ট (RDT)', category: 'LOINC' },
];

async function initDatabases(): Promise<WasmCacheStats> {
  if (refDb && phiMemDb) {
    return readStats(refDb, phiMemDb);
  }

  const sqlite3 = await sqlite3InitModule({
    print: () => {},
    printErr: () => {},
  });

  // 1. Non-PHI Reference DB (OPFS when available, never stores patient/beneficiary PII)
  if (sqlite3.oo1.OpfsDb) {
    try {
      refDb = new sqlite3.oo1.OpfsDb('/zarish-nonphi-reference.sqlite3');
      refStorageMode = 'opfs';
    } catch {
      refDb = new sqlite3.oo1.DB(':memory:');
      refStorageMode = 'memory';
    }
  } else {
    refDb = new sqlite3.oo1.DB(':memory:');
    refStorageMode = 'memory';
  }

  refDb.exec(`
    PRAGMA journal_mode = WAL;
    PRAGMA synchronous = NORMAL;
    PRAGMA temp_store = MEMORY;

    CREATE TABLE IF NOT EXISTS wasm_terminology_cache (
      uid TEXT PRIMARY KEY,
      system TEXT NOT NULL,
      code TEXT NOT NULL,
      display TEXT NOT NULL,
      display_bn TEXT,
      category TEXT NOT NULL,
      search_text TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_wasm_terminology_search
      ON wasm_terminology_cache (system, search_text);
  `);

  // 2. Volatile In-Memory PHI Index (strictly ':memory:', wiped on logout)
  phiMemDb = new sqlite3.oo1.DB(':memory:');
  phiMemDb.exec(`
    PRAGMA temp_store = MEMORY;

    CREATE TABLE IF NOT EXISTS wasm_patients_cache (
      uid TEXT PRIMARY KEY,
      site_uid TEXT NOT NULL,
      national_or_camp_id TEXT,
      given_name TEXT NOT NULL,
      family_name TEXT NOT NULL,
      gender TEXT NOT NULL,
      birth_date TEXT NOT NULL,
      phone TEXT,
      search_text TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_wasm_patients_site_search
      ON wasm_patients_cache (site_uid, search_text);

    CREATE TABLE IF NOT EXISTS wasm_beneficiaries_cache (
      uid TEXT PRIMARY KEY,
      site_uid TEXT NOT NULL,
      household_code TEXT NOT NULL,
      head_name TEXT NOT NULL,
      household_size INTEGER NOT NULL,
      vulnerability_score INTEGER NOT NULL,
      search_text TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_wasm_beneficiaries_site_search
      ON wasm_beneficiaries_cache (site_uid, search_text);

    CREATE TABLE IF NOT EXISTS wasm_offline_mutations (
      id TEXT PRIMARY KEY,
      mfe_id TEXT NOT NULL,
      site_uid TEXT NOT NULL,
      method TEXT NOT NULL,
      path TEXT NOT NULL,
      payload_json TEXT NOT NULL,
      sync_state TEXT NOT NULL,
      created_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_wasm_offline_mutations_site
      ON wasm_offline_mutations (site_uid, mfe_id, created_at DESC);
  `);

  const existingTerms = Number(
    refDb.selectValue('SELECT COUNT(*) FROM wasm_terminology_cache') ?? 0,
  );
  if (existingTerms === 0) {
    upsertTerminologyRows(refDb, SEED_TERMINOLOGY);
  }

  return readStats(refDb, phiMemDb);
}

function requireRefDb(): WasmDbInstance {
  if (!refDb) {
    throw new Error('SQLite-WASM reference DB is not initialized');
  }
  return refDb;
}

function requirePhiMemDb(): WasmDbInstance {
  if (!phiMemDb) {
    throw new Error('SQLite-WASM volatile PHI memory cache is not initialized');
  }
  return phiMemDb;
}

function clearVolatilePhiCache(instance: WasmDbInstance): boolean {
  instance.exec(`
    DELETE FROM wasm_patients_cache;
    DELETE FROM wasm_beneficiaries_cache;
    DELETE FROM wasm_offline_mutations;
  `);
  return true;
}

function upsertPatientsRows(instance: WasmDbInstance, rows: CachedPatientRow[]): number {
  if (rows.length === 0) {
    return 0;
  }

  instance.transaction((tx) => {
    const stmt = tx.prepare(`
      INSERT INTO wasm_patients_cache (
        uid, site_uid, national_or_camp_id, given_name, family_name,
        gender, birth_date, phone, search_text, updated_at
      ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
      ON CONFLICT(uid) DO UPDATE SET
        site_uid = excluded.site_uid,
        national_or_camp_id = excluded.national_or_camp_id,
        given_name = excluded.given_name,
        family_name = excluded.family_name,
        gender = excluded.gender,
        birth_date = excluded.birth_date,
        phone = excluded.phone,
        search_text = excluded.search_text,
        updated_at = excluded.updated_at
    `);
    try {
      for (const row of rows) {
        const searchText = [
          row.uid,
          row.nationalOrCampId ?? '',
          row.givenName,
          row.familyName,
          row.phone ?? '',
        ]
          .join(' ')
          .toLowerCase();

        stmt.bind([
          row.uid,
          row.siteUid,
          row.nationalOrCampId,
          row.givenName,
          row.familyName,
          row.gender,
          row.birthDate,
          row.phone,
          searchText,
          row.updatedAt,
        ]);
        stmt.step();
        stmt.clearBindings();
        stmt.reset();
      }
    } finally {
      stmt.finalize();
    }
  });

  return rows.length;
}

function upsertBeneficiariesRows(instance: WasmDbInstance, rows: CachedBeneficiaryRow[]): number {
  if (rows.length === 0) {
    return 0;
  }

  instance.transaction((tx) => {
    const stmt = tx.prepare(`
      INSERT INTO wasm_beneficiaries_cache (
        uid, site_uid, household_code, head_name, household_size,
        vulnerability_score, search_text, updated_at
      ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
      ON CONFLICT(uid) DO UPDATE SET
        site_uid = excluded.site_uid,
        household_code = excluded.household_code,
        head_name = excluded.head_name,
        household_size = excluded.household_size,
        vulnerability_score = excluded.vulnerability_score,
        search_text = excluded.search_text,
        updated_at = excluded.updated_at
    `);
    try {
      for (const row of rows) {
        const searchText = `${row.uid} ${row.householdCode} ${row.headName}`.toLowerCase();
        stmt.bind([
          row.uid,
          row.siteUid,
          row.householdCode,
          row.headName,
          row.householdSize,
          row.vulnerabilityScore,
          searchText,
          row.updatedAt,
        ]);
        stmt.step();
        stmt.clearBindings();
        stmt.reset();
      }
    } finally {
      stmt.finalize();
    }
  });

  return rows.length;
}

function upsertTerminologyRows(instance: WasmDbInstance, rows: CachedTerminologyRow[]): number {
  if (rows.length === 0) {
    return 0;
  }

  instance.transaction((tx) => {
    const stmt = tx.prepare(`
      INSERT INTO wasm_terminology_cache (
        uid, system, code, display, display_bn, category, search_text
      ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
      ON CONFLICT(uid) DO UPDATE SET
        system = excluded.system,
        code = excluded.code,
        display = excluded.display,
        display_bn = excluded.display_bn,
        category = excluded.category,
        search_text = excluded.search_text
    `);
    try {
      for (const row of rows) {
        const searchText = `${row.code} ${row.display} ${row.displayBn ?? ''} ${row.category}`.toLowerCase();
        stmt.bind([
          row.uid,
          row.system,
          row.code,
          row.display,
          row.displayBn,
          row.category,
          searchText,
        ]);
        stmt.step();
        stmt.clearBindings();
        stmt.reset();
      }
    } finally {
      stmt.finalize();
    }
  });

  return rows.length;
}

function asStr(val: SqlValue | undefined): string {
  return typeof val === 'string' ? val : String(val ?? '');
}

function asOptStr(val: SqlValue | undefined): string | null {
  return val === null || val === undefined ? null : String(val);
}

function searchPatients(
  instance: WasmDbInstance,
  siteUid: string,
  query: string,
  limit: number,
): WasmSearchResult<CachedPatientRow> {
  const t0 = performance.now();
  const q = `%${query.trim().toLowerCase()}%`;
  const capped = Math.max(1, Math.min(limit, 100));

  const rawRows =
    query.trim().length === 0
      ? instance.selectObjects(
          `SELECT uid, site_uid, national_or_camp_id, given_name, family_name, gender, birth_date, phone, updated_at
           FROM wasm_patients_cache
           WHERE site_uid = ?1
           ORDER BY updated_at DESC
           LIMIT ?2`,
          [siteUid, capped],
        )
      : instance.selectObjects(
          `SELECT uid, site_uid, national_or_camp_id, given_name, family_name, gender, birth_date, phone, updated_at
           FROM wasm_patients_cache
           WHERE site_uid = ?1 AND search_text LIKE ?2
           ORDER BY updated_at DESC
           LIMIT ?3`,
          [siteUid, q, capped],
        );

  const rows: CachedPatientRow[] = rawRows.map((r) => ({
    uid: asStr(r['uid']),
    siteUid: asStr(r['site_uid']),
    nationalOrCampId: asOptStr(r['national_or_camp_id']),
    givenName: asStr(r['given_name']),
    familyName: asStr(r['family_name']),
    gender: asStr(r['gender']),
    birthDate: asStr(r['birth_date']),
    phone: asOptStr(r['phone']),
    updatedAt: asStr(r['updated_at']),
  }));

  return {
    rows,
    elapsedMs: Number((performance.now() - t0).toFixed(2)),
    storageMode: 'memory',
  };
}

function searchBeneficiaries(
  instance: WasmDbInstance,
  siteUid: string,
  query: string,
  limit: number,
): WasmSearchResult<CachedBeneficiaryRow> {
  const t0 = performance.now();
  const q = `%${query.trim().toLowerCase()}%`;
  const capped = Math.max(1, Math.min(limit, 100));

  const rawRows =
    query.trim().length === 0
      ? instance.selectObjects(
          `SELECT uid, site_uid, household_code, head_name, household_size, vulnerability_score, updated_at
           FROM wasm_beneficiaries_cache
           WHERE site_uid = ?1
           ORDER BY vulnerability_score DESC, updated_at DESC
           LIMIT ?2`,
          [siteUid, capped],
        )
      : instance.selectObjects(
          `SELECT uid, site_uid, household_code, head_name, household_size, vulnerability_score, updated_at
           FROM wasm_beneficiaries_cache
           WHERE site_uid = ?1 AND search_text LIKE ?2
           ORDER BY vulnerability_score DESC
           LIMIT ?3`,
          [siteUid, q, capped],
        );

  const rows: CachedBeneficiaryRow[] = rawRows.map((r) => ({
    uid: asStr(r['uid']),
    siteUid: asStr(r['site_uid']),
    householdCode: asStr(r['household_code']),
    headName: asStr(r['head_name']),
    householdSize: Number(r['household_size'] ?? 0),
    vulnerabilityScore: Number(r['vulnerability_score'] ?? 0),
    updatedAt: asStr(r['updated_at']),
  }));

  return {
    rows,
    elapsedMs: Number((performance.now() - t0).toFixed(2)),
    storageMode: 'memory',
  };
}

function searchTerminology(
  instance: WasmDbInstance,
  query: string,
  system: string | undefined,
  limit: number,
): WasmSearchResult<CachedTerminologyRow> {
  const t0 = performance.now();
  const q = `%${query.trim().toLowerCase()}%`;
  const capped = Math.max(1, Math.min(limit, 50));

  const rawRows = system
    ? instance.selectObjects(
        `SELECT uid, system, code, display, display_bn, category
         FROM wasm_terminology_cache
         WHERE system = ?1 AND search_text LIKE ?2
         ORDER BY code ASC
         LIMIT ?3`,
        [system, q, capped],
      )
    : instance.selectObjects(
        `SELECT uid, system, code, display, display_bn, category
         FROM wasm_terminology_cache
         WHERE search_text LIKE ?1
         ORDER BY code ASC
         LIMIT ?2`,
        [q, capped],
      );

  const rows: CachedTerminologyRow[] = rawRows.map((r) => ({
    uid: asStr(r['uid']),
    system: asStr(r['system']),
    code: asStr(r['code']),
    display: asStr(r['display']),
    displayBn: asOptStr(r['display_bn']),
    category: asStr(r['category']),
  }));

  return {
    rows,
    elapsedMs: Number((performance.now() - t0).toFixed(2)),
    storageMode: refStorageMode,
  };
}

function readStats(refInstance: WasmDbInstance, phiInstance: WasmDbInstance): WasmCacheStats {
  const patientCount = Number(
    phiInstance.selectValue('SELECT COUNT(*) FROM wasm_patients_cache') ?? 0,
  );
  const beneficiaryCount = Number(
    phiInstance.selectValue('SELECT COUNT(*) FROM wasm_beneficiaries_cache') ?? 0,
  );
  const terminologyCount = Number(
    refInstance.selectValue('SELECT COUNT(*) FROM wasm_terminology_cache') ?? 0,
  );
  const optimisticQueueCount = Number(
    phiInstance.selectValue(
      "SELECT COUNT(*) FROM wasm_offline_mutations WHERE sync_state = 'QUEUED_OFFLINE'",
    ) ?? 0,
  );

  return {
    initialized: true,
    storageMode: refStorageMode,
    phiStorageMode: 'memory',
    patientCount,
    beneficiaryCount,
    terminologyCount,
    optimisticQueueCount,
  };
}

function recordOptimisticMutation(
  instance: WasmDbInstance,
  row: OptimisticMutationRow,
): OptimisticMutationRow {
  const stmt = instance.prepare(`
    INSERT INTO wasm_offline_mutations (
      id, mfe_id, site_uid, method, path, payload_json, sync_state, created_at
    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
    ON CONFLICT(id) DO UPDATE SET
      sync_state = excluded.sync_state,
      payload_json = excluded.payload_json
  `);
  try {
    stmt.bind([
      row.id,
      row.mfeId,
      row.siteUid,
      row.method,
      row.path,
      row.payloadJson,
      row.syncState,
      row.createdAt,
    ]);
    stmt.step();
  } finally {
    stmt.finalize();
  }
  return row;
}

function listOptimisticMutations(
  instance: WasmDbInstance,
  siteUid: string,
  mfeId: string | undefined,
  limit: number,
): OptimisticMutationRow[] {
  const capped = Math.max(1, Math.min(limit, 100));
  const rawRows = mfeId
    ? instance.selectObjects(
        `SELECT id, mfe_id, site_uid, method, path, payload_json, sync_state, created_at
         FROM wasm_offline_mutations
         WHERE site_uid = ?1 AND mfe_id = ?2
         ORDER BY created_at DESC
         LIMIT ?3`,
        [siteUid, mfeId, capped],
      )
    : instance.selectObjects(
        `SELECT id, mfe_id, site_uid, method, path, payload_json, sync_state, created_at
         FROM wasm_offline_mutations
         WHERE site_uid = ?1
         ORDER BY created_at DESC
         LIMIT ?2`,
        [siteUid, capped],
      );

  return rawRows.map((r) => ({
    id: asStr(r['id']),
    mfeId: asStr(r['mfe_id']),
    siteUid: asStr(r['site_uid']),
    method: asStr(r['method']),
    path: asStr(r['path']),
    payloadJson: asStr(r['payload_json']),
    syncState: asStr(r['sync_state']) === 'QUEUED_OFFLINE' ? 'QUEUED_OFFLINE' : 'SYNCED_NODE',
    createdAt: asStr(r['created_at']),
  }));
}

workerScope.onmessage = async (event: MessageEvent<WorkerCommand>) => {
  const cmd = event.data;
  let response: WorkerResponse;

  try {
    let payload: unknown;
    switch (cmd.type) {
      case 'INIT':
        payload = await initDatabases();
        break;
      case 'UPSERT_PATIENTS':
        payload = upsertPatientsRows(requirePhiMemDb(), cmd.rows);
        break;
      case 'SEARCH_PATIENTS':
        payload = searchPatients(requirePhiMemDb(), cmd.siteUid, cmd.query, cmd.limit);
        break;
      case 'UPSERT_BENEFICIARIES':
        payload = upsertBeneficiariesRows(requirePhiMemDb(), cmd.rows);
        break;
      case 'SEARCH_BENEFICIARIES':
        payload = searchBeneficiaries(requirePhiMemDb(), cmd.siteUid, cmd.query, cmd.limit);
        break;
      case 'UPSERT_TERMINOLOGY':
        payload = upsertTerminologyRows(requireRefDb(), cmd.rows);
        break;
      case 'SEARCH_TERMINOLOGY':
        payload = searchTerminology(requireRefDb(), cmd.query, cmd.system, cmd.limit);
        break;
      case 'RECORD_OPTIMISTIC':
        payload = recordOptimisticMutation(requirePhiMemDb(), cmd.row);
        break;
      case 'LIST_OPTIMISTIC':
        payload = listOptimisticMutations(requirePhiMemDb(), cmd.siteUid, cmd.mfeId, cmd.limit);
        break;
      case 'CLEAR_PHI_CACHE':
        payload = clearVolatilePhiCache(requirePhiMemDb());
        break;
      case 'STATS':
        payload = readStats(requireRefDb(), requirePhiMemDb());
        break;
    }
    response = { id: cmd.id, ok: true, payload };
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    response = { id: cmd.id, ok: false, error: message };
  }

  workerScope.postMessage(response);
};

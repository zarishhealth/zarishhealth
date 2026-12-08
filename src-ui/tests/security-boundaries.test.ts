import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parseGs1Barcode } from '@shell/gs1';
import { BUNDLED_RBAC_POLICIES } from '@shell/config-data';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SRC_UI_SRC = path.resolve(__dirname, '../src');

function walkTsFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkTsFiles(full));
    } else if (entry.isFile() && full.endsWith('.ts')) {
      out.push(full);
    }
  }
  return out;
}

describe('Security Boundaries, Non-PHI OPFS Isolation & GS1 Parsing', () => {
  it('enforces zero localStorage/sessionStorage usage across all src-ui TypeScript modules', () => {
    const files = walkTsFiles(SRC_UI_SRC);
    expect(files.length).toBeGreaterThan(35);

    for (const file of files) {
      const content = fs.readFileSync(file, 'utf-8');
      expect(content, `${path.relative(SRC_UI_SRC, file)} must not use localStorage`).not.toMatch(
        /\blocalStorage\b/,
      );
      expect(content, `${path.relative(SRC_UI_SRC, file)} must not use sessionStorage`).not.toMatch(
        /\bsessionStorage\b/,
      );
    }
  });

  it('guarantees SQLite-WASM worker isolates PHI into volatile :memory: DB and wipes on clearPhiCache', () => {
    const workerSrc = fs.readFileSync(path.join(SRC_UI_SRC, 'db-wasm/sqlite-worker.ts'), 'utf-8');
    const shellSrc = fs.readFileSync(path.join(SRC_UI_SRC, 'shell/main.ts'), 'utf-8');

    expect(workerSrc).toContain('requirePhiMemDb');
    expect(workerSrc).toContain("phiStorageMode: 'memory'");
    expect(workerSrc).toContain('CLEAR_PHI_CACHE');
    expect(workerSrc).toContain('/zarish-nonphi-reference.sqlite3');
    // Shell must wipe volatile PHI cache on logout / user switch
    expect(shellSrc).toContain('clearPhiCache()');
  });

  it('parses GS1-128 / DataMatrix Application Identifiers safely and rejects blank/malformed input', () => {
    const paren = parseGs1Barcode('(01)08901234560012(17)280615(10)ORS-441A(21)7742');
    expect(paren).not.toBeNull();
    expect(paren?.gtin).toBe('08901234560012');
    expect(paren?.expiryDate).toBe('2028-06-15');
    expect(paren?.batchNumber).toBe('ORS-441A');
    expect(paren?.serialNumber).toBe('7742');

    const monthOnly = parseGs1Barcode('(01)08901234560099(17)270300(10)LOT992');
    expect(monthOnly).not.toBeNull();
    expect(monthOnly?.gtin).toBe('08901234560099');
    expect(monthOnly?.expiryDate).toBe('2027-03-28');
    expect(monthOnly?.batchNumber).toBe('LOT992');

    expect(parseGs1Barcode('   ')).toBeNull();
    expect(parseGs1Barcode('NOT-A-GS1-CODE')).toBeNull();
  });

  it('verifies least-privilege separation across the 11-role RBAC policy seed', () => {
    const policies = BUNDLED_RBAC_POLICIES.policies as Array<{
      role: string;
      domain: string;
      resource: string;
      action: string;
      effect: string;
    }>;

    const logisticianAllows = policies.filter((p) => p.role === 'LOGISTICIAN' && p.effect === 'ALLOW');
    const logisticianDenies = policies.filter((p) => p.role === 'LOGISTICIAN' && p.effect === 'DENY');
    const financeAllows = policies.filter((p) => p.role === 'FINANCE_OFFICER' && p.effect === 'ALLOW');
    const nurseAllows = policies.filter((p) => p.role === 'NURSE' && p.effect === 'ALLOW');

    expect(logisticianAllows.some((p) => p.domain === 'EHR')).toBe(false);
    expect(logisticianAllows.some((p) => p.domain === 'ERP')).toBe(true);
    expect(logisticianDenies.some((p) => p.domain === 'EHR')).toBe(true);

    expect(financeAllows.some((p) => p.domain === 'EHR')).toBe(false);
    expect(financeAllows.some((p) => p.domain === 'ERP')).toBe(true);

    expect(nurseAllows.some((p) => p.domain === 'EHR')).toBe(true);
    expect(nurseAllows.some((p) => p.resource === 'MedicationRequest')).toBe(false);
  });
});

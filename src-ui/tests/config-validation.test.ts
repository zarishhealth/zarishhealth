import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const CONFIG_ROOT = path.resolve(__dirname, '../../config');

function readJson<T = Record<string, unknown>>(relPath: string): T {
  const fullPath = path.join(CONFIG_ROOT, relPath);
  const raw = fs.readFileSync(fullPath, 'utf-8');
  return JSON.parse(raw) as T;
}

describe('Zarish Health Operational Config Packs & 25 Bilingual Form Schemas', () => {
  it('validates deployment-profiles.json with Minimal Clinic and CPI Bangladesh profiles', () => {
    const doc = readJson<{
      activeProfileId: string;
      profiles: Array<{
        profileId: string;
        organizationName: string;
        countryIso: string;
        scaleMode: string;
        siteEquivalenceLevel: string;
        enableCampSubhierarchy: boolean;
        standards: {
          primaryDiagnosisSystem: string;
          fhirVersion: string;
          enableBdCoreR4Bridge: boolean;
          enableDicomImaging: boolean;
          enableGs1Logistics: boolean;
        };
      }>;
    }>('deployment-profiles.json');

    expect(doc.activeProfileId).toBe('cpi-bangladesh-coxsbazar');
    expect(doc.profiles.length).toBeGreaterThanOrEqual(2);

    const minimal = doc.profiles.find((p) => p.profileId === 'minimal-clinic-starter');
    const cpiBd = doc.profiles.find((p) => p.profileId === 'cpi-bangladesh-coxsbazar');

    expect(minimal).toBeDefined();
    expect(minimal?.enableCampSubhierarchy).toBe(false);

    expect(cpiBd).toBeDefined();
    expect(cpiBd?.organizationName).toBe('Community Partners International');
    expect(cpiBd?.countryIso).toBe('BD');
    expect(cpiBd?.siteEquivalenceLevel).toBe('CAMP');
    expect(cpiBd?.enableCampSubhierarchy).toBe(true);
    expect(cpiBd?.standards.primaryDiagnosisSystem).toBe('http://id.who.int/icd/release/11/mms');
    expect(cpiBd?.standards.fhirVersion).toBe('5.0.0');
    expect(cpiBd?.standards.enableBdCoreR4Bridge).toBe(true);
    expect(cpiBd?.standards.enableDicomImaging).toBe(true);
    expect(cpiBd?.standards.enableGs1Logistics).toBe(true);
  });

  it('validates 10-column CPI Bangladesh Admin 0-5 + Rohingya Camp/Block/Sub-Block hierarchy integrity', () => {
    const doc = readJson<{
      columns: string[];
      siteEquivalenceLevel: string;
      nodes: Array<{
        uuid: string;
        name: string;
        description: string;
        level_id: string;
        parent_level_id: string | null;
        child_level_id: string | null;
        path: string;
        url: string | null;
        mapping: string | null;
        reference: string | null;
      }>;
    }>('geo/bd-cpi-rohingya-hierarchy.json');

    expect(doc.columns).toEqual([
      'uuid',
      'name',
      'description',
      'level_id',
      'parent_level_id',
      'child_level_id',
      'path',
      'url',
      'mapping',
      'reference',
    ]);
    expect(doc.siteEquivalenceLevel).toBe('CAMP');
    expect(doc.nodes.length).toBeGreaterThanOrEqual(20);

    const byUuid = new Map(doc.nodes.map((n) => [n.uuid, n]));
    expect(byUuid.size).toBe(doc.nodes.length);

    for (const node of doc.nodes) {
      expect(node.uuid.length).toBeGreaterThan(0);
      expect(node.path.startsWith('/BD')).toBe(true);
      if (node.parent_level_id !== null) {
        expect(byUuid.has(node.parent_level_id)).toBe(true);
      }
    }

    const levels = new Set(doc.nodes.map((n) => n.level_id));
    for (const reqLevel of [
      'ADMIN_0',
      'ADMIN_1',
      'ADMIN_2',
      'ADMIN_3',
      'ADMIN_4',
      'ADMIN_5',
      'CAMP',
      'BLOCK',
      'SUB_BLOCK',
    ]) {
      expect(levels.has(reqLevel)).toBe(true);
    }

    const orgSeed = readJson<{
      organization: { code: string; name: string };
      countryMissions: Array<{
        projectOffices: Array<{
          departments: Array<{
            sites: Array<{ uid: string }>;
          }>;
        }>;
      }>;
    }>('hierarchy.seed.json');

    expect(orgSeed.organization.code).toBe('CPI');
    expect(orgSeed.organization.name).toBe('Community Partners International');

    const siteUids = new Set<string>();
    for (const mission of orgSeed.countryMissions) {
      for (const proj of mission.projectOffices) {
        for (const dept of proj.departments) {
          for (const site of dept.sites) {
            siteUids.add(site.uid);
          }
        }
      }
    }

    const camps = doc.nodes.filter((n) => n.level_id === 'CAMP');
    expect(camps.length).toBeGreaterThanOrEqual(4);
    for (const camp of camps) {
      expect(camp.mapping).toMatch(/^ZH-BD-SITE-\d{6}$/);
      expect(siteUids.has(camp.mapping!)).toBe(true);
    }
  });

  it('validates WHO ICD-11 MMS, SNOMED CT GPS, LOINC, EML/IEHK, EPI, EWARS, and 11-role RBAC packs', () => {
    const terms = readJson<{
      systems: Record<string, string>;
      concepts: Array<{
        system: string;
        code: string;
        displayEn: string;
        displayBn: string;
        icd10Crosswalk?: string;
      }>;
    }>('terminology/icd11-snomed-loinc.json');

    expect(terms.systems['icd11Mms']).toBe('http://id.who.int/icd/release/11/mms');
    expect(terms.systems['snomedCtGps']).toBe('http://snomed.info/sct');
    expect(terms.systems['loinc']).toBe('http://loinc.org');
    expect(terms.concepts.some((c) => c.system === 'http://id.who.int/icd/release/11/mms')).toBe(true);
    expect(terms.concepts.some((c) => c.system === 'http://snomed.info/sct')).toBe(true);
    expect(terms.concepts.some((c) => c.system === 'http://loinc.org')).toBe(true);

    const eml = readJson<Record<string, unknown>>('terminology/essential-medicines-iehk.json');
    expect(JSON.stringify(eml)).toContain('IEHK');
    expect(JSON.stringify(eml)).toContain('AMOX-500');

    const epi = readJson<Record<string, unknown>>('terminology/epi-schedules.json');
    expect(JSON.stringify(epi)).toContain('BCG');

    const ewars = readJson<Record<string, unknown>>('surveillance/ewars-meal-thresholds.json');
    expect(JSON.stringify(ewars)).toContain('1A00');

    const rbac = readJson<{
      roles: string[];
      policies: Array<{
        role: string;
        domain: string;
        resource: string;
        action: string;
        scopeTier: string;
        effect: string;
      }>;
    }>('rbac-policies.seed.json');
    expect(rbac.roles.length).toBe(11);
    expect(rbac.policies.length).toBeGreaterThanOrEqual(40);
  });

  it('validates manifest.json and every single one of the 25 bilingual JSON Form Schemas', () => {
    const manifest = readJson<{
      columns: string[];
      forms: Array<{
        uuid: string;
        formId: string;
        file: string;
        domain: string;
        name: string;
        level_id: string;
        path: string;
        mapping: string;
        reference: string;
      }>;
    }>('forms/manifest.json');

    expect(manifest.columns.length).toBe(10);
    expect(manifest.forms.length).toBe(25);

    const seenFormIds = new Set<string>();
    for (const entry of manifest.forms) {
      const relFile = path.join('forms', entry.file);
      const fullPath = path.join(CONFIG_ROOT, relFile);
      expect(fs.existsSync(fullPath), `missing form file ${relFile}`).toBe(true);

      const schema = readJson<{
        $schema: string;
        type: string;
        'x-zh-form': {
          formId: string;
          version: string;
          domain: string;
          labels: { en: string; bn: string };
        };
        'x-zh-skipLogic'?: Array<{
          targetField: string;
          condition: { field?: string; context?: string; operator: string };
        }>;
        'x-zh-calculations'?: Array<{
          targetField: string;
          formula: string;
        }>;
        properties: Record<
          string,
          {
            type: string;
            'x-zh-labels'?: { en: string; bn: string };
          }
        >;
      }>(relFile);

      expect(schema.$schema).toContain('2020-12');
      expect(schema.type).toBe('object');
      const meta = schema['x-zh-form'];
      expect(meta.formId).toBe(entry.formId);
      expect(seenFormIds.has(meta.formId)).toBe(false);
      seenFormIds.add(meta.formId);
      expect(meta.labels.en.length).toBeGreaterThan(2);
      expect(meta.labels.bn.length).toBeGreaterThan(2);

      const fieldKeys = Object.keys(schema.properties);
      expect(fieldKeys.length).toBeGreaterThanOrEqual(3);

      for (const [key, prop] of Object.entries(schema.properties)) {
        expect(prop['x-zh-labels']?.en, `${meta.formId}.${key} missing English label`).toBeTruthy();
        expect(prop['x-zh-labels']?.bn, `${meta.formId}.${key} missing Bangla label`).toBeTruthy();
      }

      for (const rule of schema['x-zh-skipLogic'] ?? []) {
        expect(fieldKeys.includes(rule.targetField), `${meta.formId} skipLogic target '${rule.targetField}' missing`).toBe(true);
        if (rule.condition.field) {
          expect(fieldKeys.includes(rule.condition.field), `${meta.formId} skipLogic condition '${rule.condition.field}' missing`).toBe(true);
        }
      }

      for (const calc of schema['x-zh-calculations'] ?? []) {
        expect(fieldKeys.includes(calc.targetField), `${meta.formId} calculation target '${calc.targetField}' missing`).toBe(true);
        expect(calc.formula.trim().length).toBeGreaterThan(0);
      }
    }
  });

  it('validates importmap.json contains 1 host shell plus 30 feature MFE entries (31 ESM bundles)', () => {
    const importmap = readJson<{
      imports: Record<string, string>;
      shell: { id: string };
      modules: Array<{ id: string }>;
    }>('importmap.json');

    expect(importmap.shell.id).toBe('zh-mfe-shell');
    expect(Object.keys(importmap.imports).length).toBe(31);
    expect(importmap.modules.length).toBe(30);
  });
});

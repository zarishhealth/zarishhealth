import deploymentProfilesRaw from '../../../config/deployment-profiles.json';
import featureFlagsRaw from '../../../config/feature-flags.json';
import formManifestRaw from '../../../config/forms/manifest.json';
import bdGeoHierarchyRaw from '../../../config/geo/bd-cpi-rohingya-hierarchy.json';
import hierarchySeedRaw from '../../../config/hierarchy.seed.json';
import importmapRaw from '../../../config/importmap.json';
import rbacPoliciesRaw from '../../../config/rbac-policies.seed.json';
import terminologyPackRaw from '../../../config/terminology/icd11-snomed-loinc.json';
import type { ZarishApiClient } from './api-client';
import type { ZarishFormSchema } from './form-renderer';
import type {
  ActiveHierarchyContext,
  CountryMissionNode,
  DepartmentNode,
  HierarchyTree,
  ImportMapManifest,
  OrganizationNode,
  ProjectOfficeNode,
  SiteNode,
} from './types';

export interface GeoHierarchyNode {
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
}

export interface DeploymentProfileSpec {
  profileId: string;
  organizationName: string;
  countryIso: string;
  scaleMode: string;
  description: string;
  enabledTiers: string[];
  geoAdminDepth: number;
  enableCampSubhierarchy: boolean;
  siteEquivalenceLevel: string;
  defaultSiteUid: string;
}

export interface FormManifestEntry {
  uuid: string;
  formId: string;
  file: string;
  domain: string;
  targetMfe: string;
  fhirResourceType: string;
  name: string;
  description: string;
  level_id: string;
  parent_level_id: string | null;
  child_level_id: string | null;
  path: string;
  url: string;
  mapping: string;
  reference: string;
}

export const BUNDLED_IMPORTMAP: ImportMapManifest = importmapRaw as unknown as ImportMapManifest;
export const BUNDLED_FEATURE_FLAGS = featureFlagsRaw;
export const BUNDLED_RBAC_POLICIES = rbacPoliciesRaw;
export const BUNDLED_TERMINOLOGY_PACK = terminologyPackRaw;
export const BUNDLED_FORM_MANIFEST = formManifestRaw as unknown as {
  version: string;
  columns: string[];
  forms: FormManifestEntry[];
};
export const BUNDLED_DEPLOYMENT_PROFILES = deploymentProfilesRaw as unknown as {
  version: string;
  activeProfileId: string;
  profiles: DeploymentProfileSpec[];
};
export const BUNDLED_GEO_NODES: GeoHierarchyNode[] = (
  bdGeoHierarchyRaw as unknown as { nodes: GeoHierarchyNode[] }
).nodes;

const formModules = import.meta.glob('../../../config/forms/*.json', {
  eager: true,
  import: 'default',
}) as Record<string, unknown>;

const formsByFile = new Map<string, ZarishFormSchema>();
for (const [modulePath, mod] of Object.entries(formModules)) {
  const filename = modulePath.split('/').pop() ?? '';
  if (filename === 'manifest.json') {
    continue;
  }
  const candidate = mod as Partial<ZarishFormSchema>;
  if (candidate && candidate['x-zh-form']?.formId && candidate.properties) {
    formsByFile.set(filename, candidate as ZarishFormSchema);
  }
}

export const BUNDLED_FORMS: ZarishFormSchema[] = BUNDLED_FORM_MANIFEST.forms
  .map((entry) => formsByFile.get(entry.file))
  .filter((schema): schema is ZarishFormSchema => schema !== undefined);

export function getBundledFormById(formId: string): ZarishFormSchema | undefined {
  return BUNDLED_FORMS.find((s) => s['x-zh-form'].formId === formId);
}

/**
 * Resolves the latest published JSON Form Schema from local encrypted `zarish.db`,
 * falling back cleanly to the bundled `config/forms/*.json` schema when offline.
 */
export async function resolveLiveFormSchema(
  apiClient: ZarishApiClient,
  formId: string,
): Promise<ZarishFormSchema | undefined> {
  try {
    const remote = await apiClient.listFormSchemas();
    for (const rec of remote) {
      if (rec.form_id === formId) {
        const parsed = JSON.parse(rec.schema_json) as ZarishFormSchema;
        if (parsed['x-zh-form']?.formId && parsed.properties) {
          return parsed;
        }
      }
    }
  } catch {
    // Offline fallback uses bundled schema
  }
  return getBundledFormById(formId);
}

interface SeedHierarchyFile {
  organization: OrganizationNode;
  countryMissions: Array<
    CountryMissionNode & {
      projectOffices: Array<
        ProjectOfficeNode & {
          departments: Array<
            DepartmentNode & {
              sites: SiteNode[];
            }
          >;
        }
      >;
    }
  >;
}

export function buildBundledHierarchyTree(): HierarchyTree {
  const seed = hierarchySeedRaw as unknown as SeedHierarchyFile;
  const organizations: OrganizationNode[] = [seed.organization];
  const countryMissions: CountryMissionNode[] = [];
  const projectOffices: ProjectOfficeNode[] = [];
  const departments: DepartmentNode[] = [];
  const sites: SiteNode[] = [];

  for (const country of seed.countryMissions) {
    countryMissions.push({
      uid: country.uid,
      organizationUid: country.organizationUid,
      isoCountryCode: country.isoCountryCode,
      name: country.name,
      currency: country.currency,
      timezone: country.timezone,
      fhirHubEndpoint: country.fhirHubEndpoint,
      status: country.status,
      ...(country.supportedLocales ? { supportedLocales: country.supportedLocales } : {}),
    });

    for (const proj of country.projectOffices) {
      projectOffices.push({
        uid: proj.uid,
        countryUid: proj.countryUid,
        name: proj.name,
        grantCode: proj.grantCode,
        startDate: proj.startDate,
        endDate: proj.endDate,
        status: proj.status,
      });

      for (const dept of proj.departments) {
        departments.push({
          uid: dept.uid,
          projectUid: dept.projectUid,
          code: dept.code,
          name: dept.name,
        });

        for (const site of dept.sites) {
          sites.push(site);
        }
      }
    }
  }

  return {
    organizations,
    countryMissions,
    projectOffices,
    departments,
    sites,
  };
}

export function resolveContextFromSite(
  tree: HierarchyTree,
  preferredSiteUid?: string,
): ActiveHierarchyContext {
  const site =
    (preferredSiteUid
      ? tree.sites.find((s) => s.uid === preferredSiteUid)
      : undefined) ??
    tree.sites.find((s) => s.uid === 'ZH-BD-SITE-000104') ??
    tree.sites[0] ??
    null;

  const department =
    (site ? tree.departments.find((d) => d.uid === site.departmentUid) : undefined) ??
    tree.departments[0] ??
    null;

  const project =
    (department ? tree.projectOffices.find((p) => p.uid === department.projectUid) : undefined) ??
    tree.projectOffices[0] ??
    null;

  const country =
    (project ? tree.countryMissions.find((c) => c.uid === project.countryUid) : undefined) ??
    tree.countryMissions[0] ??
    null;

  const organization =
    (country ? tree.organizations.find((o) => o.uid === country.organizationUid) : undefined) ??
    tree.organizations[0] ??
    null;

  return { organization, country, project, department, site };
}

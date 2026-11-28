import hierarchySeedRaw from '../../../config/hierarchy.seed.json';
import importmapRaw from '../../../config/importmap.json';
import clinicalTriageRaw from '../../../config/forms/clinical-triage.json';
import vitalsCaptureRaw from '../../../config/forms/vitals-capture.json';
import householdAssessmentRaw from '../../../config/forms/household-assessment.json';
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

export const BUNDLED_IMPORTMAP: ImportMapManifest = importmapRaw as unknown as ImportMapManifest;

export const BUNDLED_FORMS: ZarishFormSchema[] = [
  clinicalTriageRaw as unknown as ZarishFormSchema,
  vitalsCaptureRaw as unknown as ZarishFormSchema,
  householdAssessmentRaw as unknown as ZarishFormSchema,
];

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

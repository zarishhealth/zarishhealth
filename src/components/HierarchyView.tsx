import { useMemo, useState } from 'react';
import { Building2, Globe2, MapPin, Search } from 'lucide-react';
import {
  BUNDLED_DEPLOYMENT_PROFILES,
  BUNDLED_GEO_NODES,
  type GeoHierarchyNode,
} from '@shell/config-data';
import type { HierarchyTree } from '@shell/types';

interface HierarchyViewProps {
  tree: HierarchyTree;
  activeProfileId: string;
  onSelectProfile: (profileId: string) => void;
  activeSiteUid: string;
  onSelectSite: (siteUid: string) => void;
}

type GeoFilter = 'ALL' | 'ADMIN' | 'CAMP' | 'BLOCK' | 'SUB_BLOCK';

const LEVEL_LABELS: Record<string, string> = {
  ADMIN_0: 'Admin 0 · Country',
  ADMIN_1: 'Admin 1 · Division',
  ADMIN_2: 'Admin 2 · District',
  ADMIN_3: 'Admin 3 · Upazila',
  ADMIN_4: 'Admin 4 · Union',
  ADMIN_5: 'Admin 5 · Ward',
  CAMP: 'Camp (= Org Site)',
  BLOCK: 'Camp Block',
  SUB_BLOCK: 'Sub-Block',
};

function matchesGeoFilter(node: GeoHierarchyNode, filter: GeoFilter): boolean {
  if (filter === 'ALL') return true;
  if (filter === 'ADMIN') return node.level_id.startsWith('ADMIN_');
  return node.level_id === filter;
}

export function HierarchyView({
  tree,
  activeProfileId,
  onSelectProfile,
  activeSiteUid,
  onSelectSite,
}: HierarchyViewProps) {
  const [geoFilter, setGeoFilter] = useState<GeoFilter>('ALL');
  const [query, setQuery] = useState('');

  const filteredGeoNodes = useMemo(() => {
    const q = query.trim().toLowerCase();
    return BUNDLED_GEO_NODES.filter((node) => {
      if (!matchesGeoFilter(node, geoFilter)) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        node.name.toLowerCase().includes(q) ||
        node.description.toLowerCase().includes(q) ||
        node.path.toLowerCase().includes(q) ||
        (node.mapping?.toLowerCase().includes(q) ?? false) ||
        (node.reference?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [geoFilter, query]);

  const campCount = useMemo(
    () => BUNDLED_GEO_NODES.filter((n) => n.level_id === 'CAMP').length,
    [],
  );
  const blockCount = useMemo(
    () => BUNDLED_GEO_NODES.filter((n) => n.level_id === 'BLOCK').length,
    [],
  );
  const subBlockCount = useMemo(
    () => BUNDLED_GEO_NODES.filter((n) => n.level_id === 'SUB_BLOCK').length,
    [],
  );

  return (
    <div className="space-y-8">
      {/* Deployment Profiles */}
      <section aria-labelledby="profiles-heading">
        <div className="flex flex-wrap items-baseline justify-between gap-2 mb-4">
          <div>
            <h1
              id="profiles-heading"
              className="text-xl font-bold tracking-[-0.015em] text-[#02091C] dark:text-[#F8FAFC]"
            >
              Configurable Deployment Hierarchy
            </h1>
            <p className="text-sm text-[#475569] dark:text-[#CBD5E1] mt-1">
              Scale seamlessly from a single health post to a full country mission with Admin 0–5 and Rohingya Camp sub-hierarchies.
            </p>
          </div>
          <p className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
            {BUNDLED_DEPLOYMENT_PROFILES.profiles.length} Profiles · {BUNDLED_GEO_NODES.length} Geo Nodes · {campCount} Camps = Sites
          </p>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {BUNDLED_DEPLOYMENT_PROFILES.profiles.map((profile) => {
            const isSelected = profile.profileId === activeProfileId;
            return (
              <button
                key={profile.profileId}
                type="button"
                onClick={() => onSelectProfile(profile.profileId)}
                className={`text-left rounded-[10px] border p-5 transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] focus-visible:outline-offset-2 ${
                  isSelected
                    ? 'border-[#017CF5] dark:border-[#3D97F7] bg-[#FFFFFF] dark:bg-[#0A1A34]'
                    : 'border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] hover:border-[#94A3B8] dark:hover:border-[#325486]'
                }`}
              >
                <div className="flex items-start justify-between gap-3">
                  <div>
                    <div className="text-xs font-mono-tabular text-[#0163C4] dark:text-[#3D97F7] font-semibold uppercase tracking-wide">
                      {profile.scaleMode}
                    </div>
                    <h2 className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC] mt-1">
                      {profile.organizationName}
                    </h2>
                  </div>
                  {isSelected && (
                    <span className="shrink-0 rounded bg-[#10B981] px-2 py-0.5 text-xs font-semibold text-[#02091C]">
                      Active
                    </span>
                  )}
                </div>
                <p className="text-sm text-[#475569] dark:text-[#CBD5E1] mt-2 leading-relaxed">
                  {profile.description}
                </p>
                <div className="mt-4 pt-3 border-t border-[#E2E8F0] dark:border-[#1E3A63] flex flex-wrap gap-x-4 gap-y-1 text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                  <span>Country: {profile.countryIso}</span>
                  <span>Admin Depth: 0–{profile.geoAdminDepth}</span>
                  <span>Camp = Site: {profile.enableCampSubhierarchy ? 'Enabled' : 'Disabled'}</span>
                  <span>Default: {profile.defaultSiteUid}</span>
                </div>
              </button>
            );
          })}
        </div>
      </section>

      {/* 5-Tier Organizational Tree */}
      <section
        aria-labelledby="org-tree-heading"
        className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] p-5"
      >
        <div className="flex items-center gap-2 mb-4">
          <Building2 className="w-4 h-4 text-[#017CF5] dark:text-[#3D97F7]" aria-hidden="true" />
          <h2
            id="org-tree-heading"
            className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC]"
          >
            5-Tier Organizational Context
          </h2>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-5 gap-3 text-sm">
          <div className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-[#64748B] dark:text-[#94A3B8]">
              1 · Organization
            </div>
            {tree.organizations.map((o) => (
              <div key={o.uid} className="mt-2">
                <div className="font-semibold text-[#02091C] dark:text-[#F8FAFC]">{o.name}</div>
                <div className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8] mt-0.5">
                  {o.uid}
                </div>
              </div>
            ))}
          </div>

          <div className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-[#64748B] dark:text-[#94A3B8]">
              2 · Country Mission
            </div>
            {tree.countryMissions.map((c) => (
              <div key={c.uid} className="mt-2">
                <div className="font-semibold text-[#02091C] dark:text-[#F8FAFC]">{c.name}</div>
                <div className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8] mt-0.5">
                  {c.uid} · {c.currency} · {c.timezone}
                </div>
              </div>
            ))}
          </div>

          <div className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-[#64748B] dark:text-[#94A3B8]">
              3 · Project Office
            </div>
            {tree.projectOffices.map((p) => (
              <div key={p.uid} className="mt-2">
                <div className="font-semibold text-[#02091C] dark:text-[#F8FAFC]">{p.name}</div>
                <div className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8] mt-0.5">
                  {p.uid} · {p.grantCode}
                </div>
              </div>
            ))}
          </div>

          <div className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-[#64748B] dark:text-[#94A3B8]">
              4 · Departments ({tree.departments.length})
            </div>
            <ul className="mt-2 space-y-1.5">
              {tree.departments.map((d) => (
                <li key={d.uid}>
                  <div className="font-medium text-[#02091C] dark:text-[#F8FAFC]">{d.name}</div>
                  <div className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                    {d.code} · {d.uid}
                  </div>
                </li>
              ))}
            </ul>
          </div>

          <div className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3.5">
            <div className="text-[11px] font-semibold uppercase tracking-wide text-[#64748B] dark:text-[#94A3B8]">
              5 · Sites / Camps ({tree.sites.length})
            </div>
            <ul className="mt-2 space-y-1.5">
              {tree.sites.map((site) => {
                const selected = site.uid === activeSiteUid;
                return (
                  <li key={site.uid}>
                    <button
                      type="button"
                      onClick={() => onSelectSite(site.uid)}
                      className={`w-full text-left rounded px-2 py-1.5 transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] ${
                        selected
                          ? 'bg-[#017CF5] text-white dark:bg-[#3D97F7] dark:text-[#02091C]'
                          : 'hover:bg-[#E2E8F0]/70 dark:hover:bg-[#112447] text-[#02091C] dark:text-[#F8FAFC]'
                      }`}
                    >
                      <div className="text-xs font-semibold truncate">{site.name}</div>
                      <div
                        className={`text-[11px] font-mono-tabular ${
                          selected
                            ? 'text-white/90 dark:text-[#02091C]/80'
                            : 'text-[#64748B] dark:text-[#94A3B8]'
                        }`}
                      >
                        {site.uid}
                      </div>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        </div>
      </section>

      {/* Geographic Hierarchy Table (Admin 0-5 + Camp -> Block -> Sub-Block) */}
      <section
        aria-labelledby="geo-table-heading"
        className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] overflow-hidden"
      >
        <div className="p-5 border-b border-[#E2E8F0] dark:border-[#1E3A63] flex flex-col lg:flex-row lg:items-center justify-between gap-4">
          <div>
            <div className="flex items-center gap-2">
              <Globe2 className="w-4 h-4 text-[#017CF5] dark:text-[#3D97F7]" aria-hidden="true" />
              <h2
                id="geo-table-heading"
                className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC]"
              >
                Bangladesh Admin 0–5 &amp; Rohingya Camp Sub-Hierarchy
              </h2>
            </div>
            <p className="text-xs text-[#64748B] dark:text-[#94A3B8] mt-1 font-mono-tabular">
              {campCount} Camps · {blockCount} Blocks · {subBlockCount} Sub-Blocks · 10-column schema (Camp level = Organization Site)
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search
                className="w-4 h-4 text-[#64748B] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
                aria-hidden="true"
              />
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search camp, block, path, UID..."
                aria-label="Search geographic hierarchy"
                className="h-9 pl-9 pr-3 text-sm rounded-md border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] placeholder:text-[#64748B] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
              />
            </div>

            <div className="flex flex-wrap gap-1" role="group" aria-label="Filter geographic level">
              {(
                [
                  ['ALL', 'All'],
                  ['ADMIN', 'Admin 0–5'],
                  ['CAMP', 'Camp (Site)'],
                  ['BLOCK', 'Block'],
                  ['SUB_BLOCK', 'Sub-Block'],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setGeoFilter(id)}
                  className={`h-9 px-3 rounded-md text-xs font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] ${
                    geoFilter === id
                      ? 'bg-[#017CF5] text-white dark:bg-[#3D97F7] dark:text-[#02091C]'
                      : 'border border-[#DCE3EC] dark:border-[#1E3A63] text-[#475569] dark:text-[#CBD5E1] hover:bg-[#F5F7FA] dark:hover:bg-[#112447]'
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-sm">
            <thead>
              <tr className="border-b border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-xs font-semibold uppercase tracking-wide text-[#475569] dark:text-[#94A3B8]">
                <th className="py-3 px-4">Level</th>
                <th className="py-3 px-4">Location Name</th>
                <th className="py-3 px-4">Canonical Path</th>
                <th className="py-3 px-4">Site / P-Code Mapping</th>
                <th className="py-3 px-4">Reference</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#E2E8F0] dark:divide-[#1E3A63]">
              {filteredGeoNodes.map((node) => {
                const isCampSite = node.level_id === 'CAMP';
                return (
                  <tr
                    key={node.uuid}
                    className="hover:bg-[#F5F7FA]/80 dark:hover:bg-[#112447]/60 transition-colors"
                  >
                    <td className="py-3 px-4 whitespace-nowrap">
                      <span
                        className={`inline-flex items-center gap-1.5 text-xs font-semibold ${
                          isCampSite
                            ? 'text-[#0163C4] dark:text-[#3D97F7]'
                            : 'text-[#475569] dark:text-[#CBD5E1]'
                        }`}
                      >
                        {isCampSite && <MapPin className="w-3.5 h-3.5" aria-hidden="true" />}
                        {LEVEL_LABELS[node.level_id] ?? node.level_id}
                      </span>
                    </td>
                    <td className="py-3 px-4">
                      <div className="font-medium text-[#02091C] dark:text-[#F8FAFC]">
                        {node.name}
                      </div>
                      <div className="text-xs text-[#64748B] dark:text-[#94A3B8]">
                        {node.description}
                      </div>
                    </td>
                    <td className="py-3 px-4 font-mono-tabular text-xs text-[#475569] dark:text-[#CBD5E1]">
                      {node.path}
                    </td>
                    <td className="py-3 px-4 font-mono-tabular text-xs">
                      {node.mapping ? (
                        <span
                          className={
                            node.mapping.startsWith('ZH-BD-SITE-')
                              ? 'rounded bg-[#10B981] px-2 py-0.5 font-semibold text-[#02091C]'
                              : 'text-[#02091C] dark:text-[#F8FAFC]'
                          }
                        >
                          {node.mapping}
                        </span>
                      ) : (
                        <span className="text-[#94A3B8]">—</span>
                      )}
                    </td>
                    <td className="py-3 px-4 text-xs text-[#64748B] dark:text-[#94A3B8]">
                      {node.reference ?? '—'}
                    </td>
                  </tr>
                );
              })}
              {filteredGeoNodes.length === 0 && (
                <tr>
                  <td colSpan={5} className="py-10 px-4 text-center text-sm text-[#64748B]">
                    No geographic nodes match “{query}”.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}

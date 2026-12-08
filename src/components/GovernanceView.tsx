import { useMemo, useState } from 'react';
import { Lock, ShieldCheck } from 'lucide-react';
import { BUNDLED_RBAC_POLICIES } from '@shell/config-data';

interface RbacPolicy {
  role: string;
  domain: string;
  resource: string;
  action: string;
  scopeTier: string;
  effect: 'ALLOW' | 'DENY';
}

const RBAC_DATA = BUNDLED_RBAC_POLICIES as unknown as {
  roles: string[];
  policies: RbacPolicy[];
};

const SECURITY_CONTROLS = [
  {
    title: 'SQLCipher AES-256-CBC at Rest',
    detail:
      'All clinical PHI, laboratory results, pharmacy ledgers, and humanitarian records are encrypted inside local SQLite WAL (`zarish.db`) with Argon2id key derivation.',
  },
  {
    title: 'Zero-PHI OPFS Isolation',
    detail:
      'Browser OPFS stores non-PHI terminology caches only; patient & beneficiary indexes stay volatile in RAM and clear automatically on logout or idle lock.',
  },
  {
    title: 'Offline Lockout & Fail-Closed Auth',
    detail:
      '5 failed login attempts trigger a 15-minute brute-force lockout; server startup fails closed if session secrets are weak or missing in release builds.',
  },
  {
    title: 'SHA-256 Hash-Chained Audit Ledger',
    detail:
      'Every clinical read/write, dispense, and RBAC policy evaluation appends an immutable tamper-evident hash chain entry.',
  },
];

const BRAND_SWATCHES = [
  { name: 'Zarish Blue (Primary)', hex: '#017CF5', text: '#FFFFFF', usage: 'Brand marks, primary actions, focus rings' },
  { name: 'Zarish Blue Hover (AA 5.6:1)', hex: '#0163C4', text: '#FFFFFF', usage: 'Interactive hover & AA text links on white' },
  { name: 'Zarish Blue Active (AAA 9.1:1)', hex: '#014A93', text: '#FFFFFF', usage: 'Pressed states & high-contrast emphasis' },
  { name: 'Dark Mode Blue (AAA 7.4:1)', hex: '#3D97F7', text: '#02091C', usage: 'Primary links & controls on Deep Navy' },
  { name: 'Vital Green (Accent ≤10%)', hex: '#10B981', text: '#02091C', usage: 'Positive clinical states (Navy text only)' },
  { name: 'Care Teal (Secondary)', hex: '#06B6D4', text: '#02091C', usage: 'Clinical tags, terminology, info indicators' },
  { name: 'Deep Navy (Ink / Dark Canvas)', hex: '#02091C', text: '#F8FAFC', usage: 'Primary light ink & night-shift background' },
  { name: 'Cloud Canvas', hex: '#F5F7FA', text: '#02091C', usage: 'Daylight-readable primary application canvas' },
];

export function GovernanceView() {
  const [selectedRole, setSelectedRole] = useState<string>('ALL');
  const [selectedDomain, setSelectedDomain] = useState<string>('ALL');

  const filteredPolicies = useMemo(() => {
    return RBAC_DATA.policies.filter((p) => {
      if (selectedRole !== 'ALL' && p.role !== selectedRole) return false;
      if (selectedDomain !== 'ALL' && p.domain !== selectedDomain) return false;
      return true;
    });
  }, [selectedRole, selectedDomain]);

  return (
    <div className="space-y-8">
      <div>
        <h1 className="text-xl font-bold tracking-[-0.015em] text-[#02091C] dark:text-[#F8FAFC]">
          RBAC Governance, Security &amp; Brand System
        </h1>
        <p className="text-sm text-[#475569] dark:text-[#CBD5E1] mt-1">
          Deny-overrides role policies across all 4 bounded domains, offline clinical security controls, and official ZarishHealth color tokens.
        </p>
      </div>

      {/* Security Controls Grid */}
      <section aria-labelledby="security-controls-heading">
        <div className="flex items-center gap-2 mb-3">
          <Lock className="w-4 h-4 text-[#017CF5] dark:text-[#3D97F7]" aria-hidden="true" />
          <h2
            id="security-controls-heading"
            className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC]"
          >
            Hardened Offline-First Security Controls
          </h2>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {SECURITY_CONTROLS.map((ctrl) => (
            <div
              key={ctrl.title}
              className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] p-4"
            >
              <h3 className="text-sm font-semibold text-[#02091C] dark:text-[#F8FAFC]">
                {ctrl.title}
              </h3>
              <p className="text-sm text-[#475569] dark:text-[#CBD5E1] mt-1.5 leading-relaxed">
                {ctrl.detail}
              </p>
            </div>
          ))}
        </div>
      </section>

      {/* RBAC Matrix */}
      <section
        aria-labelledby="rbac-heading"
        className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] overflow-hidden"
      >
        <div className="p-5 border-b border-[#E2E8F0] dark:border-[#1E3A63] flex flex-col lg:flex-row lg:items-center justify-between gap-4">
          <div>
            <div className="flex items-center gap-2">
              <ShieldCheck className="w-4 h-4 text-[#017CF5] dark:text-[#3D97F7]" aria-hidden="true" />
              <h2
                id="rbac-heading"
                className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC]"
              >
                11-Role RBAC / ABAC Policy Matrix
              </h2>
            </div>
            <p className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8] mt-1">
              {RBAC_DATA.roles.length} Roles · {RBAC_DATA.policies.length} Seeded Policies · Explicit DENY Overrides ALLOW
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <select
              value={selectedRole}
              onChange={(e) => setSelectedRole(e.target.value)}
              aria-label="Filter by role"
              className="h-9 px-3 text-sm rounded-md border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
            >
              <option value="ALL">All 11 Roles</option>
              {RBAC_DATA.roles.map((role) => (
                <option key={role} value={role}>
                  {role}
                </option>
              ))}
            </select>

            <select
              value={selectedDomain}
              onChange={(e) => setSelectedDomain(e.target.value)}
              aria-label="Filter by domain"
              className="h-9 px-3 text-sm rounded-md border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
            >
              <option value="ALL">All Domains</option>
              <option value="PLATFORM">PLATFORM</option>
              <option value="EHR">EHR</option>
              <option value="ERP">ERP</option>
              <option value="NGO">NGO</option>
              <option value="*">Wildcard (*)</option>
            </select>
          </div>
        </div>

        <div className="overflow-x-auto max-h-[380px]">
          <table className="w-full text-left border-collapse text-sm">
            <thead className="sticky top-0 bg-[#F5F7FA] dark:bg-[#02091C] border-b border-[#E2E8F0] dark:border-[#1E3A63]">
              <tr className="text-xs font-semibold uppercase tracking-wide text-[#475569] dark:text-[#94A3B8]">
                <th className="py-2.5 px-4">Role</th>
                <th className="py-2.5 px-4">Domain</th>
                <th className="py-2.5 px-4">Resource</th>
                <th className="py-2.5 px-4">Action</th>
                <th className="py-2.5 px-4">Scope Tier</th>
                <th className="py-2.5 px-4">Effect</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#E2E8F0] dark:divide-[#1E3A63]">
              {filteredPolicies.map((p, idx) => (
                <tr
                  key={`${p.role}-${p.domain}-${p.resource}-${p.action}-${idx}`}
                  className="hover:bg-[#F5F7FA]/80 dark:hover:bg-[#112447]/60"
                >
                  <td className="py-2.5 px-4 font-mono-tabular font-semibold text-xs text-[#02091C] dark:text-[#F8FAFC]">
                    {p.role}
                  </td>
                  <td className="py-2.5 px-4 font-mono-tabular text-xs text-[#475569] dark:text-[#CBD5E1]">
                    {p.domain}
                  </td>
                  <td className="py-2.5 px-4 font-mono-tabular text-xs text-[#02091C] dark:text-[#F8FAFC]">
                    {p.resource}
                  </td>
                  <td className="py-2.5 px-4 font-mono-tabular text-xs text-[#475569] dark:text-[#CBD5E1]">
                    {p.action}
                  </td>
                  <td className="py-2.5 px-4 font-mono-tabular text-xs text-[#64748B] dark:text-[#94A3B8]">
                    {p.scopeTier}
                  </td>
                  <td className="py-2.5 px-4">
                    {p.effect === 'ALLOW' ? (
                      <span className="inline-block rounded bg-[#10B981] px-2 py-0.5 text-xs font-semibold font-mono-tabular text-[#02091C]">
                        ALLOW
                      </span>
                    ) : (
                      <span className="inline-block rounded bg-[#FEE2E2] dark:bg-[#7F1D1D] px-2 py-0.5 text-xs font-semibold font-mono-tabular text-[#991B1B] dark:text-[#FECACA]">
                        DENY
                      </span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      {/* Official ZarishHealth Palette Tokens */}
      <section aria-labelledby="brand-palette-heading">
        <h2
          id="brand-palette-heading"
          className="text-base font-semibold text-[#02091C] dark:text-[#F8FAFC] mb-3"
        >
          Official ZarishHealth Color Tokens (WCAG AA / AAA)
        </h2>
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
          {BRAND_SWATCHES.map((swatch) => (
            <div
              key={swatch.hex}
              className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] overflow-hidden"
            >
              <div
                className="h-14 px-3.5 flex items-end justify-between pb-2 font-mono-tabular text-xs font-semibold"
                style={{ backgroundColor: swatch.hex, color: swatch.text }}
              >
                <span>{swatch.hex}</span>
              </div>
              <div className="p-3">
                <div className="text-xs font-semibold text-[#02091C] dark:text-[#F8FAFC]">
                  {swatch.name}
                </div>
                <div className="text-xs text-[#64748B] dark:text-[#94A3B8] mt-0.5">
                  {swatch.usage}
                </div>
              </div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}

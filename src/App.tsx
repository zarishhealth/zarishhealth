import { useEffect, useMemo, useState } from 'react';
import { CheckCircle2, FileText, Moon, Search, Sun } from 'lucide-react';
import type { LocaleCode } from '@db-wasm/types';
import {
  BUNDLED_DEPLOYMENT_PROFILES,
  BUNDLED_FORMS,
  BUNDLED_FORM_MANIFEST,
  buildBundledHierarchyTree,
} from '@shell/config-data';
import type { ZarishFormSchema } from '@shell/form-renderer';
import { GovernanceView } from './components/GovernanceView';
import { HierarchyView } from './components/HierarchyView';
import { LiveFormHost, type PreviewFormSubmission } from './components/LiveFormHost';
import { TerminologyView } from './components/TerminologyView';
import { ZarishBrandMark } from './components/ZarishBrandMark';

type WorkspaceTab = 'forms' | 'hierarchy' | 'terminology' | 'governance';
type DomainGroup = 'EHR' | 'ERP' | 'NGO';

const DOMAIN_LABELS: Record<DomainGroup, { en: string; bn: string }> = {
  EHR: { en: 'Clinical EHR', bn: 'ক্লিনিক্যাল ইএইচআর' },
  ERP: { en: 'Humanitarian ERP', bn: 'হিউম্যানিটারিয়ান ইআরপি' },
  NGO: { en: 'NGO & MEAL', bn: 'এনজিও এবং এমইএএল' },
};

export default function App() {
  const [activeTab, setActiveTab] = useState<WorkspaceTab>('forms');
  const [locale, setLocale] = useState<LocaleCode>('en');
  const [darkMode, setDarkMode] = useState(false);

  const hierarchyTree = useMemo(() => buildBundledHierarchyTree(), []);
  const [activeProfileId, setActiveProfileId] = useState(
    BUNDLED_DEPLOYMENT_PROFILES.activeProfileId || 'cpi-bangladesh-mission',
  );
  const [activeSiteUid, setActiveSiteUid] = useState(
    hierarchyTree.sites.find((s) => s.uid === 'ZH-BD-SITE-000104')?.uid ??
      hierarchyTree.sites[0]?.uid ??
      'ZH-BD-SITE-000104',
  );

  const [formSearch, setFormSearch] = useState('');
  const [selectedFormId, setSelectedFormId] = useState<string>(
    BUNDLED_FORMS[0]?.['x-zh-form'].formId ?? '',
  );
  const [submissions, setSubmissions] = useState<PreviewFormSubmission[]>([]);
  const [latestToast, setLatestToast] = useState<PreviewFormSubmission | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    if (darkMode) {
      root.classList.add('dark');
      root.setAttribute('data-theme', 'dark');
    } else {
      root.classList.remove('dark');
      root.removeAttribute('data-theme');
    }
  }, [darkMode]);

  const activeProfile = useMemo(
    () =>
      BUNDLED_DEPLOYMENT_PROFILES.profiles.find((p) => p.profileId === activeProfileId) ??
      BUNDLED_DEPLOYMENT_PROFILES.profiles[0],
    [activeProfileId],
  );

  const activeSite = useMemo(
    () => hierarchyTree.sites.find((s) => s.uid === activeSiteUid) ?? hierarchyTree.sites[0],
    [hierarchyTree.sites, activeSiteUid],
  );

  const groupedForms = useMemo(() => {
    const q = formSearch.trim().toLowerCase();
    const groups: Record<DomainGroup, ZarishFormSchema[]> = {
      EHR: [],
      ERP: [],
      NGO: [],
    };

    for (const schema of BUNDLED_FORMS) {
      const meta = schema['x-zh-form'];
      const domain = (meta.domain?.toUpperCase() as DomainGroup) || 'EHR';
      const titleEn = meta.labels?.en ?? schema.title;
      const titleBn = meta.labels?.bn ?? '';

      if (q) {
        const matches =
          titleEn.toLowerCase().includes(q) ||
          titleBn.toLowerCase().includes(q) ||
          meta.formId.toLowerCase().includes(q) ||
          meta.fhirResourceType.toLowerCase().includes(q) ||
          domain.toLowerCase().includes(q);
        if (!matches) {
          continue;
        }
      }

      if (domain in groups) {
        groups[domain].push(schema);
      } else {
        groups.EHR.push(schema);
      }
    }

    return groups;
  }, [formSearch]);

  const selectedForm = useMemo(
    () =>
      BUNDLED_FORMS.find((f) => f['x-zh-form'].formId === selectedFormId) ?? BUNDLED_FORMS[0],
    [selectedFormId],
  );

  const selectedManifestEntry = useMemo(
    () =>
      BUNDLED_FORM_MANIFEST.forms.find(
        (m) => m.formId === selectedForm?.['x-zh-form'].formId,
      ),
    [selectedForm],
  );

  const handleProfileChange = (profileId: string) => {
    setActiveProfileId(profileId);
    const prof = BUNDLED_DEPLOYMENT_PROFILES.profiles.find((p) => p.profileId === profileId);
    if (prof?.defaultSiteUid) {
      const exists = hierarchyTree.sites.some((s) => s.uid === prof.defaultSiteUid);
      if (exists) {
        setActiveSiteUid(prof.defaultSiteUid);
      }
    }
  };

  const handleFormSubmitted = (submission: PreviewFormSubmission) => {
    setSubmissions((prev) => [submission, ...prev].slice(0, 12));
    setLatestToast(submission);
  };

  return (
    <div className="min-h-screen bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] flex flex-col">
      {/* Top Bar: Strict 3-Zone Contract */}
      <header className="sticky top-0 z-30 h-16 bg-[#FFFFFF] dark:bg-[#0A1A34] border-b border-[#DCE3EC] dark:border-[#1E3A63]">
        <div className="max-w-[1440px] mx-auto h-full px-4 sm:px-6 flex items-center justify-between gap-4">
          {/* Zone 1: Brand Lockup */}
          <a
            href="#workspace"
            onClick={(e) => {
              e.preventDefault();
              setActiveTab('forms');
            }}
            className="inline-flex items-center shrink-0 focus-visible:outline-2 focus-visible:outline-[#017CF5] focus-visible:outline-offset-2 rounded"
          >
            <ZarishBrandMark dark={darkMode} />
          </a>

          {/* Zone 2: Single-Line Navigation */}
          <nav aria-label="Primary workspace navigation" className="hidden md:flex items-center gap-1 h-full">
            {(
              [
                ['forms', locale === 'bn' ? 'ক্লিনিক্যাল ফর্ম' : 'Forms'],
                ['hierarchy', locale === 'bn' ? 'হায়ারার্কি' : 'Hierarchy'],
                ['terminology', locale === 'bn' ? 'টার্মিনোলজি' : 'Terminology'],
                ['governance', locale === 'bn' ? 'গভর্ন্যান্স' : 'Governance'],
              ] as const
            ).map(([tabId, label]) => {
              const active = activeTab === tabId;
              return (
                <button
                  key={tabId}
                  type="button"
                  onClick={() => setActiveTab(tabId)}
                  aria-current={active ? 'page' : undefined}
                  className={`relative h-full px-4 text-sm font-semibold whitespace-nowrap transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] focus-visible:outline-offset-[-2px] ${
                    active
                      ? 'text-[#017CF5] dark:text-[#3D97F7]'
                      : 'text-[#475569] dark:text-[#CBD5E1] hover:text-[#02091C] dark:hover:text-[#F8FAFC]'
                  }`}
                >
                  {label}
                  {active && (
                    <span
                      className="absolute inset-x-3 bottom-0 h-[2px] bg-[#017CF5] dark:bg-[#3D97F7]"
                      aria-hidden="true"
                    />
                  )}
                </button>
              );
            })}
          </nav>

          {/* Zone 3: Primary Locale Action */}
          <button
            type="button"
            onClick={() => setLocale((prev) => (prev === 'en' ? 'bn' : 'en'))}
            className="h-10 min-w-[104px] px-4 rounded-md bg-[#017CF5] hover:bg-[#0163C4] active:bg-[#014A93] dark:bg-[#3D97F7] dark:hover:bg-[#60A9F9] text-white dark:text-[#02091C] text-sm font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] focus-visible:outline-offset-2 whitespace-nowrap"
          >
            {locale === 'en' ? 'বাংলা' : 'English'}
          </button>
        </div>
      </header>

      {/* Mobile Navigation Row */}
      <nav
        aria-label="Mobile workspace navigation"
        className="md:hidden bg-[#FFFFFF] dark:bg-[#0A1A34] border-b border-[#DCE3EC] dark:border-[#1E3A63] px-3 py-2 flex items-center gap-1 overflow-x-auto"
      >
        {(
          [
            ['forms', locale === 'bn' ? 'ফর্ম' : 'Forms'],
            ['hierarchy', locale === 'bn' ? 'হায়ারার্কি' : 'Hierarchy'],
            ['terminology', locale === 'bn' ? 'টার্মিনোলজি' : 'Terminology'],
            ['governance', locale === 'bn' ? 'গভর্ন্যান্স' : 'Governance'],
          ] as const
        ).map(([tabId, label]) => (
          <button
            key={tabId}
            type="button"
            onClick={() => setActiveTab(tabId)}
            className={`h-9 px-3 rounded-md text-xs font-semibold whitespace-nowrap ${
              activeTab === tabId
                ? 'bg-[#017CF5] text-white dark:bg-[#3D97F7] dark:text-[#02091C]'
                : 'text-[#475569] dark:text-[#CBD5E1]'
            }`}
          >
            {label}
          </button>
        ))}
      </nav>

      {/* Operational Context Strip */}
      <div className="bg-[#FFFFFF] dark:bg-[#0A1A34] border-b border-[#DCE3EC] dark:border-[#1E3A63]">
        <div className="max-w-[1440px] mx-auto px-4 sm:px-6 py-2.5 flex flex-wrap items-center justify-between gap-3 text-xs">
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <label className="inline-flex items-center gap-2 text-[#475569] dark:text-[#94A3B8]">
              <span className="font-semibold">Mission:</span>
              <select
                value={activeProfileId}
                onChange={(e) => handleProfileChange(e.target.value)}
                className="h-8 rounded border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] px-2.5 text-xs font-medium text-[#02091C] dark:text-[#F8FAFC] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
              >
                {BUNDLED_DEPLOYMENT_PROFILES.profiles.map((p) => (
                  <option key={p.profileId} value={p.profileId}>
                    {p.organizationName} ({p.countryIso})
                  </option>
                ))}
              </select>
            </label>

            <label className="inline-flex items-center gap-2 text-[#475569] dark:text-[#94A3B8]">
              <span className="font-semibold">Site / Camp:</span>
              <select
                value={activeSiteUid}
                onChange={(e) => setActiveSiteUid(e.target.value)}
                className="h-8 rounded border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] px-2.5 text-xs font-medium font-mono-tabular text-[#02091C] dark:text-[#F8FAFC] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
              >
                {hierarchyTree.sites.map((s) => (
                  <option key={s.uid} value={s.uid}>
                    {s.name} · {s.uid}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="flex items-center gap-4">
            <span className="hidden sm:inline font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
              {BUNDLED_FORMS.length} Schemas · FHIR R5 · ICD-11 · {activeProfile?.scaleMode}
            </span>
            <button
              type="button"
              onClick={() => setDarkMode((prev) => !prev)}
              aria-label={darkMode ? 'Switch to daylight mode' : 'Switch to night navy mode'}
              className="inline-flex items-center gap-1.5 h-8 px-3 rounded border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-xs font-semibold text-[#02091C] dark:text-[#F8FAFC] hover:border-[#017CF5] dark:hover:border-[#3D97F7] transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5]"
            >
              {darkMode ? (
                <>
                  <Sun className="w-3.5 h-3.5 text-[#3D97F7]" aria-hidden="true" />
                  Daylight
                </>
              ) : (
                <>
                  <Moon className="w-3.5 h-3.5 text-[#017CF5]" aria-hidden="true" />
                  Night Shift
                </>
              )}
            </button>
          </div>
        </div>
      </div>

      {/* Main Content */}
      <main id="workspace" className="flex-1 max-w-[1440px] w-full mx-auto px-4 sm:px-6 py-6">
        {activeTab === 'forms' && selectedForm && (
          <div className="grid grid-cols-1 lg:grid-cols-[310px_minmax(0,1fr)] gap-6 items-start">
            {/* Left Directory: All 25 Real JSON Form Schemas */}
            <aside
              aria-label="Clinical and Humanitarian Form Catalog"
              className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] overflow-hidden lg:sticky lg:top-20"
            >
              <div className="p-4 border-b border-[#E2E8F0] dark:border-[#1E3A63]">
                <div className="flex items-baseline justify-between mb-2.5">
                  <h2 className="text-sm font-bold text-[#02091C] dark:text-[#F8FAFC]">
                    {locale === 'bn' ? 'ফর্ম ক্যাটালগ' : 'Form Catalog'}
                  </h2>
                  <span className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                    {BUNDLED_FORMS.length} total
                  </span>
                </div>
                <div className="relative">
                  <Search
                    className="w-4 h-4 text-[#64748B] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
                    aria-hidden="true"
                  />
                  <input
                    type="search"
                    value={formSearch}
                    onChange={(e) => setFormSearch(e.target.value)}
                    placeholder={
                      locale === 'bn' ? 'ফর্ম বা FHIR রিসোর্স খুঁজুন...' : 'Filter 25 forms or FHIR type...'
                    }
                    aria-label="Filter forms"
                    className="w-full h-9 pl-9 pr-3 text-sm rounded-md border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] placeholder:text-[#64748B] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
                  />
                </div>
              </div>

              <div className="max-h-[calc(100vh-240px)] overflow-y-auto divide-y divide-[#E2E8F0] dark:divide-[#1E3A63]">
                {(['EHR', 'ERP', 'NGO'] as const).map((groupKey) => {
                  const list = groupedForms[groupKey];
                  if (list.length === 0) return null;
                  return (
                    <div key={groupKey} className="p-2.5">
                      <div className="px-2 py-1.5 flex items-center justify-between text-[11px] font-bold uppercase tracking-wider text-[#64748B] dark:text-[#94A3B8]">
                        <span>{DOMAIN_LABELS[groupKey][locale]}</span>
                        <span className="font-mono-tabular">{list.length}</span>
                      </div>
                      <ul className="space-y-0.5 mt-0.5">
                        {list.map((schema) => {
                          const meta = schema['x-zh-form'];
                          const isSelected = meta.formId === selectedForm['x-zh-form'].formId;
                          const label = meta.labels?.[locale] ?? schema.title;
                          return (
                            <li key={meta.formId}>
                              <button
                                type="button"
                                onClick={() => {
                                  setSelectedFormId(meta.formId);
                                  setLatestToast(null);
                                }}
                                className={`w-full text-left rounded-md px-2.5 py-2 transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] ${
                                  isSelected
                                    ? 'bg-[#017CF5] text-white dark:bg-[#3D97F7] dark:text-[#02091C]'
                                    : 'text-[#02091C] dark:text-[#F8FAFC] hover:bg-[#F5F7FA] dark:hover:bg-[#112447]'
                                }`}
                              >
                                <div className="text-xs font-semibold leading-snug">{label}</div>
                                <div
                                  className={`text-[11px] font-mono-tabular mt-0.5 truncate ${
                                    isSelected
                                      ? 'text-white/85 dark:text-[#02091C]/80'
                                      : 'text-[#64748B] dark:text-[#94A3B8]'
                                  }`}
                                >
                                  {meta.fhirResourceType} · v{meta.version}
                                </div>
                              </button>
                            </li>
                          );
                        })}
                      </ul>
                    </div>
                  );
                })}
              </div>
            </aside>

            {/* Right Main Canvas: Live Production FormRenderer */}
            <section className="space-y-5 min-w-0">
              {/* Context Metadata Header */}
              <div className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] px-5 py-4 flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                    <span className="font-semibold text-[#0163C4] dark:text-[#3D97F7]">
                      {selectedForm['x-zh-form'].domain}
                    </span>
                    <span>·</span>
                    <span>{selectedForm['x-zh-form'].formId}</span>
                    <span>·</span>
                    <span>FHIR R5 {selectedForm['x-zh-form'].fhirResourceType}</span>
                    {selectedManifestEntry?.targetMfe && (
                      <>
                        <span>·</span>
                        <span>{selectedManifestEntry.targetMfe}</span>
                      </>
                    )}
                  </div>
                  <p className="text-xs text-[#475569] dark:text-[#CBD5E1] mt-1">
                    Active Site: <span className="font-semibold">{activeSite?.name}</span>{' '}
                    <span className="font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                      ({activeSiteUid})
                    </span>
                    {selectedManifestEntry?.reference
                      ? ` · Standard: ${selectedManifestEntry.reference}`
                      : ''}
                  </p>
                </div>
                <div className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                  {Object.keys(selectedForm.properties).length} fields ·{' '}
                  {selectedForm['x-zh-skipLogic']?.length ?? 0} skip rules ·{' '}
                  {selectedForm['x-zh-calculations']?.length ?? 0} calcs
                </div>
              </div>

              {/* Submission Confirmation Banner (Accessible Navy on Vital Green) */}
              {latestToast && (
                <div
                  role="status"
                  className="rounded-[10px] border border-[#10B981] bg-[#ECFDF5] dark:bg-[#064E3B]/40 px-4 py-3 flex flex-wrap items-center justify-between gap-3"
                >
                  <div className="flex items-center gap-2.5 text-sm text-[#02091C] dark:text-[#ECFDF5]">
                    <CheckCircle2 className="w-4 h-4 text-[#059669] dark:text-[#10B981] shrink-0" aria-hidden="true" />
                    <span>
                      Captured <strong className="font-semibold">{latestToast.formTitle}</strong>{' '}
                      <span className="font-mono-tabular text-xs opacity-80">
                        ({latestToast.fhirResourceType} · {latestToast.id})
                      </span>
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => setLatestToast(null)}
                    className="text-xs font-semibold text-[#0163C4] dark:text-[#3D97F7] hover:underline"
                  >
                    Dismiss
                  </button>
                </div>
              )}

              {/* Embedded Real ZarishHealth FormRenderer */}
              <div className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] p-5 sm:p-6">
                <LiveFormHost
                  schema={selectedForm}
                  locale={locale}
                  siteUid={activeSiteUid}
                  onSubmitted={handleFormSubmitted}
                />
              </div>

              {/* Session Captured Payloads Log */}
              {submissions.length > 0 && (
                <section
                  aria-labelledby="session-submissions-heading"
                  className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] p-5"
                >
                  <div className="flex items-center justify-between gap-2 mb-3">
                    <div className="flex items-center gap-2">
                      <FileText className="w-4 h-4 text-[#017CF5] dark:text-[#3D97F7]" aria-hidden="true" />
                      <h3
                        id="session-submissions-heading"
                        className="text-sm font-semibold text-[#02091C] dark:text-[#F8FAFC]"
                      >
                        Captured Preview Records ({submissions.length})
                      </h3>
                    </div>
                    <button
                      type="button"
                      onClick={() => setSubmissions([])}
                      className="text-xs font-semibold text-[#64748B] hover:text-[#02091C] dark:hover:text-[#F8FAFC]"
                    >
                      Clear Session
                    </button>
                  </div>
                  <div className="space-y-3">
                    {submissions.map((sub) => (
                      <details
                        key={sub.id}
                        open={sub.id === submissions[0]?.id}
                        className="rounded-lg border border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] p-3"
                      >
                        <summary className="cursor-pointer list-none flex flex-wrap items-center justify-between gap-2 text-xs">
                          <span className="font-semibold text-[#02091C] dark:text-[#F8FAFC]">
                            {sub.formTitle}
                          </span>
                          <span className="font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
                            {sub.fhirResourceType} · {sub.siteUid} · {sub.id}
                          </span>
                        </summary>
                        <pre className="mt-2.5 p-3 rounded bg-[#FFFFFF] dark:bg-[#0A1A34] border border-[#E2E8F0] dark:border-[#1E3A63] overflow-x-auto text-xs font-mono-tabular text-[#02091C] dark:text-[#CBD5E1]">
                          {JSON.stringify(sub.values, null, 2)}
                        </pre>
                      </details>
                    ))}
                  </div>
                </section>
              )}
            </section>
          </div>
        )}

        {activeTab === 'hierarchy' && (
          <HierarchyView
            tree={hierarchyTree}
            activeProfileId={activeProfileId}
            onSelectProfile={handleProfileChange}
            activeSiteUid={activeSiteUid}
            onSelectSite={setActiveSiteUid}
          />
        )}

        {activeTab === 'terminology' && <TerminologyView locale={locale} />}

        {activeTab === 'governance' && <GovernanceView />}
      </main>
    </div>
  );
}

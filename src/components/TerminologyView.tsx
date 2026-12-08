import { useMemo, useState } from 'react';
import { AlertTriangle, BookOpen, Search } from 'lucide-react';
import type { LocaleCode } from '@db-wasm/types';
import { BUNDLED_TERMINOLOGY_PACK } from '@shell/config-data';

interface TerminologyConcept {
  code: string;
  system: string;
  foundationUri?: string;
  icd10Crosswalk?: string;
  category: string;
  displayEn: string;
  displayBn?: string;
  unitUcum?: string;
  ewarsNotifiable?: boolean;
}

interface TerminologyViewProps {
  locale: LocaleCode;
}

type SystemFilter = 'ALL' | 'ICD11' | 'SNOMED' | 'LOINC' | 'DICOM' | 'EWARS';

const CONCEPTS: TerminologyConcept[] =
  (BUNDLED_TERMINOLOGY_PACK as unknown as { concepts: TerminologyConcept[] }).concepts ?? [];

function getSystemShortLabel(system: string): string {
  if (system.includes('who.int/icd')) return 'WHO ICD-11 MMS';
  if (system.includes('snomed.info')) return 'SNOMED CT GPS';
  if (system.includes('loinc.org')) return 'LOINC';
  if (system.includes('dicom.nema.org')) return 'DICOM';
  if (system.includes('unitsofmeasure')) return 'UCUM';
  return system;
}

export function TerminologyView({ locale }: TerminologyViewProps) {
  const [filter, setFilter] = useState<SystemFilter>('ALL');
  const [query, setQuery] = useState('');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return CONCEPTS.filter((c) => {
      if (filter === 'ICD11' && !c.system.includes('who.int/icd')) return false;
      if (filter === 'SNOMED' && !c.system.includes('snomed.info')) return false;
      if (filter === 'LOINC' && !c.system.includes('loinc.org')) return false;
      if (filter === 'DICOM' && !c.system.includes('dicom.nema.org')) return false;
      if (filter === 'EWARS' && !c.ewarsNotifiable) return false;

      if (!q) return true;
      return (
        c.code.toLowerCase().includes(q) ||
        c.displayEn.toLowerCase().includes(q) ||
        (c.displayBn?.toLowerCase().includes(q) ?? false) ||
        (c.icd10Crosswalk?.toLowerCase().includes(q) ?? false) ||
        c.category.toLowerCase().includes(q)
      );
    });
  }, [filter, query]);

  const ewarsCount = useMemo(() => CONCEPTS.filter((c) => c.ewarsNotifiable).length, []);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <div>
          <h1 className="text-xl font-bold tracking-[-0.015em] text-[#02091C] dark:text-[#F8FAFC]">
            Clinical &amp; Diagnostic Terminology Pack
          </h1>
          <p className="text-sm text-[#475569] dark:text-[#CBD5E1] mt-1">
            Offline-cached WHO ICD-11 MMS with ICD-10 crosswalks, SNOMED CT GPS, LOINC/UCUM vitals &amp; labs, and DICOM imaging modalities.
          </p>
        </div>
        <p className="text-xs font-mono-tabular text-[#64748B] dark:text-[#94A3B8]">
          {CONCEPTS.length} Concepts · {ewarsCount} EWARS Notifiable · FHIR R5 Bound
        </p>
      </div>

      <section className="rounded-[10px] border border-[#DCE3EC] dark:border-[#1E3A63] bg-[#FFFFFF] dark:bg-[#0A1A34] overflow-hidden">
        <div className="p-4 border-b border-[#E2E8F0] dark:border-[#1E3A63] flex flex-col md:flex-row md:items-center justify-between gap-3">
          <div className="relative flex-1 max-w-md">
            <Search
              className="w-4 h-4 text-[#64748B] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
              aria-hidden="true"
            />
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={
                locale === 'bn'
                  ? 'ICD-11 কোড, রোগের নাম বা LOINC খুঁজুন...'
                  : 'Search ICD-11 code, diagnosis, ICD-10 crosswalk, LOINC...'
              }
              aria-label="Search clinical terminology"
              className="w-full h-10 pl-9 pr-3 text-sm rounded-md border border-[#CBD5E1] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-[#02091C] dark:text-[#F8FAFC] placeholder:text-[#64748B] focus-visible:outline-2 focus-visible:outline-[#017CF5]"
            />
          </div>

          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Filter code system">
            {(
              [
                ['ALL', `All (${CONCEPTS.length})`],
                ['ICD11', 'ICD-11'],
                ['EWARS', `EWARS (${ewarsCount})`],
                ['SNOMED', 'SNOMED CT'],
                ['LOINC', 'LOINC'],
                ['DICOM', 'DICOM'],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => setFilter(id)}
                className={`h-9 px-3 rounded-md text-xs font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-[#017CF5] ${
                  filter === id
                    ? 'bg-[#017CF5] text-white dark:bg-[#3D97F7] dark:text-[#02091C]'
                    : 'border border-[#DCE3EC] dark:border-[#1E3A63] text-[#475569] dark:text-[#CBD5E1] hover:bg-[#F5F7FA] dark:hover:bg-[#112447]'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-sm">
            <thead>
              <tr className="border-b border-[#E2E8F0] dark:border-[#1E3A63] bg-[#F5F7FA] dark:bg-[#02091C] text-xs font-semibold uppercase tracking-wide text-[#475569] dark:text-[#94A3B8]">
                <th className="py-3 px-4">Code</th>
                <th className="py-3 px-4">System</th>
                <th className="py-3 px-4">Clinical Display (EN / বাংলা)</th>
                <th className="py-3 px-4">ICD-10 / Unit</th>
                <th className="py-3 px-4">Surveillance</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#E2E8F0] dark:divide-[#1E3A63]">
              {filtered.map((concept) => (
                <tr
                  key={`${concept.system}-${concept.code}`}
                  className="hover:bg-[#F5F7FA]/80 dark:hover:bg-[#112447]/60 transition-colors"
                >
                  <td className="py-3 px-4 font-mono-tabular font-semibold text-[#0163C4] dark:text-[#3D97F7] whitespace-nowrap">
                    {concept.code}
                  </td>
                  <td className="py-3 px-4 whitespace-nowrap text-xs font-medium text-[#475569] dark:text-[#CBD5E1]">
                    <span className="inline-flex items-center gap-1.5">
                      <BookOpen className="w-3.5 h-3.5 text-[#06B6D4]" aria-hidden="true" />
                      {getSystemShortLabel(concept.system)}
                    </span>
                  </td>
                  <td className="py-3 px-4">
                    <div className="font-medium text-[#02091C] dark:text-[#F8FAFC]">
                      {locale === 'bn' && concept.displayBn ? concept.displayBn : concept.displayEn}
                    </div>
                    {concept.displayBn && (
                      <div className="text-xs text-[#64748B] dark:text-[#94A3B8] mt-0.5">
                        {locale === 'bn' ? concept.displayEn : concept.displayBn}
                      </div>
                    )}
                  </td>
                  <td className="py-3 px-4 font-mono-tabular text-xs text-[#475569] dark:text-[#CBD5E1] whitespace-nowrap">
                    {concept.icd10Crosswalk
                      ? `ICD-10 ${concept.icd10Crosswalk}`
                      : concept.unitUcum
                        ? `UCUM ${concept.unitUcum}`
                        : concept.category}
                  </td>
                  <td className="py-3 px-4 whitespace-nowrap">
                    {concept.ewarsNotifiable ? (
                      <span className="inline-flex items-center gap-1 rounded bg-[#FEF3C7] dark:bg-[#451A03] border border-[#F59E0B]/40 px-2 py-0.5 text-xs font-semibold text-[#92400E] dark:text-[#FDE68A]">
                        <AlertTriangle className="w-3 h-3" aria-hidden="true" />
                        EWARS Alert
                      </span>
                    ) : (
                      <span className="text-xs text-[#64748B] dark:text-[#94A3B8]">Standard</span>
                    )}
                  </td>
                </tr>
              ))}
              {filtered.length === 0 && (
                <tr>
                  <td colSpan={5} className="py-10 px-4 text-center text-sm text-[#64748B]">
                    No terminology concepts match your filter.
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

import { useEffect, useMemo, useRef } from 'react';
import type { WasmEdgeCache } from '@db-wasm/client';
import type { CachedTerminologyRow, LocaleCode } from '@db-wasm/types';
import { BUNDLED_TERMINOLOGY_PACK } from '@shell/config-data';
import { FormRenderer, type ZarishFormSchema } from '@shell/form-renderer';

export interface PreviewFormSubmission {
  id: string;
  formId: string;
  formTitle: string;
  fhirResourceType: string;
  siteUid: string;
  submittedAt: string;
  values: Record<string, unknown>;
}

interface LiveFormHostProps {
  schema: ZarishFormSchema;
  locale: LocaleCode;
  siteUid: string;
  onSubmitted: (submission: PreviewFormSubmission) => void;
}

interface BundledConcept {
  code: string;
  system: string;
  displayEn: string;
  displayBn?: string;
  category: string;
  icd10Crosswalk?: string;
}

const ALL_TERMINOLOGY_ROWS: CachedTerminologyRow[] = (
  (BUNDLED_TERMINOLOGY_PACK as unknown as { concepts: BundledConcept[] }).concepts ?? []
).map((c, idx) => ({
  uid: `ZH-TERM-${String(idx + 1).padStart(4, '0')}`,
  system: c.system,
  code: c.code,
  display: c.icd10Crosswalk ? `${c.displayEn} (ICD-10: ${c.icd10Crosswalk})` : c.displayEn,
  displayBn: c.displayBn ?? null,
  category: c.category,
}));

/**
 * Mounts the production zero-dependency `FormRenderer` engine directly inside
 * the React preview workspace with instant in-memory ICD-11 / SNOMED / LOINC lookup.
 */
export function LiveFormHost({ schema, locale, siteUid, onSubmitted }: LiveFormHostProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const rendererRef = useRef<FormRenderer | null>(null);
  const onSubmittedRef = useRef(onSubmitted);
  const siteUidRef = useRef(siteUid);

  onSubmittedRef.current = onSubmitted;
  siteUidRef.current = siteUid;

  const previewWasmAdapter = useMemo(() => {
    const adapter: Pick<WasmEdgeCache, 'searchTerminology'> = {
      async searchTerminology(query: string, system?: string, limit = 10) {
        const t0 = performance.now();
        const q = query.trim().toLowerCase();
        const filtered = ALL_TERMINOLOGY_ROWS.filter((row) => {
          if (system && row.system !== system && !row.system.toLowerCase().includes(system.toLowerCase())) {
            return false;
          }
          if (!q) {
            return true;
          }
          return (
            row.code.toLowerCase().includes(q) ||
            row.display.toLowerCase().includes(q) ||
            (row.displayBn?.toLowerCase().includes(q) ?? false) ||
            row.category.toLowerCase().includes(q)
          );
        }).slice(0, limit);

        return {
          rows: filtered,
          elapsedMs: Math.max(0.1, performance.now() - t0),
          storageMode: 'memory' as const,
        };
      },
    };
    return adapter as unknown as WasmEdgeCache;
  }, []);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) {
      return;
    }

    const renderer = new FormRenderer(el, {
      schema,
      locale,
      context: {
        patient: {
          gender: 'female',
          ageYears: 28,
          ageMonths: 336,
        },
        siteUid: siteUidRef.current,
      },
      wasmDb: previewWasmAdapter,
      onSubmit: (values) => {
        const meta = schema['x-zh-form'];
        onSubmittedRef.current({
          id: `SUB-${Date.now().toString(36).toUpperCase()}`,
          formId: meta.formId,
          formTitle: meta.labels?.[locale] ?? schema.title,
          fhirResourceType: meta.fhirResourceType,
          siteUid: siteUidRef.current,
          submittedAt: new Date().toISOString(),
          values,
        });
      },
    });

    rendererRef.current = renderer;

    return () => {
      renderer.destroy();
      rendererRef.current = null;
    };
    // Re-mount cleanly only when switching to a different form schema
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [schema['x-zh-form'].formId, previewWasmAdapter]);

  useEffect(() => {
    rendererRef.current?.setLocale(locale);
  }, [locale]);

  return <div ref={containerRef} className="zh-preview-form-host" />;
}

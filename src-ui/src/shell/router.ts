import type { ImportMapManifest, ImportMapModule, ZarishMfeModule } from './types';

export interface RouteMatchResult {
  module: ImportMapModule;
  params: Record<string, string>;
}

export function isModuleVisibleForContext(
  mod: ImportMapModule,
  roleCode: string,
  siteType: string,
): boolean {
  if (!mod.enabled) {
    return false;
  }

  const roleMatch =
    mod.allowedRoles.includes('*') ||
    mod.allowedRoles.some((r) => r.toUpperCase() === roleCode.toUpperCase());

  const siteMatch =
    mod.requiredSiteTypes.includes('*') ||
    mod.requiredSiteTypes.some((s) => s.toUpperCase() === siteType.toUpperCase());

  return roleMatch && siteMatch;
}

export function matchModuleRoute(
  manifest: ImportMapManifest,
  routePath: string,
): RouteMatchResult | null {
  const cleanPath = normalizeRoute(routePath);

  for (const mod of manifest.modules) {
    if (!mod.enabled) {
      continue;
    }
    const params = matchPattern(mod.route, cleanPath);
    if (params !== null) {
      return { module: mod, params };
    }
  }

  return null;
}

export function normalizeRoute(raw: string): string {
  const withoutHash = raw.startsWith('#') ? raw.slice(1) : raw;
  const trimmed = withoutHash.split('?')[0]?.trim() ?? '';
  if (!trimmed || trimmed === '/') {
    return '/';
  }
  return trimmed.startsWith('/') ? trimmed : `/${trimmed}`;
}

function matchPattern(pattern: string, actual: string): Record<string, string> | null {
  const pParts = pattern.split('/').filter(Boolean);
  const aParts = actual.split('/').filter(Boolean);

  if (pParts.length !== aParts.length) {
    return null;
  }

  const params: Record<string, string> = {};
  for (let i = 0; i < pParts.length; i += 1) {
    const pat = pParts[i];
    const act = aParts[i];
    if (pat === undefined || act === undefined) {
      return null;
    }
    if (pat.startsWith(':')) {
      params[pat.slice(1)] = decodeURIComponent(act);
    } else if (pat !== act) {
      return null;
    }
  }

  return params;
}

const moduleCache = new Map<string, ZarishMfeModule>();

/**
 * Dynamically imports a compiled ES Module Micro-Frontend from `config/importmap.json`.
 * Works seamlessly across Vite Dev Server (`.ts`), Axum `rust-embed` (`./mfes/...js`), and Tauri v2.
 */
export async function loadMfeModule(mod: ImportMapModule, manifest: ImportMapManifest): Promise<ZarishMfeModule> {
  const cached = moduleCache.get(mod.id);
  if (cached) {
    return cached;
  }

  const rawEntry = manifest.imports[mod.id] ?? mod.entry;
  const normalized = rawEntry.replace(/^\.\//, '');
  const rootBase = new URL('../', import.meta.url);
  const isDevTs = import.meta.url.endsWith('.ts');
  const targetRel = isDevTs && normalized.endsWith('.js')
    ? `${normalized.slice(0, -3)}.ts`
    : normalized;

  const resolvedUrl = new URL(targetRel, rootBase).href;
  const imported = (await import(/* @vite-ignore */ resolvedUrl)) as {
    default?: ZarishMfeModule;
    mount?: ZarishMfeModule['mount'];
    unmount?: () => void;
  };

  const mountFn = imported.mount ?? imported.default?.mount;
  const unmountFn = imported.unmount ?? imported.default?.unmount;

  if (!mountFn) {
    throw new Error(`MFE module '${mod.id}' does not export mount()`);
  }

  const mfe: ZarishMfeModule = {
    id: imported.default?.id ?? mod.id,
    mount: mountFn,
    ...(unmountFn ? { unmount: unmountFn } : {}),
  };

  moduleCache.set(mod.id, mfe);
  return mfe;
}

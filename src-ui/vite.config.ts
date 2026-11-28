import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

const mfeEntries: Record<string, string> = {
  // App Shell (Host)
  'shell/main': path.resolve(__dirname, 'src/shell/main.ts'),

  // Platform MFEs (6 plug-and-play + shell = 7)
  'mfes/platform/zh-mfe-auth': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-auth.ts'),
  'mfes/platform/zh-mfe-hierarchy-manager': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-hierarchy-manager.ts'),
  'mfes/platform/zh-mfe-admin-console': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-admin-console.ts'),
  'mfes/platform/zh-mfe-form-builder': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-form-builder.ts'),
  'mfes/platform/zh-mfe-offline-sync': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-offline-sync.ts'),
  'mfes/platform/zh-mfe-audit-viewer': path.resolve(__dirname, 'src/mfes/platform/zh-mfe-audit-viewer.ts'),

  // EHR & Clinical MFEs (13 modules)
  'mfes/ehr/zh-mfe-patient-search': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-patient-search.ts'),
  'mfes/ehr/zh-mfe-patient-registration': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-patient-registration.ts'),
  'mfes/ehr/zh-mfe-patient-chart': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-patient-chart.ts'),
  'mfes/ehr/zh-mfe-widget-vitals': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-widget-vitals.ts'),
  'mfes/ehr/zh-mfe-widget-conditions': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-widget-conditions.ts'),
  'mfes/ehr/zh-mfe-widget-medications': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-widget-medications.ts'),
  'mfes/ehr/zh-mfe-encounter-entry': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-encounter-entry.ts'),
  'mfes/ehr/zh-mfe-lab-orders': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-lab-orders.ts'),
  'mfes/ehr/zh-mfe-lab-results': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-lab-results.ts'),
  'mfes/ehr/zh-mfe-pharmacy-dispense': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-pharmacy-dispense.ts'),
  'mfes/ehr/zh-mfe-immunization': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-immunization.ts'),
  'mfes/ehr/zh-mfe-care-programs': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-care-programs.ts'),
  'mfes/ehr/zh-mfe-queue-board': path.resolve(__dirname, 'src/mfes/ehr/zh-mfe-queue-board.ts'),

  // Humanitarian ERP MFEs (7 modules)
  'mfes/erp/zh-mfe-erp-inventory': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-inventory.ts'),
  'mfes/erp/zh-mfe-erp-warehouse': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-warehouse.ts'),
  'mfes/erp/zh-mfe-erp-procurement': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-procurement.ts'),
  'mfes/erp/zh-mfe-erp-finance': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-finance.ts'),
  'mfes/erp/zh-mfe-erp-grants': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-grants.ts'),
  'mfes/erp/zh-mfe-erp-hr': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-hr.ts'),
  'mfes/erp/zh-mfe-erp-fleet': path.resolve(__dirname, 'src/mfes/erp/zh-mfe-erp-fleet.ts'),

  // NGO Beneficiary, Outreach & MEAL MFEs (4 modules)
  'mfes/ngo/zh-mfe-ngo-beneficiary': path.resolve(__dirname, 'src/mfes/ngo/zh-mfe-ngo-beneficiary.ts'),
  'mfes/ngo/zh-mfe-ngo-outreach': path.resolve(__dirname, 'src/mfes/ngo/zh-mfe-ngo-outreach.ts'),
  'mfes/ngo/zh-mfe-ngo-assessments': path.resolve(__dirname, 'src/mfes/ngo/zh-mfe-ngo-assessments.ts'),
  'mfes/ngo/zh-mfe-ngo-meal': path.resolve(__dirname, 'src/mfes/ngo/zh-mfe-ngo-meal.ts'),
};

export default defineConfig({
  root: __dirname,
  base: './',
  resolve: {
    alias: {
      '@shell': path.resolve(__dirname, 'src/shell'),
      '@db-wasm': path.resolve(__dirname, 'src/db-wasm'),
      '@styles': path.resolve(__dirname, 'src/styles'),
      '@mfes': path.resolve(__dirname, 'src/mfes'),
    },
  },
  optimizeDeps: {
    exclude: ['@sqlite.org/sqlite-wasm'],
  },
  server: {
    port: 5173,
    strictPort: true,
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    },
  },
  worker: {
    format: 'es',
  },
  build: {
    outDir: path.resolve(__dirname, 'dist'),
    emptyOutDir: true,
    target: 'es2022',
    minify: 'esbuild',
    sourcemap: false,
    rollupOptions: {
      preserveEntrySignatures: 'strict',
      input: {
        index: path.resolve(__dirname, 'index.html'),
        ...mfeEntries,
      },
      output: {
        format: 'es',
        entryFileNames: (chunkInfo) => {
          if (chunkInfo.name === 'index') {
            return 'assets/[name]-[hash].js';
          }
          return `${chunkInfo.name}.js`;
        },
        chunkFileNames: 'assets/chunks/[name]-[hash].js',
        assetFileNames: 'assets/[name]-[hash][extname]',
      },
    },
  },
});

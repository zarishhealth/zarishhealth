import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  resolve: {
    alias: {
      '@shell': path.resolve(__dirname, 'src/shell'),
      '@db-wasm': path.resolve(__dirname, 'src/db-wasm'),
      '@styles': path.resolve(__dirname, 'src/styles'),
      '@mfes': path.resolve(__dirname, 'src/mfes'),
    },
  },
  test: {
    environment: 'happy-dom',
    include: ['tests/**/*.test.ts'],
    globals: false,
  },
});

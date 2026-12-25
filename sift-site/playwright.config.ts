import { defineConfig } from '@playwright/test';
export default defineConfig({
  testDir: 'e2e',
  timeout: 60000,
  use: { baseURL: 'http://127.0.0.1:4321' },
  webServer: { command: 'pnpm build && pnpm exec astro preview --host 127.0.0.1 --port 4321', port: 4321, reuseExistingServer: true },
});

import { defineConfig } from '@playwright/test';

// Not Astro's own 4321: another site on this computer may be using it, and the
// tests would then look at that one.
const port = Number(process.env.SITE_PORT ?? 4517);

export default defineConfig({
  testDir: 'e2e',
  timeout: 60000,
  use: { baseURL: `http://127.0.0.1:${port}` },
  webServer: {
    command: `pnpm build && pnpm exec astro preview --host 127.0.0.1 --port ${port}`,
    port,
    reuseExistingServer: false,
  },
});

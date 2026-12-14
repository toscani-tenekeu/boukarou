// Smoke test of the web interface against a running server (see .github/workflows/e2e.yml).
// Run from web/: bun run test:ui
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  timeout: 15 * 60_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: process.env.CI ? [['list'], ['html', { open: 'never', outputFolder: 'playwright-report' }]] : 'list',
  use: {
    baseURL: process.env.BOUKAROU_E2E_URL ?? `http://127.0.0.1:${process.env.PORT ?? 1974}`,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    // Local runs can point at an installed Chrome: PLAYWRIGHT_CHANNEL=chrome
    ...(process.env.PLAYWRIGHT_CHANNEL ? { channel: process.env.PLAYWRIGHT_CHANNEL } : {}),
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
});

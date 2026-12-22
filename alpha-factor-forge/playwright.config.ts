import { defineConfig, devices } from '@playwright/test';

const e2ePort = process.env.E2E_PORT ?? '5173';
const e2eUrl = `http://localhost:${e2ePort}`;

// Browser E2E for the React UI, run against the Vite dev server with the
// in-memory mock data client (?mock=1). This validates frontend interaction /
// React state only — it does NOT replace real Tauri/Rust/SQLite verification
// (Rust integration tests + a `cargo tauri dev` smoke checklist own that).
// CI runs chromium only.
export default defineConfig({
  testDir: './e2e',
  globalSetup: './e2e/warm-up.ts',
  fullyParallel: true,
  // The Vite/mock UI suite is fast but flaky on Windows when many browser
  // workers cold-load the shared dev server at once; keep the default command
  // deterministic for local PR checks and CI.
  workers: 1,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: 'list',
  use: {
    baseURL: e2eUrl,
    // The app asks a CDN for its fonts. No test may depend on another host's speed.
    launchOptions: { args: ['--no-proxy-server', '--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE localhost'] },
    trace: 'on-first-retry',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: {
    command: `npm run dev -- --port ${e2ePort} --strictPort`,
    url: e2eUrl,
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});

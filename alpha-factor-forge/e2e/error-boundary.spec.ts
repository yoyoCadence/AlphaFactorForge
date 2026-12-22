import { test, expect, type Page } from '@playwright/test';

// UX-002 — a render failure must show the fallback, not an empty window. The
// failing component is served in place of the real module, so the app carries no
// test-only fault switch.

/** Serve `source` instead of the module while `active()` is true. */
async function replaceModule(page: Page, path: string, source: string, active: () => boolean): Promise<void> {
  await page.route((url) => url.pathname === path, async (route) => {
    if (!active()) return route.continue();
    await route.fulfill({ contentType: 'application/javascript', body: source });
  });
}

test('a render failure shows the message, and a reload recovers', async ({ page }) => {
  let broken = true;
  await replaceModule(
    page, '/src/components/BacktestPanel.tsx',
    "export function BacktestPanel() { throw new Error('injected panel failure'); }",
    () => broken,
  );
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });

  await expect(page.getByTestId('app-error')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByTestId('app-error-detail')).toContainText('injected panel failure');

  broken = false;
  await page.getByTestId('app-error-reload').click();
  await expect(page.getByTestId('load-sample')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByTestId('app-error')).toHaveCount(0);
});

test('a failure in a later render is caught, in the current skin', async ({ page }) => {
  await replaceModule(
    page, '/src/components/ResultsSection.tsx',
    `export function ResultsSection() {
       if (globalThis.failNextRender) throw new Error('injected late failure');
       return null;
     }`,
    () => true,
  );
  await page.addInitScript(() => localStorage.setItem('afs.ui.skin', 'midnight-tape'));
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('load-sample')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByTestId('app-error')).toHaveCount(0);

  await page.evaluate(() => { (globalThis as { failNextRender?: boolean }).failNextRender = true; });
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('app-error-detail')).toContainText('injected late failure', { timeout: 20_000 });
  await expect(page.getByTestId('load-sample')).toHaveCount(0);
  // Still the dark skin, not the light defaults the fallback carries.
  const [ink, themeInk] = await page.getByTestId('app-error').evaluate((card) => [
    getComputedStyle(card).color,
    getComputedStyle(document.body).color,
  ]);
  expect(ink).toBe(themeInk);
  expect(ink).not.toBe('rgb(22, 21, 15)');
});

test('a pop-out window and a failing theme provider are covered too', async ({ page }) => {
  await replaceModule(
    page, '/src/theme/ThemeProvider.tsx',
    `export function ThemeProvider() { throw new Error('injected theme failure'); }
     export function useTheme() { throw new Error('injected theme failure'); }
     export function useSkin() { throw new Error('injected theme failure'); }`,
    () => true,
  );
  await page.goto('/?mock=1&window=metrics', { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('app-error')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByTestId('app-error-detail')).toContainText('injected theme failure');
});

import { test, expect } from '@playwright/test';

// FONT-OFFLINE-001 — every skin gets its fonts from the app itself. The browser
// of these tests cannot reach the network (playwright.config.ts).
test('each skin loads its own fonts and asks no other site', async ({ page }) => {
  const outside: string[] = [];
  page.on('request', (request) => {
    const { hostname, protocol } = new URL(request.url());
    if (protocol.startsWith('http') && hostname !== 'localhost') outside.push(request.url());
  });
  await page.goto('/?mock=1');
  const picker = page.getByTestId('skin-picker').locator('select');
  const skins = await picker.locator('option').evaluateAll((options) => options.map((option) => (option as HTMLOptionElement).value));
  expect(skins).toHaveLength(10);

  for (const skin of skins) {
    await picker.selectOption(skin);
    await expect(page.locator('[data-skin]').first()).toHaveAttribute('data-skin', skin);
    await expect.poll(() => page.evaluate(() => {
      const wanted = getComputedStyle(document.body).fontFamily.split(',').slice(0, 2).map((name) => name.trim().replace(/"/g, ''));
      const loaded = new Set([...document.fonts].filter((face) => face.status === 'loaded').map((face) => face.family.replace(/"/g, '')));
      return wanted.filter((name) => !loaded.has(name));
    }), { message: skin }).toEqual([]);
  }
  expect(await page.evaluate(() => [...document.fonts].filter((face) => face.status === 'error').length)).toBe(0);
  expect(outside).toEqual([]);
});

test('the chart is painted again when the font of its axes arrives', async ({ page }) => {
  let release = () => {};
  const held = new Promise<void>((resolve) => { release = resolve; });
  await page.route((url) => url.pathname.endsWith('/IBMPlexMono-Regular.woff2'), async (route) => {
    await held;
    await route.continue();
  });
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });
  await page.getByTestId('load-sample').click();
  const canvas = page.getByTestId('candle-canvas');
  await expect(canvas).toBeVisible();
  const picture = () => canvas.evaluate((element) => (element as HTMLCanvasElement).toDataURL());
  let before = await picture();
  // The first paints also follow the layout; wait until nothing changes.
  await expect.poll(async () => { const last = before; before = await picture(); return before === last; }, { intervals: [300] }).toBe(true);
  release();
  await expect.poll(picture).not.toBe(before);
});

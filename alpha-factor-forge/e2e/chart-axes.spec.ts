import { expect, test, type Page } from '@playwright/test';

// FEAT-CHART-AXES-001. The arithmetic is unit tested in src/charts; here the
// canvas text is recorded to show that the labels really are drawn.

async function recordCanvas(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const frame: string[] = [];
    const tints: number[] = [];
    Object.assign(window, { chartText: frame, chartTints: tints, chartRepaints: 0 });
    const { clearRect, fillRect, fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.clearRect = function (...args) {
      frame.length = 0; // each repaint starts by clearing
      (window as unknown as { chartRepaints: number }).chartRepaints += 1;
      tints.length = 0;
      clearRect.apply(this, args);
    };
    CanvasRenderingContext2D.prototype.fillRect = function (...args) {
      if (Math.abs(this.globalAlpha - 0.12) < 0.001) tints.push(args[2]); // holding tint widths
      fillRect.apply(this, args);
    };
    CanvasRenderingContext2D.prototype.fillText = function (text, x, y, maxWidth) {
      frame.push(text);
      if (maxWidth === undefined) fillText.call(this, text, x, y);
      else fillText.call(this, text, x, y, maxWidth);
    };
  });
}

const chartText = (page: Page) => page.evaluate(() => [...(window as unknown as { chartText: string[] }).chartText]);
const holdingWidths = (page: Page) => page.evaluate(() => [...(window as unknown as { chartTints: number[] }).chartTints]);

test('the chart has a time axis that follows zoom', async ({ page }) => {
  await recordCanvas(page);
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect.poll(async () => (await chartText(page)).filter((text) => /^\d{4}-\d{2}-\d{2}$|^\d{2}-\d{2}/.test(text)).length).toBeGreaterThan(2);
  const wide = await chartText(page);
  expect(wide).toContain('UTC');

  const canvas = page.getByTestId('candle-canvas');
  await canvas.hover({ position: { x: 300, y: 100 } });
  await page.keyboard.down('Control');
  for (let i = 0; i < 8; i++) await page.mouse.wheel(0, -100);
  await page.keyboard.up('Control');
  await expect.poll(async () => (await chartText(page)).some((text) => /^\d{2}:\d{2}$/.test(text))).toBe(true);
});

test('the crosshair reads the time and the value of the pane under the pointer', async ({ page }) => {
  await recordCanvas(page);
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  const canvas = page.getByTestId('candle-canvas');
  await expect(page.getByTestId('chart-crosshair')).toHaveCount(0);

  await canvas.hover({ position: { x: 300, y: 60 } });
  const repaints = () => page.evaluate(() => (window as unknown as { chartRepaints: number }).chartRepaints);
  const before = await repaints();
  await expect(page.getByTestId('crosshair-time')).toHaveText(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  const value = page.getByTestId('crosshair-value');
  await expect(value).toHaveText(/^\d+\.\d{2,8}$/);
  const high = Number(await value.textContent());

  // Lower on the same bar is a lower price; a new bar is a new time.
  await canvas.hover({ position: { x: 300, y: 160 } });
  await expect.poll(async () => Number(await value.textContent())).toBeLessThan(high);
  const time = await page.getByTestId('crosshair-time').textContent();
  await canvas.hover({ position: { x: 420, y: 160 } });
  await expect(page.getByTestId('crosshair-time')).not.toHaveText(time!);

  // Between the volume and RSI panes there is no value to read.
  await canvas.hover({ position: { x: 300, y: 360 - 18 - 64 - 3 } });
  await expect(value).toHaveCount(0);
  await expect(page.getByTestId('crosshair-time')).toBeVisible();

  await page.getByTestId('load-sample').hover();
  await expect(page.getByTestId('chart-crosshair')).toHaveCount(0);
  expect(await repaints(), 'moving the pointer must not repaint the bars').toBe(before);
});

test('holding periods are tinted after a run and follow the trades switch', async ({ page }) => {
  await recordCanvas(page);
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect.poll(() => chartText(page)).toContain('UTC');
  expect(await holdingWidths(page)).toEqual([]);

  await page.getByTestId('run-backtest').click();
  await expect.poll(async () => (await holdingWidths(page)).length).toBeGreaterThan(0);
  expect(Math.min(...await holdingWidths(page))).toBeGreaterThan(0);

  await page.getByLabel('買賣', { exact: true }).uncheck();
  await expect.poll(() => holdingWidths(page)).toEqual([]);
});

test('the out-of-sample line follows the Holdout setting and waits for replay to reach it', async ({ page }) => {
  await recordCanvas(page);
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect.poll(() => chartText(page)).toContain('UTC');
  expect(await chartText(page)).not.toContain('樣本外 →');

  await page.getByTestId('holdout-toggle').check();
  await expect.poll(() => chartText(page)).toContain('樣本外 →');

  await page.getByTestId('replay-toggle').check();
  const cursor = page.getByTestId('replay-cursor');
  const last = Number(await cursor.getAttribute('max'));
  await cursor.fill(String(Math.floor(last * 0.6)));
  await expect.poll(() => chartText(page)).not.toContain('樣本外 →');
  await cursor.fill(String(Math.floor(last * 0.8)));
  await expect.poll(() => chartText(page)).toContain('樣本外 →');

  await page.getByTestId('holdout-toggle').uncheck();
  await expect.poll(() => chartText(page)).not.toContain('樣本外 →');
});

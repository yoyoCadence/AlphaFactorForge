import { test, expect, type Page } from '@playwright/test';
import { chartBounds } from './chartLayout';

// Slice 10-1 — cursor-anchored wheel zoom + reset; UX-LAYOUT-001 — only with
// Ctrl or Cmd, so that the wheel alone scrolls the page. Canvas pixels are not
// asserted; anchor/window arithmetic is unit-tested in scale.test.ts. These
// flows verify that real wheel input changes the visible count and that replay
// keeps its no-future-data boundary while preserving the zoom level.

/** How far the page is scrolled, across both scrollers (the app shell scrolls
 *  <main>, not the document).
 *
 *  Zooming must scroll NOTHING, and scrolling must not zoom. This used to be
 *  checked by asserting the canvas had not moved, but that also trips on any
 *  unrelated reflow. Reading the scroll offsets measures the actual claim. */
function scrollOffsets(page: Page) {
  return page.evaluate(() => ({
    main: document.querySelector('main')?.scrollTop ?? 0,
    doc: document.documentElement.scrollTop,
  }));
}

async function zoomBy(page: Page, deltaY: number, key: 'Control' | 'Meta' = 'Control') {
  await page.keyboard.down(key);
  await page.mouse.wheel(0, deltaY);
  await page.keyboard.up(key);
}

test('the wheel alone scrolls the page over the chart', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  const canvas = page.getByTestId('candle-canvas');
  const box = await chartBounds(canvas);
  const { main } = await scrollOffsets(page);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, 100);
  await expect.poll(async () => (await scrollOffsets(page)).main).toBeGreaterThan(main);
  await page.mouse.wheel(0, -100);
  await expect.poll(async () => (await scrollOffsets(page)).main).toBe(main);
  await expect(page.getByTestId('chart-zoom-status')).toContainText('顯示 500 根');
  await expect(page.getByTestId('chart-zoom-hint')).toHaveText('Ctrl＋滾輪縮放');
});

test('Ctrl or Cmd with the wheel zooms the chart and reset returns to fit', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();

  const canvas = page.getByTestId('candle-canvas');
  const status = page.getByTestId('chart-zoom-status');
  const reset = page.getByTestId('chart-zoom-reset');
  await expect(status).toContainText('顯示 500 根');
  await expect(reset).toBeDisabled();

  const box = await chartBounds(canvas);
  const restingScroll = await scrollOffsets(page);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await zoomBy(page, 100); // already at max fit: remains a true reset state
  await expect(status).toContainText('顯示 500 根');
  await expect(reset).toBeDisabled();
  await page.waitForTimeout(100); // allow any accidental scroll to settle
  expect(await scrollOffsets(page)).toEqual(restingScroll);
  await zoomBy(page, -100);

  await expect(status).toContainText('顯示 400 根');
  await expect(reset).toBeEnabled();
  await zoomBy(page, -100, 'Meta');
  await expect(status).toContainText('顯示 320 根');
  expect(await scrollOffsets(page)).toEqual(restingScroll);
  await reset.click();
  await expect(status).toContainText('顯示 500 根');
  await expect(reset).toBeDisabled();
});

test('zoom follows the replay cursor without exposing future bars', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('replay-toggle').check();
  await page.getByTestId('replay-cursor').fill('300');

  const canvas = page.getByTestId('candle-canvas');
  const status = page.getByTestId('chart-zoom-status');
  await expect(status).toContainText('顯示 301 根');

  const box = await chartBounds(canvas);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await zoomBy(page, -100);
  await expect(status).toContainText('顯示 241 根');

  // Moving replay backwards keeps 241 bars but shifts the window to end at the
  // new cursor; the pure reconcileBarWindow tests assert the exact indices.
  await page.getByTestId('replay-cursor').fill('250');
  await expect(page.getByTestId('replay-readout')).toContainText('第 251 / 600 根');
  await expect(status).toContainText('顯示 241 根');

  await page.getByTestId('chart-zoom-reset').click();
  await expect(status).toContainText('顯示 251 根');
});

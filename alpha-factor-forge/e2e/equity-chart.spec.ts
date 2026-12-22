import { test, expect, type Page } from '@playwright/test';

// FEAT-RESULT-VIZ-001 — the equity chart beside the metrics table. The numbers
// themselves are unit tested (equityCurve.test.ts); this covers what the reader
// sees and can do.

async function runSample(page: Page, holdout = false): Promise<void> {
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });
  await expect(page.getByTestId('load-sample')).toBeVisible({ timeout: 20_000 });
  await page.getByTestId('load-sample').click();
  if (holdout) await page.getByTestId('holdout-toggle').check();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('equity-chart')).toBeVisible();
}

/** The first number of a metrics-table row, e.g. "-12.34". */
async function metric(page: Page, label: string): Promise<number> {
  const row = page.getByRole('row').filter({ has: page.getByRole('cell', { name: label, exact: true }) }).first();
  return parseFloat(await row.getByRole('cell').nth(1).innerText());
}

const readout = async (page: Page, key: string) => parseFloat(await page.getByTestId(`equity-${key}`).locator('strong').innerText());

test('the chart ends on the net return the table shows, and goes when the run is stale', async ({ page }) => {
  await runSample(page);
  await expect(page.getByTestId('equity-when')).toContainText('期末');
  expect(await readout(page, 'strategy')).toBe(await metric(page, '淨報酬'));
  for (const line of ['strategy', 'buyhold', 'drawdown']) {
    await expect(page.getByTestId(`equity-line-${line}`)).toHaveAttribute('d', /^M[\d.]+,[\d.]+(L[\d.]+,[\d.]+)+$/);
  }
  await expect(page.getByTestId('equity-split')).toHaveCount(0);

  await page.getByTestId('holdout-toggle').check();
  await expect(page.getByTestId('result-stale')).toBeVisible();
  await expect(page.getByTestId('equity-chart')).toHaveCount(0);
});

test('pointer and keyboard read any bar', async ({ page }) => {
  await runSample(page);
  const chart = page.getByTestId('equity-chart');
  await chart.scrollIntoViewIfNeeded(); // the mouse only reaches what is on screen
  const box = (await chart.boundingBox())!;
  const bars = Number(await chart.getAttribute('aria-valuemax'));

  await page.mouse.move(box.x + box.width / 2, box.y + 60);
  await expect(page.getByTestId('equity-when')).not.toContainText('期末');
  const middle = Number(await chart.getAttribute('aria-valuenow'));
  expect(Math.abs(middle - bars / 2)).toBeLessThan(bars * 0.1);
  await page.mouse.move(5, 5);
  await expect(page.getByTestId('equity-when')).toContainText('期末');

  await chart.focus();
  await page.keyboard.press('ArrowLeft');
  await expect(chart).toHaveAttribute('aria-valuenow', String(bars - 1));
  await page.keyboard.press('Home');
  await expect(chart).toHaveAttribute('aria-valuenow', '1');
  await page.keyboard.press('ArrowLeft');
  await expect(chart).toHaveAttribute('aria-valuenow', '1');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(chart).toHaveAttribute('aria-valuenow', String(1 + Math.round(bars / 20)));
  await expect(chart).toHaveAttribute('aria-valuetext', /策略 .+%，買進持有 .+%，回撤 .+%/);
});

test('a holdout run marks where out-of-sample begins', async ({ page }) => {
  await runSample(page, true);
  await expect(page.getByTestId('equity-split')).toContainText('樣本外');
  await expect(page.getByTestId('equity-when')).toContainText('樣本外');
  const chart = page.getByTestId('equity-chart');
  const bars = Number(await chart.getAttribute('aria-valuemax'));
  await chart.focus();
  await page.keyboard.press('Home');
  await expect(page.getByTestId('equity-when')).not.toContainText('樣本外');
  // Default holdout is the last 30%.
  const line = page.getByTestId('equity-split').locator('line');
  const svg = chart.locator('svg');
  const width = Number(await svg.getAttribute('width'));
  const x = Number(await line.getAttribute('x1'));
  expect(x / width).toBeGreaterThan(0.68);
  expect(x / width).toBeLessThan(0.76);
  expect(bars).toBeGreaterThan(100);
});

test('the chart follows the panel width without overflowing it', async ({ page }) => {
  await runSample(page);
  for (const width of [1280, 700, 380]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(async () => {
      const chart = (await page.getByTestId('equity-chart').boundingBox())!;
      const svg = (await page.getByTestId('equity-chart').locator('svg').boundingBox())!;
      expect(Math.abs(chart.width - svg.width)).toBeLessThan(1);
      expect(chart.x + chart.width).toBeLessThanOrEqual(width);
    }).toPass();
  }
});

import { test, expect, type Page } from '@playwright/test';

// FEAT-RESULT-VIZ-001 — monthly returns and the trade list of a finished run.

/** Import `count` bars whose price swings, so the default strategy trades. */
async function runImported(page: Page, count: number, stepMs: number, interval: string): Promise<void> {
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });
  const candles = Array.from({ length: count }, (_, i) => {
    const c = 100 + 12 * Math.sin(i / 5) + i * 0.01;
    return { t: Date.UTC(2023, 9, 10) + i * stepMs, o: c - 0.2, h: c + 1, l: c - 1, c, v: 10 };
  });
  await page.locator('textarea').first().fill(JSON.stringify({ symbol: 'SWING', interval, candles }));
  await page.getByRole('button', { name: '匯入', exact: true }).click();
  await expect(page.getByTestId('run-backtest')).toBeEnabled({ timeout: 20_000 });
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('run-trades')).toBeVisible();
}

test('monthly returns and trades follow the run', async ({ page }) => {
  await runImported(page, 400, 86_400_000, '1d'); // 2023-10-10 to 2024-11-12
  const rows = page.getByTestId('monthly-returns').locator('tbody tr');
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0).locator('th')).toHaveText('2023');
  // No bar before October: nine empty months, not nine zeros.
  await expect(rows.nth(0).locator('td').nth(8)).toHaveText('');
  await expect(rows.nth(0).locator('td').nth(9)).toHaveText(/^([+-]?\d+\.\d)$/);
  await expect(rows.nth(1).locator('td').nth(11)).toHaveText('');

  const trades = page.getByTestId('run-trades');
  const count = Number(/（(\d+) 筆）/.exec(await trades.locator('summary').innerText())![1]);
  expect(count).toBeGreaterThan(3);
  await expect(trades.locator('table')).toBeHidden();
  await trades.locator('summary').click();
  await expect(trades.locator('tbody tr')).toHaveCount(count);
  await expect(trades.locator('tbody tr').first().locator('td').last()).toHaveText('訊號');
  await expect(page.getByTestId('run-trades-more')).toHaveCount(0);
  // Still open after the next run, so comparing two runs needs no extra click.
  await page.getByTestId('run-backtest').click();
  await expect(trades.locator('tbody tr')).toHaveCount(count);
  await expect(trades.locator('table')).toBeVisible();
  await expect(page.getByTestId('kpi-交易數').locator('dd').first()).toHaveText(String(count));
});

test('the full table is one click away and stays as the user left it', async ({ page }) => {
  await runImported(page, 120, 86_400_000, '1d');
  const all = page.getByTestId('all-metrics');
  const calmar = all.getByRole('cell', { name: 'Calmar', exact: true });
  await expect(all).toBeVisible();
  await expect(calmar).toHaveCount(0); // closed, so not exposed to anyone
  await all.locator('summary').click();
  await expect(calmar).toBeVisible();
  await page.getByTestId('run-backtest').click();
  await expect(calmar).toBeVisible();
});

test('a long trade list opens in steps', async ({ page }) => {
  await runImported(page, 8_000, 3_600_000, '1h');
  const trades = page.getByTestId('run-trades');
  await trades.locator('summary').click();
  await expect(trades.locator('tbody tr')).toHaveCount(200);
  const total = Number(/（(\d+) 筆）/.exec(await trades.locator('summary').innerText())![1]);
  expect(total).toBeGreaterThan(200);
  await page.getByTestId('run-trades-more').click();
  await expect(trades.locator('tbody tr')).toHaveCount(Math.min(400, total));
});

test('a run within one month shows no monthly table', async ({ page }) => {
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('run-trades')).toBeVisible();
  await expect(page.getByTestId('monthly-returns')).toHaveCount(0);
});

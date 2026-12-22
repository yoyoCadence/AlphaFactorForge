import { test, expect, type Page } from '@playwright/test';

// FEAT-ROBUSTNESS-001 S2 — the session's runs: how many tries, what changed,
// back to an earlier setting, and two runs side by side.

const log = (page: Page) => page.getByTestId('session-log');
const row = (page: Page, no: number) => page.getByTestId(`session-run-${no}`);
const fastMA = (page: Page) => page.getByRole('spinbutton', { name: '快線 MA' }).first();

/** Backtest with this fast MA and wait until it is run number `no`. */
async function run(page: Page, no: number, fast?: string) {
  if (fast) await fastMA(page).fill(fast);
  await page.getByTestId('run-backtest').click();
  await expect(row(page, no)).toBeVisible();
}

test.beforeEach(async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
});

test('each run is logged, and only a new setting counts as a try', async ({ page }) => {
  await expect(log(page)).toHaveCount(0);
  await run(page, 1);
  await run(page, 2, '12');
  await run(page, 3);
  await run(page, 4, '9');
  await expect(page.getByTestId('session-tries')).toHaveText('目前的資料集已試 2 種策略設定，另掃描 0 組參數');
  await expect(log(page).locator('tbody tr')).toHaveCount(4);
  await expect(log(page).locator('tbody tr').first()).toHaveAttribute('data-testid', 'session-run-4'); // newest on top
  await expect(row(page, 1)).toContainText('—');
  await expect(row(page, 2)).toContainText('快線 MA 9→12');
  await expect(row(page, 3)).toContainText('設定相同');
  await expect(row(page, 4)).toContainText('快線 MA 12→9');
  // The logged numbers are the ones the results show.
  const shown = await page.getByTestId('kpi-淨報酬').locator('dd').first().innerText();
  await expect(row(page, 4)).toContainText(shown);
  await expect(row(page, 1)).toContainText(shown);
});

test('restoring a run puts its strategy back and reruns to the same numbers', async ({ page }) => {
  await run(page, 1);
  const numbers = (no: number) => row(page, no).locator('td').evaluateAll((all) => all.slice(6, 11).map((cell) => cell.textContent));
  await run(page, 2, '14');
  expect(await numbers(2)).not.toEqual(await numbers(1));
  await page.getByRole('button', { name: '還原第 1 次的設定' }).click();
  await expect(fastMA(page)).toHaveValue('9');
  await expect(page.getByTestId('status-message')).toContainText('已還原第 1 次的策略設定');
  await run(page, 3);
  expect(await numbers(3)).toEqual(await numbers(1));
  // The restored settings are a copy: editing them leaves the log alone.
  await fastMA(page).fill('30');
  await page.getByRole('button', { name: '還原第 1 次的設定' }).click();
  await expect(fastMA(page)).toHaveValue('9');
});

test('tries are counted by dataset, with swept combinations apart', async ({ page }) => {
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('session-tries')).toHaveText('目前的資料集已試 0 種策略設定，另掃描 16 組參數');
  await page.getByTestId('run-sweep').click();
  await run(page, 1);
  await expect(page.getByTestId('session-tries')).toHaveText('目前的資料集已試 1 種策略設定，另掃描 32 組參數');

  const candles = Array.from({ length: 80 }, (_, i) => ({ t: Date.UTC(2023, 0, 1) + i * 3_600_000, o: 100, h: 102, l: 98, c: 100 + (i % 2), v: 1 }));
  await page.locator('textarea').first().fill(JSON.stringify({ symbol: 'OTHER', interval: '1h', candles }));
  await page.getByRole('button', { name: '匯入', exact: true }).click();
  await expect(page.getByTestId('session-tries')).toHaveText('目前的資料集已試 0 種策略設定，另掃描 0 組參數');
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
  await run(page, 2);
  await expect(page.getByTestId('session-tries')).toHaveText('目前的資料集已試 1 種策略設定，另掃描 0 組參數');
  await page.getByRole('checkbox', { name: '比較第 1 次' }).check();
  await page.getByRole('checkbox', { name: '比較第 2 次' }).check();
  await expect(page.getByTestId('session-compare-warning')).toContainText('兩次用的資料集不同');
});

test('two runs are compared side by side, out of sample too when both have it', async ({ page }) => {
  await run(page, 1);
  await run(page, 2, '12');
  await page.getByRole('checkbox', { name: '比較第 2 次' }).check();
  await expect(page.getByTestId('session-compare')).toHaveCount(0);
  await page.getByRole('checkbox', { name: '比較第 1 次' }).check();
  const compare = page.getByTestId('session-compare');
  await expect(compare).toContainText('第 1 次 → 第 2 次：快線 MA 9→12'); // older first, whatever was ticked first
  await expect(compare.locator('thead th')).toHaveText(['指標', '第 1 次', '第 2 次']);
  await expect(page.getByTestId('session-compare-warning')).toHaveCount(0);
  for (const no of [1, 2]) {
    const net = await row(page, no).locator('td').nth(6).innerText();
    await expect(compare.locator('tbody tr').first().locator('td').nth(no)).toHaveText(net);
  }

  await page.getByRole('checkbox', { name: /Holdout/ }).check();
  await run(page, 3);
  await run(page, 4, '15');
  await expect(row(page, 2).locator('td').nth(7)).toHaveText('—');
  const outOfSample = await row(page, 4).locator('td').nth(7).innerText();
  expect(outOfSample).toMatch(/%$/);
  await page.getByRole('checkbox', { name: '比較第 3 次' }).check();
  await page.getByRole('checkbox', { name: '比較第 4 次' }).check();
  await expect(compare.locator('thead th')).toHaveText(['指標', '第 3 次 全期', '第 4 次 全期', '第 3 次 樣本外', '第 4 次 樣本外']);
  await expect(compare.locator('tbody tr').first().locator('td').nth(4)).toHaveText(outOfSample);
  await expect(page.getByRole('checkbox', { name: '比較第 1 次' })).not.toBeChecked();
});

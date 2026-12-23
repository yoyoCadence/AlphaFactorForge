import { test, expect } from '@playwright/test';

// FEAT-ROBUSTNESS-001 S3 — the backtest's trades, reordered and redrawn.

test('the stress test runs when opened and follows later backtests', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  const stress = page.getByTestId('trade-stress');
  await expect(stress.locator('table')).toHaveCount(0);
  await stress.locator('summary').click();
  const rows = stress.locator('tbody tr');
  await expect(rows).toHaveCount(3);
  const shown = async (kpi: string) => page.getByTestId(`kpi-${kpi}`).locator('dd').first().innerText();
  await expect(rows.nth(0).locator('td').nth(2)).toHaveText(await shown('最大回撤'));
  await expect(rows.nth(2).locator('td').nth(2)).toHaveText(await shown('淨報酬'));
  await expect(page.getByTestId('trade-stress-summary')).toContainText(`用這 ${await shown('交易數')} 筆交易各模擬 1,000 次`);
  const first = await rows.allInnerTexts();

  // It stays open for the next run, and the same run gives the same numbers.
  await page.getByTestId('run-backtest').click();
  await expect(rows).toHaveCount(3);
  expect(await rows.allInnerTexts()).toEqual(first);
  await page.getByRole('spinbutton', { name: '快線 MA' }).first().fill('14');
  await page.getByTestId('run-backtest').click();
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(2).locator('td').nth(2)).toHaveText(await shown('淨報酬'));
  expect(await rows.allInnerTexts()).not.toEqual(first);
});

test('a single trade is not enough', async ({ page }) => {
  await page.goto('/?mock=1');
  const candles = Array.from({ length: 80 }, (_, i) => {
    const c = i < 40 ? 100 - i * 0.5 : 80 + (i - 40);
    return { t: Date.UTC(2023, 0, 1) + i * 3_600_000, o: c, h: c + 1, l: c - 1, c, v: 1 };
  });
  await page.locator('textarea').first().fill(JSON.stringify({ symbol: 'ONCE', interval: '1h', candles }));
  await page.getByRole('button', { name: '匯入', exact: true }).click();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-交易數').locator('dd').first()).toHaveText('1');
  await page.getByTestId('trade-stress').locator('summary').click();
  await expect(page.getByTestId('trade-stress')).toContainText('至少要有 2 筆交易才能測試');
  await expect(page.getByTestId('trade-stress').locator('table')).toHaveCount(0);
});

import { test, expect, type Page } from '@playwright/test';

// FEAT-DATA-ENTRY-001 S2 — a dataset can be deleted after one question, and only
// while nothing saved depends on it.

async function importBars(page: Page, symbol: string, count: number) {
  const candles = Array.from({ length: count }, (_, i) => ({ t: Date.UTC(2024, 0, 1) + i * 3_600_000, o: 10, h: 12, l: 9, c: 10 + (i % 7) / 4, v: 5 }));
  await page.getByLabel('K 線資料').fill(JSON.stringify({ symbol, candles }));
  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('status-message')).toContainText(`${symbol} · 1h`);
}

test('an unused dataset is deleted after confirming, and the next one is selected', async ({ page }) => {
  await page.goto('/?mock=1');
  await expect(page.getByTestId('delete-dataset')).toHaveCount(0); // nothing to delete
  await importBars(page, 'KEEP', 40);
  await importBars(page, 'DROP', 50);
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();

  const picker = page.getByLabel('資料集', { exact: true });
  const opener = page.getByTestId('delete-dataset');
  const question = page.getByTestId('delete-dataset-question');
  await opener.click();
  await expect(question).toContainText('刪除「DROP · 1h · 50 根」？刪除後無法復原。');
  // The harmless answer has the focus, so a second Enter deletes nothing.
  await expect(page.getByRole('button', { name: '保留' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(opener).toBeFocused();
  await opener.press('Enter');
  await page.keyboard.press('Escape');
  await expect(question).toHaveCount(0);

  // Another selection closes the question instead of moving it to that dataset.
  await opener.click();
  await picker.selectOption({ label: 'KEEP · 1h · 40 根' });
  await expect(question).toHaveCount(0);
  await picker.selectOption({ label: 'DROP · 1h · 50 根' });
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();

  await opener.click();
  await page.getByTestId('delete-dataset-confirm').click();
  await expect(page.getByTestId('status-message')).toContainText('已刪除「DROP · 1h · 50 根」');
  await expect(picker.locator('option')).toHaveText(['KEEP · 1h · 40 根']);
  await expect(picker).toBeFocused();
  await expect(page.getByTestId('kpi-tiles')).toHaveCount(0); // its result went too
  await expect(page.getByTestId('dataset-health')).toBeVisible();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
});

test('a dataset with a saved result stays, and the page says why', async ({ page }) => {
  await page.goto('/?mock=1');
  await importBars(page, 'SAVED', 60);
  await page.getByTestId('run-backtest').click();
  await page.getByTestId('save-result').click();
  await expect(page.getByTestId('status-message')).toContainText('已存檔');
  await page.getByTestId('delete-dataset').click();
  await page.getByTestId('delete-dataset-confirm').click();
  await expect(page.getByTestId('status-error')).toContainText('沒有刪除「SAVED · 1h · 60 根」，因為還有資料依賴它：回測摘要 1 筆');
  await expect(page.getByLabel('資料集', { exact: true })).toContainText('SAVED · 1h · 60 根');
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
});

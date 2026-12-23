import { test, expect, type Page } from '@playwright/test';

// PARITY-002 — candles come from Binance through the backend, which the mock
// replaces here: no request leaves this machine.

async function fill(page: Page, query: string, from: string, to: string) {
  await page.goto(`/?mock=1${query}`);
  const panel = page.getByTestId('download-panel');
  await panel.locator('summary').click();
  await panel.getByLabel('開始日期').fill(from);
  await panel.getByLabel('結束日期').fill(to);
  return panel;
}

test('a download leaves the page usable and does not replace the data in use', async ({ page }) => {
  const panel = await fill(page, '&downloadStep=400', '2024-01-10', '2024-04-02');
  await panel.getByLabel('商品').selectOption('ETHUSDT');
  await panel.getByLabel('週期').selectOption('4h');
  await panel.getByRole('button', { name: '下載' }).click();
  await expect(panel.getByTestId('download-progress')).toContainText('ETHUSDT-4h-2024-0');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();

  await expect(panel.getByTestId('download-answer')).toHaveText('ETHUSDT · 4h：已下載 504 根，沒有缺漏');
  await expect(panel.getByTestId('download-progress')).toHaveCount(0);
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
  const chosen = page.getByLabel('資料集', { exact: true }).locator('option:checked');
  await expect(chosen).toContainText('SAMPLE');
  await panel.getByRole('button', { name: '改用這份資料' }).click();
  await expect(chosen).toHaveText('ETHUSDT · 4h · 504 根');
  await expect(page.getByTestId('dataset-health')).toContainText('2024-01-10 00:00 → 2024-04-02 20:00 UTC · 來源 exchange');
  await expect(panel.getByRole('button', { name: '改用這份資料' })).toHaveCount(0);
});

test('missing bars are named', async ({ page }) => {
  const panel = await fill(page, '&downloadGap=1', '2024-01-01', '2024-01-10');
  await panel.getByRole('button', { name: '下載' }).click();
  await expect(panel.getByTestId('download-answer'))
    .toHaveText('BTCUSDT · 1h：已下載 216 根；缺 24 根（1 處）：2024-01-10 00:00 → 2024-01-10 23:00');
});

test('a download can be cancelled, and then started again', async ({ page }) => {
  const panel = await fill(page, '&downloadStep=300', '2023-01-01', '2024-12-31');
  await panel.getByRole('button', { name: '下載' }).click();
  await panel.getByRole('button', { name: '取消下載' }).click();
  await expect(panel.getByTestId('download-answer')).toContainText('已取消');
  await expect(panel.getByRole('button', { name: '下載' })).toBeFocused();
  await expect(page.getByLabel('資料集', { exact: true })).toContainText('尚無資料集');
  await panel.getByLabel('開始日期').fill('2024-12-01');
  await panel.getByRole('button', { name: '下載' }).click();
  await expect(panel.getByTestId('download-answer')).toContainText('已下載 744 根');
});

test('a failure gives its reason, and an impossible range cannot be sent', async ({ page }) => {
  const panel = await fill(page, '&downloadFail=1', '2024-01-01', '2024-01-10');
  const button = panel.getByRole('button', { name: '下載' });
  await button.click();
  await expect(panel.getByTestId('download-answer')).toContainText('下載失敗：mock: BTCUSDT-1h-2024-01.zip answered HTTP 451');
  await expect(button).toBeEnabled();
  await panel.getByLabel('結束日期').fill('2023-12-31');
  await expect(panel.getByRole('alert')).toHaveText('開始日期不能晚於結束日期');
  await expect(button).toBeDisabled();
});

test('the keyboard stays where it is when a download ends', async ({ page }) => {
  const panel = await fill(page, '&downloadStep=600', '2024-01-01', '2024-01-10');
  const start = panel.getByRole('button', { name: '下載' });
  const cancel = panel.getByRole('button', { name: '取消下載' });
  await start.click();
  await cancel.focus();
  await expect(panel.getByTestId('download-answer')).toContainText('已下載 240 根');
  await expect(start).toBeFocused();

  await start.click();
  const sample = page.getByTestId('load-sample');
  await sample.focus();
  await expect(cancel).toHaveCount(0);
  await expect(sample).toBeFocused();
});

test('a download from before the page loaded is shown and can be cancelled', async ({ page }) => {
  await page.goto('/?mock=1&downloadEarlier=1');
  const panel = page.getByTestId('download-panel');
  await expect(panel.getByTestId('download-progress')).toHaveText('已送出 7 次請求，目前：BTCUSDT-1h-2023-07.zip');
  await expect(panel.getByRole('button', { name: '下載中…' })).toBeDisabled();
  await panel.getByRole('button', { name: '取消下載' }).click();
  await expect(panel.getByTestId('download-answer')).toHaveText('先前的下載已經結束，有下載到的資料會在資料集清單裡');
  await expect(panel.getByRole('button', { name: '下載' })).toBeEnabled();
});

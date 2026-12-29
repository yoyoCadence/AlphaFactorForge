import { test, expect, type Page } from '@playwright/test';

// P14 — the backup itself is Rust's; the mock only answers.

async function open(page: Page, query = '') {
  await page.goto(`/?mock=1${query}`);
  const panel = page.getByTestId('backup-panel');
  await panel.locator('summary').click();
  return panel;
}

test('a backup says where it is, and the page stays usable meanwhile', async ({ page }) => {
  const panel = await open(page, '&backupStep=1500');
  await panel.getByRole('button', { name: '開始備份' }).click();
  await expect(panel.getByRole('button', { name: '備份中…' })).toBeDisabled();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('dataset-health')).toBeVisible();
  await expect(panel.getByTestId('backup-answer')).toHaveText(
    '已備份並檢查過（12.3 MB）：C:\\mock\\Downloads\\AlphaFactorForge-backup-20261224-120000 工作區資料夾裡有這些沒有備份：notes.txt',
  );
  await expect(panel.getByRole('button', { name: '開始備份' })).toBeEnabled();
});

test('a failure gives its reason and can be tried again', async ({ page }) => {
  const panel = await open(page, '&backupFail=1');
  await panel.getByRole('button', { name: '開始備份' }).click();
  await expect(panel.getByTestId('backup-answer')).toHaveText('備份失敗，沒有留下備份：mock: no space left on device');
  await expect(panel.getByRole('button', { name: '開始備份' })).toBeEnabled();
});

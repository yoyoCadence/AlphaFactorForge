import { test, expect, type Page } from '@playwright/test';

// UX-LAYOUT-001 — Run was about 1,550 px down the page. It stays in view now,
// with what it will run on and the last result.

const scrollTop = (page: Page) => page.locator('main').evaluate((main) => main.scrollTop);
const scrollTo = (page: Page, top: number) => page.locator('main').evaluate((main, y) => { main.scrollTop = y; }, top);

/** The bar ends at the window's edge, wherever the page is scrolled to. */
async function expectAtTheBottom(page: Page) {
  const box = (await page.getByTestId('run-bar').boundingBox())!;
  expect(Math.round(box.y + box.height)).toBe(page.viewportSize()!.height);
}

test('Run works from the top of the page, and the bar leads to the results', async ({ page }) => {
  await page.goto('/?mock=1');
  const bar = page.getByTestId('run-bar');
  await expect(bar.getByTestId('run-bar-setting')).toHaveText('還沒有資料：請先載入或選擇資料集');
  await expect(page.getByTestId('run-backtest')).toBeDisabled();
  await page.getByTestId('load-sample').click();
  await expect(bar.getByTestId('run-bar-setting')).toHaveText('SAMPLE · 1h · 600 根 ／ 未命名的策略');

  await scrollTo(page, 0);
  await page.getByTestId('run-backtest').focus();
  await page.keyboard.press('Enter');
  await expect(bar.getByTestId('run-bar-result')).toHaveText('淨報酬 14.48%最大回撤 8.28%交易數 11');
  expect(await scrollTop(page), 'focus in the bar does not scroll').toBe(0);
  await expectAtTheBottom(page);

  await expect(page.getByTestId('kpi-tiles')).not.toBeInViewport();
  await bar.getByRole('button', { name: '看結果' }).click();
  await expect(page.getByTestId('kpi-tiles')).toBeInViewport();
  await scrollTo(page, 100_000);
  await expectAtTheBottom(page);
});

test('the bar says when the result is old and why Run is off', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  const bar = page.getByTestId('run-bar');
  await expect(bar.getByTestId('run-bar-result')).toBeVisible();

  await page.getByTestId('holdout-toggle').check();
  await expect(bar.getByTestId('run-bar-stale')).toBeVisible();
  await expect(bar.getByTestId('run-bar-result')).toHaveCount(0);
  await expect(bar.getByRole('button', { name: '看結果' })).toHaveCount(0);
  await expect(bar.getByTestId('run-bar-setting')).toHaveText('SAMPLE · 1h · 600 根 ／ 未命名的策略 ／ 末 30% 為樣本外');

  await page.getByRole('button', { name: '程式碼' }).click();
  await page.getByLabel('進場條件 (entry)').fill('close >');
  await expect(bar.getByTestId('run-bar-setting')).toHaveText('策略設定有誤：請看「策略」區塊的說明');
  await expect(page.getByTestId('run-backtest')).toBeDisabled();
});

// Narrow windows wrap the bar into two lines.
for (const width of [1000, 420]) test(`the bar never covers the focused control, ${width} px wide`, async ({ page }) => {
  await page.setViewportSize({ width, height: 600 });
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('run-bar-result')).toBeVisible();
  await page.getByTestId('dataset-health').click();
  const covered: string[] = [];
  let seen = 0;
  for (let i = 0; i < 60; i++) {
    await page.keyboard.press('Tab');
    const found = await page.evaluate(() => {
      const active = document.activeElement!;
      if (!active.closest('main') || active.closest('.run-bar')) return null;
      const bar = document.querySelector('.run-bar')!.getBoundingClientRect();
      return { name: active.outerHTML.slice(0, 80), covered: active.getBoundingClientRect().bottom > bar.top + 1 };
    });
    if (found) seen += 1;
    if (found?.covered) covered.push(found.name);
  }
  expect(seen).toBeGreaterThan(30);
  expect(covered).toEqual([]);
});

test('a dataset stored with an unknown interval cannot run, and the bar says why', async ({ page }) => {
  // Imports refuse such a label; only an old workspace can hold one. Here the
  // sample's 1h is taken off the list instead.
  await page.route((url) => url.pathname === '/src/services/backtestRunner.ts', async (route) => {
    const response = await route.fetch();
    const code = await response.text();
    expect(code).toContain('"1h": 8760');
    await route.fulfill({ response, body: code.replace('"1h": 8760', '"1x": 8760') });
  });
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('run-bar-setting')).toHaveText('不支援週期「1h」，無法計算年化指標：請重新匯入這份資料');
  await expect(page.getByTestId('run-backtest')).toBeDisabled();
  await expect(page.getByTestId('candle-canvas')).toBeVisible();
});

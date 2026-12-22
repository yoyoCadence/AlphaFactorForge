import { test, expect, type Page } from '@playwright/test';

// FEAT-ROBUSTNESS-001 F2 — the reasons to distrust a result, above its numbers.
// The rules have their own unit tests; here each flag must read the right input.

const flag = (page: Page, id: string) => expect(page.getByTestId(`risk-${id}`));

test('each flag reads the backtest it stands above', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('risk-flags')).toHaveCount(0);
  await page.getByTestId('run-backtest').click();
  const flags = page.getByTestId('risk-flags').getByRole('listitem');
  await expect(flags).toHaveCount(5);
  const kpi = async (name: string, line = 0) => page.getByTestId(`kpi-${name}`).locator('dd').nth(line).innerText();
  await flag(page, 'trades').toContainText(`${await kpi('交易數')} 筆`);
  await flag(page, 'decay').toContainText('沒有開啟 Holdout');
  await page.getByTestId('all-metrics').locator('summary').click();
  const exposure = await page.getByTestId('all-metrics').getByRole('row', { name: '曝險' }).getByRole('cell').last().innerText();
  await flag(page, 'exposure').toContainText(`${exposure} 的 K 線有持倉`);

  // The stress test below reports the same share, rounded.
  await flag(page, 'luck').toContainText('變成虧損');
  await page.getByTestId('trade-stress').locator('summary').click();
  const share = parseFloat((await page.getByTestId('risk-luck').innerText()).match(/([\d.]+)%/)![1]);
  await expect(page.getByTestId('trade-stress-summary')).toContainText(`重抽後，${Math.round(share)}% 是虧損`);

  await page.getByTestId('help-risk-trades').click();
  await expect(page.getByRole('tooltip')).toContainText('全期少於 10 筆是紅燈');

  // With Holdout the second flag counts the out-of-sample trades.
  await page.getByTestId('holdout-toggle').check();
  await expect(page.getByTestId('risk-flags')).toHaveCount(0);
  await page.getByTestId('run-backtest').click();
  await flag(page, 'decay').toContainText(`樣本外只有 ${(await kpi('交易數', 2)).replace(/\D/g, '')} 筆交易`);
});

test('the parameter flag follows the sweep on screen', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  await flag(page, 'neighbours').toContainText('沒有參數掃描可以對照');

  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  const minimum = page.getByTestId('sweep-stability').getByRole('spinbutton');
  await minimum.fill('500');
  await flag(page, 'neighbours').toContainText('有鄰格的交易太少');
  await minimum.fill('1');
  // 快線 MA is 9, so its neighbours are 8 and 10.
  const values = await Promise.all([8, 9, 10].map(async (ma) => parseFloat((await page.getByTestId(`sweep-cell-${ma}`).innerText()).replace('−', '-'))));
  const [own, worst] = (await page.getByTestId('risk-neighbours').innerText()).match(/-?[\d.]+(?=%)/g)!.map(Number);
  expect(own).toBeCloseTo(values[1], 0);
  expect(worst).toBeCloseTo(Math.min(...values), 0);

  // A combination at the edge of the sweep, and one outside it.
  const fast = page.getByRole('spinbutton', { name: '快線 MA' }).first();
  await page.getByTestId('sweep-cell-5').click();
  await page.getByTestId('run-backtest').click();
  await flag(page, 'neighbours').toContainText('在掃描範圍的邊緣');
  await fast.fill('4');
  await page.getByTestId('run-backtest').click();
  await flag(page, 'neighbours').toContainText('目前的掃描沒有測過這組參數');

  // Changing the sweep's settings takes its result away.
  await page.getByTestId('sweep-metric').selectOption('sharpe');
  await flag(page, 'neighbours').toContainText('沒有參數掃描可以對照');
});

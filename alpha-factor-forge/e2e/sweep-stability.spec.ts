import { test, expect, type Page } from '@playwright/test';

// FEAT-ROBUSTNESS-001 S1 — next to the best combination, the sweep shows how bad
// its neighbours are and which combination has the best worst neighbour.

async function sweepSample(page: Page) {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-stability')).toBeVisible();
}

/** The value and trade count each heatmap cell shows. */
const cells = (page: Page) => page.getByRole('gridcell').evaluateAll((all) => all.map((cell) => {
  const [value, trades] = [...cell.children].map((line) => line.textContent ?? '');
  return { value: value === '—' ? null : parseFloat(value.replace('−', '-')), trades: Number(trades.replace(/\D/g, '')) };
}));

test('the most stable combination has the best worst neighbour, and can be applied', async ({ page }) => {
  await sweepSample(page);
  const minimum = page.getByTestId('sweep-stability').getByRole('spinbutton');
  await expect(minimum).toHaveValue('10');
  await minimum.fill('1');
  const values = (await cells(page)).map((cell) => cell.value!);
  const floors = values.map((_, i) => (i === 0 || i === values.length - 1 ? null : Math.min(...values.slice(i - 1, i + 2))));
  const stablest = floors.indexOf(Math.max(...floors.filter((floor) => floor !== null)));

  await page.getByTestId('sweep-show-floors').check();
  expect((await cells(page)).map((cell) => cell.value)).toEqual(floors);
  await expect(page.getByText('每格為它和鄰格中的最差值')).toBeVisible();
  // Both marks stay where they were.
  await expect(page.getByRole('gridcell').nth(values.indexOf(Math.max(...values))).getByTestId('sweep-best-marker')).toBeVisible();
  await expect(page.getByRole('gridcell').nth(stablest).getByTestId('sweep-stablest-marker')).toBeVisible();

  await page.getByTestId('apply-stablest').click();
  await expect(page.getByText(`已套用：快線MA=${stablest + 5}`)).toBeVisible();
  await expect(page.getByRole('gridcell').nth(stablest).getByTestId('sweep-applied-marker')).toBeVisible();
});

test('no stable combination is named without enough trades or neighbours', async ({ page }) => {
  await sweepSample(page);
  const stability = page.getByTestId('sweep-stability');
  await stability.getByRole('spinbutton').fill('500');
  await expect(stability).toContainText('沒有一組和它的鄰格都有 500 筆以上交易');
  await expect(page.getByTestId('apply-stablest')).toHaveCount(0);
  await expect(page.getByTestId('sweep-stablest-marker')).toHaveCount(0);
  await expect(page.getByTestId('apply-best')).toBeVisible(); // the sweep itself still stands

  await page.getByRole('group', { name: 'X 參數' }).getByLabel('迄').fill('6');
  await page.getByTestId('run-sweep').click();
  await expect(stability).toContainText('每個參數至少要掃 3 個值');
  await expect(stability).toContainText('在掃描範圍的邊緣，外側沒有測過');
});

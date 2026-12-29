import { test, expect, type Page } from '@playwright/test';

// FEAT-DATA-ENTRY-001 — candles come in as a file or pasted text, the page says
// what it understood before storing anything, and stored data says whether it is
// complete and filed under the right interval.

const HOUR = 3_600_000;
const T0 = Date.UTC(2024, 0, 1);
const bar = (i: number) => {
  const close = 100 + 5 * Math.sin(i / 4);
  return [close - 0.5, close + 1, close - 1, close, 10 + i].map((value) => value.toFixed(4));
};
const csv = (header: string, count: number, stepMs: number, skip: number[] = []) =>
  [header, ...Array.from({ length: count }, (_, i) => i).filter((i) => !skip.includes(i)).map((i) => [T0 + i * stepMs, ...bar(i)].join(','))].join('\n');
const open = (page: Page, name: string, text: string) =>
  page.getByTestId('import-file').setInputFiles({ name, mimeType: 'text/csv', buffer: Buffer.from(text) });

test('a CSV file is described, imported and can be backtested', async ({ page }) => {
  await page.goto('/?mock=1');
  await open(page, 'BTCUSDT-1h-2024-01.csv', csv('open_time,open,high,low,close,volume', 60, HOUR, [20, 21, 40]));
  await expect(page.getByTestId('import-file-name')).toHaveText('BTCUSDT-1h-2024-01.csv');
  const preview = page.getByTestId('import-preview');
  await expect(preview).toContainText('CSV · 57 根 · 週期 1h · 2024-01-01 00:00 → 2024-01-03 11:00 UTC');
  await expect(preview).toContainText('缺 3 根（2 處）');
  await expect(page.getByTestId('import-symbol')).toHaveValue('BTCUSDT');

  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('status-message')).toContainText('已匯入 57 根 K 線（BTCUSDT · 1h）');
  await expect(page.getByLabel('資料集', { exact: true })).toContainText('BTCUSDT · 1h · 57 根');
  await expect(page.getByTestId('import-file-name')).toHaveCount(0); // ready for the next one
  await expect(page.getByTestId('dataset-health')).toContainText('來源 csv');
  await expect(page.getByTestId('dataset-health')).toContainText('缺 3 根（2 處）');
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
});

test('unknown column names are asked for, not guessed', async ({ page }) => {
  await page.goto('/?mock=1');
  await open(page, 'data.csv', csv('when,first,top,bottom,last,qty', 30, HOUR));
  await expect(page.getByTestId('import-problem')).toHaveText('請指定欄位：時間、開盤價、最高價、最低價、收盤價、成交量');
  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('status-error')).toContainText('請指定欄位');

  const choose = async (names: string[]) => {
    for (const [i, field] of ['time', 'open', 'high', 'low', 'close', 'volume'].entries()) {
      await page.getByTestId(`import-column-${field}`).selectOption({ label: names[i] });
    }
  };
  // High and low swapped: impossible bars, named by their line.
  await choose(['when', 'first', 'bottom', 'top', 'last', 'qty']);
  await expect(page.getByTestId('import-problem')).toHaveText('第 2 行：最高價低於最低價');
  await choose(['when', 'first', 'top', 'bottom', 'last', 'qty']);
  await expect(page.getByTestId('import-problem')).toHaveCount(0);
  await page.getByTestId('import-symbol').fill('  MINE  ');
  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('status-message')).toContainText('已匯入 30 根 K 線（MINE · 1h）');
});

test('the interval comes from the timestamps, and a wrong label is refused', async ({ page }) => {
  await page.goto('/?mock=1');
  const candles = Array.from({ length: 30 }, (_, i) => {
    const [o, h, l, c, v] = bar(i).map(Number);
    return { t: T0 + i * 24 * HOUR, o, h, l, c, v };
  });
  const paste = page.getByLabel('K 線資料');
  await paste.fill(JSON.stringify({ symbol: 'LABEL', interval: '1h', candles }));
  await expect(page.getByTestId('import-preview')).toHaveCount(0);
  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('status-error')).toContainText('標示的週期是 1h，但 K 線間隔是 1d');
  await expect(page.getByLabel('資料集', { exact: true })).not.toContainText('LABEL');

  // Without a label it used to become 1h; daily bars are now filed as daily.
  await paste.fill(JSON.stringify({ symbol: 'LABEL', candles }));
  await expect(page.getByTestId('import-preview')).toContainText('週期 1d');
  await page.getByTestId('import-submit').click();
  await expect(page.getByLabel('資料集', { exact: true })).toContainText('LABEL · 1d · 30 根');
  await expect(page.getByTestId('dataset-health')).toContainText('沒有缺漏');
  await expect(paste).toHaveValue('');
});

// RAW-SPLIT-GUARD-001: the steps of QUICKUSDT in July 2023, one token into 1,000.
test('a split is named before the import, with the dataset and above the result', async ({ page }) => {
  const DAY = 24 * HOUR;
  const steps = Array.from({ length: 60 }, (_, i) => {
    const prices = bar(i).slice(0, 4).map((value) => Number(value) / (i < 40 ? 1 : 1000));
    return [T0 + i * DAY, ...prices, 10].join(',');
  });
  await page.goto('/?mock=1');
  await open(page, 'QUICKUSDT-1d.csv', ['open_time,open,high,low,close,volume', ...steps].join('\n'));
  const warning = /2024-02-10 00:00 UTC 價格從 [\d.]+ 跳到 0\.\d+。這像是分割或換幣/;
  await expect(page.getByTestId('import-preview')).toContainText(warning);
  await page.getByTestId('import-submit').click();
  await expect(page.getByTestId('dataset-health')).toContainText(warning);
  await expect(page.getByTestId('dataset-health')).not.toContainText('沒有缺漏');
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('result-data-warnings')).toContainText(warning);

  // Ordinary bars: nothing to say.
  await page.getByTestId('load-sample').click();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
  await expect(page.getByTestId('result-data-warnings')).toHaveCount(0);
});

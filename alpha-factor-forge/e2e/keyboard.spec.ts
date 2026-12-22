import { test, expect, type Page } from '@playwright/test';

// A11Y-SEMANTICS-001 — the parts of the workspace that used to need a mouse, and
// the names assistive technology reads.

/** Form controls and buttons whose name is missing or has no words in it. */
const unnamed = (page: Page) => page.evaluate(() =>
  [...document.querySelectorAll<HTMLElement>('button, input, select, textarea, summary, [tabindex]')]
    .filter((control) => {
      const { labels } = control as HTMLInputElement;
      const own = control.matches('button, summary, [role="gridcell"]') ? control.textContent : '';
      const name = control.getAttribute('aria-label') || [...(labels ?? [])].map((label) => label.textContent).join('') || own;
      return !/[\p{L}\p{N}]/u.test(name ?? '');
    })
    .map((control) => control.outerHTML.slice(0, 160)));

/** Names shared by several visible buttons, which a list of buttons cannot tell apart. */
const repeatedButtons = (page: Page) => page.evaluate(() => {
  const names = [...document.querySelectorAll<HTMLElement>('button')].map((button) => button.getAttribute('aria-label') ?? button.textContent!.trim());
  return [...new Set(names.filter((name, i) => names.indexOf(name) !== i))];
});

test('every control has its own name', async ({ page }) => {
  await page.goto('/?mock=1&seedHistory=1');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('ALPHAFACTORFORGE');
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('candle-canvas')).toBeVisible();
  for (const id of ['sweep', 'results-explorer', 'research-history', 'discovery']) {
    const toggle = page.getByTestId(`${id}-toggle`);
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  }
  await page.getByTestId('sweep-2d').check();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-best-marker')).toBeVisible();
  await page.getByTestId('replay-toggle').check();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
  for (const mode of ['params', 'blocks', 'code']) {
    await page.getByTestId(`strategy-mode-${mode}`).click();
    expect(await unnamed(page), mode).toEqual([]);
  }
  // Each rule list names its own rows, so 「刪除第 1 條」 may appear once per list.
  await page.getByTestId('strategy-mode-params').click();
  expect(await repeatedButtons(page)).toEqual([]);
});

test('a history row can be picked from the keyboard', async ({ page }) => {
  await page.goto('/?mock=1&seedHistory=1');
  await page.getByTestId('results-explorer-toggle').click();
  const second = page.locator('tr[data-testid^="results-explorer-record-"]').nth(1);
  const pick = second.getByRole('button', { name: /^查看驗證紀錄 #\d+$/ });
  await expect(pick).toHaveAttribute('aria-pressed', 'false');
  await pick.focus();
  await page.keyboard.press('Enter');
  await expect(pick).toHaveAttribute('aria-pressed', 'true');
  await expect(pick).toBeFocused();
  await expect(page.getByTestId('results-explorer-record-detail')).toContainText(`驗證紀錄 ${await pick.textContent()}`);
});

test('a sweep combo can be chosen from the keyboard', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('sweep-2d').check();
  await page.getByTestId('run-sweep').click();
  const best = page.getByRole('gridcell').filter({ has: page.getByTestId('sweep-best-marker') });
  await expect(best).toBeVisible();

  // One stop in the tab order, on the best combo until another is chosen.
  const grid = page.getByRole('grid', { name: '參數掃描結果' });
  await expect(grid.locator('[tabindex="0"]')).toHaveCount(1);
  await expect(best).toHaveAttribute('tabindex', '0');
  await best.focus();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowDown');
  const chosen = grid.locator(':focus');
  await expect(chosen).toHaveAttribute('data-testid', 'sweep-cell-6-22'); // second column, second row
  await expect(grid.locator('[tabindex="0"]')).toHaveCount(1);
  expect(await chosen.evaluate((cell) => getComputedStyle(cell).outlineStyle), 'the focused cell must be visible').toBe('solid');

  await page.keyboard.press('Space');
  await expect(chosen).toHaveAttribute('aria-selected', 'true');
  await expect(grid.getByTestId('sweep-applied-marker')).toHaveCount(1);
  await expect(page.getByTestId('applied-fastMA').getByRole('spinbutton')).toHaveValue('6');
  await expect(page.getByTestId('applied-slowMA').getByRole('spinbutton')).toHaveValue('22');
});

test('errors inside a section are announced', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('strategy-section').getByLabel('快線 MA').fill('-3');
  await expect(page.getByRole('alert').filter({ has: page.getByTestId('strategy-issues') })).toBeVisible();
});

test('the candle chart can be read, panned and zoomed from the keyboard', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  const chart = page.getByRole('slider', { name: 'K 線圖讀數位置' });
  const shown = page.getByTestId('chart-zoom-status');
  const bar = async () => Number(await chart.getAttribute('aria-valuenow'));
  await expect(shown).toHaveAttribute('data-window-start', '100'); // the latest 500 of 600 bars

  await chart.focus();
  expect(await bar()).toBe(600);
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Shift+ArrowLeft');
  expect(await bar()).toBe(589);
  await expect(page.getByTestId('bar-info')).toContainText('第 589 根（游標）');
  // The spoken text, the crosshair and the readout below the chart agree.
  const close = /收 ([\d.]+)$/.exec((await chart.getAttribute('aria-valuetext'))!)![1];
  await expect(page.getByTestId('crosshair-value')).toHaveText(close);
  await expect(page.getByTestId('bar-info')).toContainText(`收 ${close}`);

  // Zooming keeps the bar; moving past the edge brings older bars into view.
  await page.keyboard.press('+');
  await expect(shown).toContainText('顯示 400 根');
  expect(await bar()).toBe(589);
  await page.keyboard.press('Home');
  expect(await bar()).toBe(1);
  await expect(shown).toHaveAttribute('data-window-start', '0');
  await expect(page.getByTestId('chart-crosshair')).toBeVisible();
  await page.keyboard.press('End');
  await expect(shown).toHaveAttribute('data-window-end', '599');
  await page.keyboard.press('-');
  await expect(page.getByTestId('chart-zoom-reset')).toBeDisabled();

  await page.keyboard.press('Tab');
  await expect(page.getByTestId('chart-crosshair')).toHaveCount(0);
});

test('the keyboard cannot reach bars beyond the replay cursor', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('replay-toggle').check();
  await page.getByTestId('replay-cursor').fill('300');
  const chart = page.getByRole('slider', { name: 'K 線圖讀數位置' });
  await expect(chart).toHaveAttribute('aria-valuemax', '301');
  await chart.focus();
  for (const key of ['End', 'ArrowRight', 'Shift+ArrowRight', '+', 'ArrowRight']) {
    await page.keyboard.press(key);
    await expect(chart).toHaveAttribute('aria-valuenow', '301');
    await expect(page.getByTestId('bar-info')).toContainText('第 301 根（游標）');
    await expect(page.getByTestId('chart-zoom-status')).toHaveAttribute('data-window-end', '300');
  }
});

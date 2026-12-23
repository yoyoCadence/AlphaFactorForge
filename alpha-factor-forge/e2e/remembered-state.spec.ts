import { test, expect, type Page } from '@playwright/test';

// FEAT-UI-STATE-001 — the workspace opens as it was left. The mock keeps the
// saved text in one global; here that global lives in the tab's session storage,
// so it survives a reload. The native smoke checks the same through SQLite.

const saved = (page: Page) => page.evaluate(() => JSON.parse(sessionStorage.getItem('ui') ?? '{}') as Record<string, unknown>);

async function openWith(page: Page, text: string | null): Promise<void> {
  await page.addInitScript((initial) => {
    if (initial !== null && sessionStorage.getItem('ui') === null) sessionStorage.setItem('ui', initial);
    Object.defineProperty(globalThis, '__mockUiState', {
      get: () => sessionStorage.getItem('ui'),
      set: (state: string) => sessionStorage.setItem('ui', state),
    });
  }, text);
  await page.goto('/?mock=1&seedHistory=1');
}

test('a restart brings back the draft, its source, Holdout, overlays and open sections', async ({ page }) => {
  await openWith(page, null);
  const strategy = page.getByTestId('strategy-section');
  const library = page.getByTestId('strategy-library-select');
  const first = await library.locator('option').nth(2).getAttribute('value');
  await library.selectOption(first);
  await page.getByTestId('load-strategy').click();
  await strategy.getByLabel('手續費 %').fill('0.0036944444444444438');
  await page.getByTestId('strategy-name').fill('Draft');
  await page.getByTestId('holdout-toggle').check();
  await page.getByRole('checkbox', { name: 'EMA', exact: true }).check();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('results-explorer-toggle').click();
  await expect.poll(async () => (await saved(page)).resultsOpen).toBe(true);

  await page.reload();
  await expect(page.getByTestId('strategy-name')).toHaveValue('Draft');
  await expect(strategy.getByLabel('手續費 %')).toHaveValue('0.0036944444444444438');
  await expect(page.getByTestId('holdout-toggle')).toBeChecked();
  await expect(page.getByRole('checkbox', { name: 'EMA', exact: true })).toBeChecked();
  await expect(page.getByTestId('run-sweep')).toBeVisible();
  await expect(page.getByTestId('results-explorer-toggle')).toHaveAttribute('aria-expanded', 'true');
  await expect(page.getByTestId('discovery-toggle')).toHaveAttribute('aria-expanded', 'false');

  // Still a new version of the strategy it came from, not an unrelated one.
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('save-result')).toHaveText('另存新版本');
});

test('the default strategy can be chosen again, and is then what a restart shows', async ({ page }) => {
  await openWith(page, null);
  const fast = page.getByTestId('strategy-section').getByLabel('快線 MA');
  const fill = page.getByTestId('strategy-section').getByLabel('成交價');
  await expect(fill).toHaveValue('nextOpen');
  await fast.fill('14');
  await fill.selectOption('當根收盤');
  await page.getByTestId('strategy-name').fill('Draft');
  await expect.poll(async () => (await saved(page)).strategyName).toBe('Draft');
  await page.getByTestId('strategy-library-select').selectOption('預設策略');
  await page.getByTestId('load-strategy').click();
  await expect(fast).toHaveValue('9');
  await expect(fill).toHaveValue('nextOpen');
  await expect(page.getByTestId('strategy-name')).toHaveValue('');
  await expect.poll(async () => (await saved(page)).strategyName).toBe('');
  expect((await saved(page)).strategy).toMatchObject({ fastMA: 9 });
});

for (const [name, text, holdout] of [
  ['a dataset that is gone and a damaged draft', JSON.stringify({ datasetId: 987_654, strategy: { fastMA: 'x' }, holdout: true }), true],
  ['a text that is not JSON', '{ not json', false],
] as const) {
  test(`${name} does not stop the start`, async ({ page }) => {
    await openWith(page, text);
    await expect(page.getByTestId('run-backtest')).toBeEnabled({ timeout: 20_000 });
    await expect(page.getByTestId('holdout-toggle')).toBeChecked({ checked: holdout });
    await expect(page.getByTestId('strategy-section').getByLabel('快線 MA')).toHaveValue('9');
  });
}

test('a state that breaks every start can be dropped from the crash screen', async ({ page }) => {
  await page.route((url) => url.pathname === '/src/components/BacktestPanel.tsx', (route) => route.fulfill({
    contentType: 'application/javascript',
    body: `import { useRemembered } from '/src/components/RememberedState.tsx';
      export function BacktestPanel() {
        const [open] = useRemembered('sweepOpen');
        if (open) throw new Error('injected state failure');
        return 'started';
      }`,
  }));
  await openWith(page, JSON.stringify({ sweepOpen: true }));
  await expect(page.getByTestId('app-error')).toBeVisible({ timeout: 20_000 });
  await page.getByTestId('app-error-reload').click();
  await expect(page.getByTestId('app-error-detail')).toContainText('injected state failure');
  await page.getByTestId('app-error-reset').click();
  await expect(page.locator('.app-workspace')).toHaveText('started');
  await expect(page.getByTestId('app-error')).toHaveCount(0);
});

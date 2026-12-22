import { test, expect } from '@playwright/test';

// RUNNER-UI-001b-2 — the discovery runner panel, driven by the DEV-only mock
// runner. The mock emits REAL `discovery-event-v1` wire payloads (camelCase,
// omitted optionals, explicit null score on gate failure) through the same
// subscription functions production uses, and parses them with the production
// parsers — so these specs exercise the whole chain, not a convenient shape.
//
// Rule-level coverage lives in src/tauri-client/events.test.ts (parsers,
// throttle) and src/services/discoveryRunConfig.test.ts (envelope admission).

test('starts a run, streams progress and results, and reaches a terminal status', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/?mock=1&discoveryStep=30', { waitUntil: 'domcontentloaded' });

  const start = page.getByTestId('discovery-start');
  await page.getByTestId('discovery-toggle').click();
  // No dataset yet: there is no dataset identity to put in the envelope.
  await expect(start).toBeDisabled();

  await page.getByTestId('load-sample').click();
  await expect(start).toBeEnabled({ timeout: 20_000 });

  // Default axis is fastMA 5..11 step 3 -> 5, 8, 11.
  await expect(page.getByTestId('discovery-combos')).toContainText('候選 3 組');

  await start.click();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 3/3', { timeout: 30_000 });
  await expect(page.getByTestId('discovery-status')).toContainText('已完成');

  // One row per candidate, newest first, and the gate-failed candidate shows no
  // score rather than a zero.
  await expect(page.getByTestId('discovery-result-0')).toBeVisible();
  await expect(page.getByTestId('discovery-result-1')).toBeVisible();
  await expect(page.getByTestId('discovery-result-2')).toBeVisible();
  await expect(page.getByTestId('discovery-result-1')).toContainText('未通過');
  await expect(page.getByTestId('discovery-result-1')).toContainText('—');
  await expect(page.getByTestId('discovery-result-0')).toContainText('通過');
  await expect(page.getByTestId('discovery-best')).toBeVisible();

  // A terminal run releases the controls: no pause/resume/cancel, and Start is
  // available again.
  await expect(page.getByTestId('discovery-pause')).toBeDisabled();
  await expect(page.getByTestId('discovery-cancel')).toBeDisabled();
  await expect(start).toBeEnabled();
  await expect(page.getByTestId('discovery-stale')).toHaveCount(0);
  await expect(page.getByTestId('discovery-error')).toHaveCount(0);
});

test('pause and resume follow the run status, and cancel ends it', async ({ page }) => {
  test.setTimeout(90_000);
  // A slow step keeps the run observably in flight between transitions.
  await page.goto('/?mock=1&discoveryStep=400', { waitUntil: 'domcontentloaded' });

  await page.getByTestId('discovery-toggle').click();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });
  await page.getByTestId('discovery-start').click();
  await expect(page.getByTestId('discovery-status')).toContainText('執行中');

  await page.getByTestId('discovery-pause').click();
  await expect(page.getByTestId('discovery-status')).toContainText('已暫停');
  // Controls mirror the status: pause is gone, resume is offered.
  await expect(page.getByTestId('discovery-pause')).toBeDisabled();
  await expect(page.getByTestId('discovery-resume')).toBeEnabled();
  await expect(page.getByTestId('discovery-start')).toBeDisabled();

  await page.getByTestId('discovery-resume').click();
  await expect(page.getByTestId('discovery-status')).toContainText('執行中');
  await expect(page.getByTestId('discovery-resume')).toBeDisabled();

  await page.getByTestId('discovery-cancel').click();
  await expect(page.getByTestId('discovery-status')).toContainText('已取消');
  await expect(page.getByTestId('discovery-cancel')).toBeDisabled();
  await expect(page.getByTestId('discovery-start')).toBeEnabled();
});

test('adopts a run that already exists instead of relying on remembered state', async ({ page }) => {
  test.setTimeout(60_000);
  // Startup recovery turns an orphaned run into `paused`; the mock pre-creates
  // exactly that state before the panel mounts.
  await page.goto('/?mock=1&discoveryRun=paused', { waitUntil: 'domcontentloaded' });

  // Adopted from getActiveRun() — the database read, not an event.
  await expect(page.getByTestId('discovery-status')).toContainText('已暫停');
  await page.getByTestId('discovery-toggle').click();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 1/4');
  // Start must stay unavailable while a non-terminal run exists, even before any
  // dataset is loaded in this window.
  await expect(page.getByTestId('discovery-start')).toBeDisabled();
  await expect(page.getByTestId('discovery-resume')).toBeEnabled();

  // Re-querying the database is always available and does not disturb the state.
  await page.getByTestId('discovery-refresh').click();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 1/4');
  await expect(page.getByTestId('discovery-status')).toContainText('已暫停');
});

// PR #102 review finding 2: `DiscoveryRunner::start` emits its first progress
// event and spawns the coordinator BEFORE it returns the run id, so a short run
// can emit results — even finish — while the panel is still awaiting the command.
// A snapshot restores counts, but no command returns result history, so those
// rows are unrecoverable if they are dropped. The default timer pacing hides this
// ordering; this knob reproduces it.
test('keeps every result emitted before the run id was known', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1&discoveryEmitBeforeStart=1', { waitUntil: 'domcontentloaded' });

  await page.getByTestId('discovery-toggle').click();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });
  await page.getByTestId('discovery-start').click();

  // The whole run happened before `start` resolved; not one candidate may be lost.
  await expect(page.getByTestId('discovery-result-0')).toBeVisible();
  await expect(page.getByTestId('discovery-result-1')).toBeVisible();
  await expect(page.getByTestId('discovery-result-2')).toBeVisible();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 3/3');
  await expect(page.getByTestId('discovery-status')).toContainText('已完成');
  await expect(page.getByTestId('discovery-stale')).toHaveCount(0);
});

// PR #102 review finding 3: a rejected subscription used to leak the channels
// that had already registered and appear only as an unhandled rejection.
test('a failed event subscription is reported and the panel stays usable', async ({ page }) => {
  test.setTimeout(60_000);
  const consoleErrors: string[] = [];
  page.on('pageerror', (error) => consoleErrors.push(String(error)));
  // The result channel registers second, so the progress channel has already
  // resolved when this one rejects — the partial-success case.
  await page.goto('/?mock=1&discoveryRun=paused&discoverySubscribeFail=result', { waitUntil: 'domcontentloaded' });

  await page.getByTestId('discovery-toggle').click();
  await expect(page.getByTestId('discovery-error')).toContainText('事件訂閱失敗');
  await expect(page.getByTestId('discovery-stale')).toBeVisible();

  // The database is still readable, so the panel is blind rather than broken:
  // adoption and re-query both still work.
  await expect(page.getByTestId('discovery-status')).toContainText('已暫停');
  await page.getByTestId('discovery-refresh').click();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 1/4');
  expect(consoleErrors).toEqual([]);
});

// NUMERIC-SWEEP-001: 0..1.9 step 0.1 is 20 values. The panel used to preview
// and run 19, because the computed last value was just above 1.9.
test('a fractional sweep previews and runs its maximum', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1&discoveryStep=5', { waitUntil: 'domcontentloaded' });

  await page.getByTestId('discovery-toggle').click();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });

  await page.getByTestId('discovery-axis-key').selectOption('slPct');
  const scope = page.getByTestId('discovery-axis-key').locator('xpath=ancestor::section[1]');
  await scope.getByLabel('起').fill('0');
  await scope.getByLabel('迄').fill('1.9');
  await scope.getByLabel('間距').fill('0.1');
  await expect(page.getByTestId('discovery-combos')).toContainText('候選 20 組');

  await page.getByTestId('discovery-start').click();
  await expect(page.getByTestId('discovery-progress')).toContainText('完成 20/20', { timeout: 30_000 });
  await expect(page.getByTestId('discovery-error')).toHaveCount(0);
});

test('an invalid axis is rejected in the panel before any run is created', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1', { waitUntil: 'domcontentloaded' });

  await page.getByTestId('discovery-toggle').click();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });

  // A fractional bound on an integer axis: the shared admission parser rejects
  // it, so no command is called and no run appears.
  const scope = page.getByTestId('discovery-axis-key').locator('xpath=ancestor::section[1]');
  await scope.getByLabel('迄').fill('11.5');
  await page.getByTestId('discovery-start').click();

  await expect(page.getByTestId('discovery-error')).toContainText('integer axis');
  await expect(page.getByTestId('discovery-progress')).toHaveCount(0);
  await expect(page.getByTestId('discovery-status')).toHaveCount(0);
});

// FEAT-DISCOVERY-UI-001 — several axes, the progress bar, and the way from a
// result to its record.
test('two axes multiply, skip unreasonable pairs, and respect the limit', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1&discoveryStep=300', { waitUntil: 'domcontentloaded' });
  await page.getByTestId('discovery-toggle').click();
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });
  const combos = page.getByTestId('discovery-combos');
  const second = page.getByRole('group', { name: '參數軸 2' });

  // The new axis holds the strategy's own value, so the count stays.
  await page.getByTestId('discovery-add-axis').click();
  await expect(second.getByTestId('discovery-axis-key')).toHaveValue('slowMA');
  await expect(second.getByLabel('起')).toHaveValue('21');
  await expect(combos).toHaveText('候選 3 組');
  // A parameter can be swept by one axis only.
  await expect(second.locator('option[value="fastMA"]')).toHaveAttribute('disabled', '');

  // 5, 8, 11 with 8, 11, 14: 5 pairs with 8, 11, 14; 8 with 11, 14; 11 with 14.
  await second.getByLabel('起').fill('8');
  await second.getByLabel('迄').fill('14');
  await second.getByLabel('間距').fill('3');
  await expect(combos).toContainText('候選 6 組（略過 3 組');

  await page.getByTestId('discovery-start').click();
  const bar = page.getByRole('progressbar', { name: '探索進度' });
  await expect(bar).toHaveAttribute('aria-valuemax', '6');
  // Paused part-way, the filled part is the finished share.
  await expect(bar).not.toHaveAttribute('aria-valuenow', '0');
  await page.getByTestId('discovery-pause').click();
  await expect(page.getByTestId('discovery-status')).toContainText('已暫停');
  const done = Number(await bar.getAttribute('aria-valuenow'));
  expect(done).toBeLessThan(6);
  const [filled, whole] = await bar.evaluate((el) => [el.firstElementChild!.getBoundingClientRect().width, el.clientWidth]);
  expect(filled / whole).toBeCloseTo(done / 6, 2);
  await page.getByTestId('discovery-resume').click();
  await expect(bar).toHaveAttribute('aria-valuenow', '6');

  // 7 × 50 is over the limit of 256: nothing starts.
  await second.getByLabel('迄').fill('107');
  await second.getByLabel('間距').fill('2');
  await page.getByRole('group', { name: '參數軸 1' }).getByLabel('間距').fill('1');
  await expect(combos).toHaveText('組合數 350，超過上限 256');
  await page.getByTestId('discovery-start').click();
  await expect(page.getByTestId('discovery-error')).toContainText('超過上限 256');
  await expect(page.getByTestId('discovery-status')).toContainText('已完成');

  await page.getByRole('button', { name: '移除參數軸 1' }).click();
  await expect(page.getByRole('group', { name: /參數軸/ })).toHaveCount(1);
  await expect(page.getByTestId('discovery-axis-key')).toHaveValue('slowMA');
  await expect(page.getByRole('group', { name: '參數軸 1' }).getByLabel('迄')).toHaveValue('107');
});

test('a result opens its validation record, even when the filters hide it', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1&seedHistory=1&discoveryStep=5', { waitUntil: 'domcontentloaded' });
  // The explorer already holds an older list, filtered to passed records.
  await page.getByTestId('results-explorer-toggle').click();
  await page.getByTestId('results-explorer-filter-gate').check();
  await page.getByTestId('results-explorer-view-summaries').click();
  await page.getByTestId('discovery-toggle').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });
  await page.getByTestId('discovery-start').click();
  await expect(page.getByTestId('discovery-status')).toContainText('已完成');

  const detail = page.getByTestId('results-explorer-record-detail');
  const run = (await page.getByTestId('discovery-status').innerText()).match(/#\d+/)![0];
  await page.getByRole('button', { name: '開啟候選 #0 的驗證紀錄' }).press('Enter');
  await expect(detail).toContainText('策略 #1000');
  await expect(detail).toContainText(`探索 ${run}`);
  await expect(detail).toBeFocused();
  await expect(detail).toBeInViewport();
  await expect(page.getByTestId('results-explorer-stale-selection')).toHaveCount(0);

  await page.getByTestId('discovery-result-1').click();
  await expect(detail).toContainText('策略 #1001');
  await expect(page.getByTestId('results-explorer-stale-selection')).toBeVisible();

  // The same one again, after scrolling away.
  await page.getByTestId('load-sample').scrollIntoViewIfNeeded();
  await page.getByTestId('discovery-result-1').click();
  await expect(detail).toBeInViewport();
  await expect(detail).toBeFocused();
});

test('a result whose record cannot be read says so, and opens when asked again', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/?mock=1&seedHistory=1&discoveryStep=5&explorerFailOnce=1', { waitUntil: 'domcontentloaded' });
  await page.getByTestId('discovery-toggle').click();
  await expect(page.getByTestId('discovery-start')).toBeEnabled({ timeout: 20_000 });
  await page.getByTestId('discovery-start').click();
  await expect(page.getByTestId('discovery-status')).toContainText('已完成');

  // The explorer is closed; the request opens it.
  await page.getByTestId('discovery-result-2').click();
  await expect(page.getByTestId('results-explorer-error')).toContainText('read failed once');
  await expect(page.getByTestId('results-explorer-record-detail')).toHaveCount(0);
  await page.getByTestId('discovery-result-2').click();
  await expect(page.getByTestId('results-explorer-record-detail')).toContainText('策略 #1002');
  await expect(page.getByTestId('results-explorer-error')).toHaveCount(0);
});

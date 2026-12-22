import { test, expect } from '@playwright/test';

// Slice 5b-2 parameter-sweep UI flow: load sample -> expand sweep -> run ->
// heatmap with a highlighted best cell -> apply best (updates the strategy).
//
// Runs against the Vite dev app with the in-memory mock data client (?mock=1).
// Does NOT exercise real Tauri/Rust/SQLite — that stays in cargo tests +
// `cargo tauri dev` smoke. The sweep engine itself is unit-tested in 5b-1.
test('parameter sweep runs, renders a heatmap, and applies the best combo', async ({ page }) => {
  await page.goto('/?mock=1');

  // seed a dataset (600 sample candles) through the mock client
  await page.getByTestId('load-sample').click();

  // the sweep section only appears once candles are loaded
  await page.getByTestId('sweep-toggle').click();

  // default 1-D config = fastMA 5..20 step 1 = 16 combos (pre-flight count)
  await expect(page.getByTestId('sweep-combos')).toContainText('組合數 16');

  // run the sweep -> best cell (★) + apply-best button appear
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-best-marker')).toBeVisible();
  await expect(page.getByTestId('apply-best')).toBeVisible();

  // applying the best combo surfaces the confirmation message + applied mark
  // ('已套用：' with the colon = the message card, not the '✓已套用' cell badge)
  await page.getByTestId('apply-best').click();
  await expect(page.getByText(/已套用：/)).toBeVisible();
  await expect(page.getByTestId('sweep-applied-marker')).toBeVisible();
});

// Slice 5b-3: any heatmap cell can be clicked to apply that combo, and the
// applied cell gets a ✓ highlight so the user sees which combo is on the strategy.
test('clicking a heatmap cell applies that combo and highlights it', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-best-marker')).toBeVisible();

  // click a specific (fastMA=7) cell -> applied highlight + confirmation
  await page.getByTestId('sweep-cell-7').click();
  await expect(page.getByTestId('sweep-applied-marker')).toBeVisible();
  await expect(page.getByText('已套用：快線MA=7')).toBeVisible();

  // the swept param is also highlighted in the strategy form (and reads the
  // applied value), so it's clear which variable the heatmap changed
  await expect(page.getByTestId('applied-fastMA')).toBeVisible();
  await expect(page.getByTestId('applied-fastMA').getByRole('spinbutton')).toHaveValue('7');
});

// Stale-result regression (PR #15 review): changing any sweep config after a
// completed run must clear the old heatmap / 套用最佳, forcing a rerun — so the
// visible controls can never describe a different sweep than the action acts on.
test('changing sweep config clears the previous result', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();

  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-best-marker')).toBeVisible();
  await expect(page.getByTestId('apply-best')).toBeVisible();

  // change the optimisation metric -> stale heatmap + apply-best must disappear
  await page.getByTestId('sweep-metric').selectOption('sharpe');
  await expect(page.getByTestId('sweep-best-marker')).toHaveCount(0);
  await expect(page.getByTestId('apply-best')).toHaveCount(0);
});

// BUG-001 (+ ultrareview follow-up): with Holdout on, the sweep must optimise on
// the IN-SAMPLE segment only (the out-of-sample tail is reserved for honest
// validation, not tuning). This RUNS the Holdout-on sweep end to end and asserts
// its winning combo differs from the full-period sweep on the same seeded data —
// so silently dropping the in-sample from/to wiring (while keeping the copy)
// would make the two equal and fail here. It also checks the scope note is
// reactive to the Holdout toggle.
test('sweep optimises in-sample only when holdout is on', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();

  // full-period sweep (holdout off): no scope note, capture the winning combo
  await expect(page.getByTestId('sweep-scope')).toHaveCount(0);
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('apply-best')).toBeVisible();
  const fullBest = ((await page.getByTestId('apply-best').textContent()) ?? '').trim();
  expect(fullBest).not.toEqual('');

  // enable holdout (default 30% out-of-sample) -> sweep announces the front 70%
  await page.getByTestId('holdout-toggle').check();
  await expect(page.getByTestId('sweep-scope')).toBeVisible();
  await expect(page.getByTestId('sweep-scope')).toContainText('僅樣本內');
  await expect(page.getByTestId('sweep-scope')).toContainText('70%');

  // actually RUN the in-sample sweep and capture its winning combo
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('apply-best')).toBeVisible();
  const inSampleBest = ((await page.getByTestId('apply-best').textContent()) ?? '').trim();

  // in-sample (front 70% of bars) must yield a different best than the full
  // period, proving the from/to range actually reached the sweep engine
  expect(inSampleBest).not.toEqual(fullBest);

  // reactive: turning holdout back off removes the in-sample scope note
  await page.getByTestId('holdout-toggle').uncheck();
  await expect(page.getByTestId('sweep-scope')).toHaveCount(0);
});

// BUG-SWEEP-BLUR-001 (2026-10-13 project review): leaving a number field without
// changing it is not an edit. NumberInput used to report its unchanged value on
// every blur, and the sweep treats any axis report as a config change — so
// clicking into an axis field and away again wiped a finished heatmap, and a
// click on a cell made from inside the field never landed (the blur unmounted
// the cell first). A real edit must still clear the result.
test('leaving a sweep axis field unchanged keeps the result; an edit still clears it', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('apply-best')).toBeVisible();

  const cells = page.locator('[data-testid^="sweep-cell-"]');
  await expect(cells).toHaveCount(16);

  // The X axis "from" field: the first number input of the sweep section.
  const sweepSection = page.locator('section').filter({ has: page.getByTestId('sweep-toggle') });
  const axisFrom = sweepSection.getByRole('spinbutton').first();
  await expect(axisFrom).toHaveValue('5');

  // focus, then leave by keyboard: nothing changed, so nothing is cleared
  await axisFrom.focus();
  await page.keyboard.press('Tab');
  await expect(axisFrom).toHaveValue('5');
  await expect(cells).toHaveCount(16);
  await expect(page.getByTestId('apply-best')).toBeVisible();

  // a click made while the field still has focus lands on the cell it aimed at
  await axisFrom.focus();
  await page.getByTestId('sweep-cell-7').click();
  await expect(page.getByText('已套用：快線MA=7')).toBeVisible();
  await expect(cells).toHaveCount(16);

  // a real edit is still an edit
  await axisFrom.fill('6');
  await expect(cells).toHaveCount(0);
  await expect(page.getByTestId('apply-best')).toHaveCount(0);
});

// Same root cause, strategy form side: a field the sweep applied keeps its mark
// until it is actually hand-edited, not merely focused.
test('leaving a sweep-applied strategy field unchanged keeps its applied mark', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();
  await page.getByTestId('run-sweep').click();
  await expect(page.getByTestId('sweep-best-marker')).toBeVisible();
  await page.getByTestId('sweep-cell-7').click();

  const applied = page.getByTestId('applied-fastMA');
  await expect(applied).toBeVisible();
  await applied.getByRole('spinbutton').focus();
  await page.keyboard.press('Tab');
  await expect(applied).toBeVisible();
  await expect(applied.getByRole('spinbutton')).toHaveValue('7');

  // a hand edit drops the mark, as before
  await applied.getByRole('spinbutton').fill('8');
  await expect(page.getByTestId('applied-fastMA')).toHaveCount(0);
});

// FEAT-CHART-AXES-001: a metric with a break-even point is shaded away from it
// in both directions, so losing combos can never carry the "good" colour.
test('the heatmap separates losing combos from winning ones by colour', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await page.getByTestId('sweep-toggle').click();

  const sweep = async (metric: string) => {
    await page.getByTestId('sweep-metric').selectOption(metric);
    await page.getByTestId('run-sweep').click();
    await expect(page.getByTestId('sweep-best-marker')).toBeVisible();
    return page.locator('[data-testid^="sweep-cell-"]').evaluateAll((cells) => cells.map((cell) => ({
      value: parseFloat(cell.firstElementChild!.textContent!),
      fill: getComputedStyle(cell).backgroundColor.match(/\d+/g)!.map(Number),
    })));
  };

  const cells = await sweep('net');
  const legend = page.getByTestId('sweep-heat-legend');
  await expect(legend).toContainText('低於 0');
  const [down, , up] = await legend.locator('span').evaluateAll((swatches) =>
    swatches.map((swatch) => getComputedStyle(swatch).backgroundColor.match(/\d+/g)!.map(Number)));
  const distance = (a: number[], b: number[]) => Math.hypot(...a.map((v, i) => v - b[i]));
  const strongest = Math.max(...cells.map((cell) => Math.abs(cell.value)));
  const clear = cells.filter((cell) => Math.abs(cell.value) > strongest * 0.3);
  expect(clear.some((cell) => cell.value > 0) && clear.some((cell) => cell.value < 0), 'the sample must hold both signs').toBe(true);
  for (const cell of clear) {
    const towardUp = distance(cell.fill, up) < distance(cell.fill, down);
    expect(towardUp, `${cell.value}% drawn as ${cell.fill}`).toBe(cell.value > 0);
  }

  await sweep('pf');
  await expect(legend).toContainText('低於 1');
  await sweep('winRate');
  await expect(legend).toHaveCount(0);
  await expect(page.getByText('顏色越強烈越佳（勝率）')).toBeVisible();
});

// PERF-CHART-BRIDGE-001 native acceptance: the chart window gets its candles and
// later changes through the installed Rust event plugin.
import path from 'node:path';
import { expect } from '@playwright/test';
import { nativeConsoleObserver } from './native-console-observations.mjs';
import { importDailyBars } from './native-metrics-smoke.mjs';

/** Expects a selected dataset of `bars` daily bars; leaves it selected. */
export async function verifyChartWindow(page, context, artifactDirectory, errors, bars) {
  const opened = context.waitForEvent('page', { timeout: 20_000 });
  await page.getByTestId('native-popout-chart').click();
  const child = await opened;
  const consoleObservations = [];
  child.on('pageerror', error => errors.push('chart: ' + error.message));
  child.on('console', nativeConsoleObserver(errors, consoleObservations, 'chart'));
  await child.waitForURL(/window=chart/, { timeout: 20_000 });
  const lastBar = () => child.getByTestId('chart-zoom-status').getAttribute('data-window-end');
  await expect.poll(lastBar, { timeout: 20_000 }).toBe(String(bars - 1));

  // A change that leaves the candles alone.
  const picture = () => child.getByTestId('candle-canvas').evaluate(canvas => canvas.toDataURL());
  const before = await picture();
  const fast = page.getByRole('spinbutton', { name: '快線 MA' }).first();
  const period = await fast.inputValue();
  await fast.fill('40');
  await expect.poll(picture).not.toBe(before);
  await fast.fill(period);

  // Another dataset, announced before its candles are loaded, and back.
  await importDailyBars(page, 90);
  await expect.poll(lastBar).toBe('89');
  await child.screenshot({ path: path.join(artifactDirectory, 'native-chart.png') });
  await page.getByTestId('delete-dataset').click();
  await page.getByTestId('delete-dataset-confirm').click();
  await expect.poll(lastBar).toBe(String(bars - 1));
  return { status: 'passed', viewUpdated: true, datasetFollowed: true, consoleObservations };
}

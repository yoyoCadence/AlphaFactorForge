import { test, expect, type Page } from '@playwright/test';

// PERF-CHART-BRIDGE-001 — the main window and its chart window, side by side.
// Two pages stand in for the two desktop windows, and a small copy of Tauri's
// event commands carries the messages between them as JSON, like the real one.

interface Sent { event: string; bytes: number }

async function desktopWindow(page: Page) {
  await page.addInitScript(() => {
    const label = new URLSearchParams(location.search).get('window') === 'chart' ? 'chart-popout-window' : 'main';
    const bus = new BroadcastChannel('desktop-events');
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<number, string>();
    const sent: Sent[] = [];
    bus.onmessage = ({ data }) => {
      if (data.label !== label) return;
      for (const [id, event] of listeners) if (event === data.event) callbacks.get(id)!({ event, id, payload: JSON.parse(data.payload) });
    };
    const commands: Record<string, (args: Record<string, never>) => unknown> = {
      'plugin:event|listen': ({ event, handler }) => { listeners.set(handler, event); return handler; },
      'plugin:event|unlisten': ({ eventId }) => { listeners.delete(eventId); },
      'plugin:event|emit_to': ({ target, event, payload }) => {
        const text = JSON.stringify(payload ?? null);
        sent.push({ event, bytes: text.length });
        bus.postMessage({ label: (target as { label: string }).label, event, payload: text });
      },
      open_popout_window: () => undefined, // the test opens the page itself
    };
    Object.assign(globalThis, {
      isTauri: true,
      sent,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => undefined },
      __TAURI_INTERNALS__: {
        transformCallback: (callback: (event: unknown) => void) => { callbacks.set(callbacks.size + 1, callback); return callbacks.size; },
        invoke: async (command: string, args: Record<string, never>) => commands[command](args),
      },
    });
  });
}

async function openBoth(page: Page): Promise<Page> {
  await desktopWindow(page);
  await page.goto('/?mock=1');
  await page.getByTestId('load-sample').click();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
  await page.getByTestId('native-popout-chart').click();
  const chart = await page.context().newPage();
  await desktopWindow(chart);
  await chart.goto('/?window=chart&mock=1');
  await expect(chart.getByText('SAMPLE · 1h')).toBeVisible();
  await expect(chart.locator('canvas').first()).toBeVisible();
  return chart;
}

test('the chart window follows a change of dataset', async ({ page }) => {
  const chart = await openBoth(page);
  const candles = Array.from({ length: 40 }, (_, i) => ({ t: Date.UTC(2023, 0, 1) + i * 3_600_000, o: 100 + i, h: 102 + i, l: 99 + i, c: 101 + i, v: 1 }));
  await page.locator('textarea').first().fill(JSON.stringify({ symbol: 'OTHER', interval: '1h', candles }));
  await page.getByRole('button', { name: '匯入', exact: true }).click();
  await expect(page.getByTestId('run-backtest')).toBeEnabled();
  await expect(chart.getByText('OTHER · 1h')).toBeVisible();
  await expect(chart.locator('canvas').first()).toBeVisible();
});

const sentBy = (page: Page) => page.evaluate(() => (globalThis as unknown as { sent: Sent[] }).sent);
const windowStart = (chart: Page) => chart.getByTestId('chart-zoom-status').getAttribute('data-window-start');

test('only a new dataset sends candles, and a view keeps the zoom', async ({ page }) => {
  const chart = await openBoth(page);
  const full = (await sentBy(page)).filter(({ event }) => event === 'aff:chart-snapshot');
  expect(full[0].bytes).toBeGreaterThan(20_000);
  const fitted = await windowStart(chart);
  await chart.getByTestId('candle-canvas').first().hover();
  await chart.mouse.wheel(0, -400); // no Ctrl: this window has nothing to scroll
  await expect.poll(() => windowStart(chart)).not.toBe(fitted);
  const start = await windowStart(chart);

  const picture = () => chart.getByTestId('candle-canvas').first().evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL());
  await chart.mouse.move(0, 0);
  const drawn = await picture();
  const before = (await sentBy(page)).length;
  await page.getByRole('spinbutton', { name: '快線 MA' }).first().fill('12');
  await page.getByRole('checkbox', { name: 'EMA', exact: true }).check();
  await page.getByTestId('holdout-toggle').check();
  await page.getByTestId('run-backtest').click();
  await expect(page.getByTestId('kpi-tiles')).toBeVisible();
  const later = (await sentBy(page)).slice(before);
  expect(later.length).toBeGreaterThanOrEqual(4);
  expect(new Set(later.map(({ event }) => event))).toEqual(new Set(['aff:chart-view']));
  expect(Math.max(...later.map(({ bytes }) => bytes))).toBeLessThan(full[0].bytes / 4);
  await expect.poll(picture).not.toBe(drawn);
  expect(await windowStart(chart)).toBe(start);
});

test('a chart window that lacks the candles of a view asks for them', async ({ page }) => {
  const chart = await openBoth(page);
  const requests = async () => (await sentBy(chart)).filter(({ event }) => event === 'aff:chart-ready').length;
  expect(await requests()).toBe(1);
  await page.evaluate(() => (globalThis as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } })
    .__TAURI_INTERNALS__.invoke('plugin:event|emit_to', {
      target: { kind: 'AnyLabel', label: 'chart-popout-window' }, event: 'aff:chart-view', payload: { datasetKey: 'missed', title: 'MISSED · 1h' },
    }));
  await expect.poll(requests).toBe(2);
  await expect(chart.getByText('SAMPLE · 1h')).toBeVisible();
  await expect(chart.getByTestId('candle-canvas').first()).toBeVisible();
});

test('a reloaded chart window gets the whole state again', async ({ page }) => {
  const chart = await openBoth(page);
  await page.getByRole('spinbutton', { name: '快線 MA' }).first().fill('12');
  await chart.reload();
  await expect(chart.getByText('SAMPLE · 1h')).toBeVisible();
  await expect(chart.getByTestId('candle-canvas').first()).toBeVisible();
});

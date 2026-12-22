import { describe, expect, it } from 'vitest';
import type { Candle } from '../core/backtest';
import { barX, chartLayout, compactAmount, crosshairValue, TIME_AXIS_H, visibleSpans, type Pane } from './chartLayout';
import type { ChartSeries } from './chartSeries';
import { valueToY } from './scale';

const NONE: ChartSeries = { maFast: null, maSlow: null, ema: null, bb: null, rsi: null };
const candles: Candle[] = Array.from({ length: 20 }, (_, i) => ({ t: i, o: 100 + i, h: 102 + i, l: 99 + i, c: 101 + i, v: 1000 * (i + 1) }));
const layoutOf = (show: { vol: boolean; rsi: boolean }, series = NONE, window = { start: 5, end: 14 }) =>
  chartLayout({ width: 700, height: 360, candles, series, show, window });

describe('chartLayout', () => {
  it.each([[true, true], [true, false], [false, true], [false, false]])('stacks the panes above the time axis (vol %s, rsi %s)', (vol, rsi) => {
    const layout = layoutOf({ vol, rsi });
    const panes = [layout.price, layout.volume, layout.rsi].filter((pane): pane is NonNullable<typeof pane> => pane != null) as Pane[];
    expect(panes).toHaveLength(1 + Number(vol) + Number(rsi));
    for (let i = 1; i < panes.length; i++) expect(panes[i].top).toBe(panes[i - 1].top + panes[i - 1].height + 6);
    const lowest = panes[panes.length - 1];
    expect(lowest.top + lowest.height).toBe(layout.axisTop);
    expect(layout.axisTop + TIME_AXIS_H).toBe(360);
  });

  it('scales prices to the visible bars and overlays, not to the hidden ones', () => {
    const { extent } = layoutOf({ vol: true, rsi: true }).price;
    expect(extent.min).toBeCloseTo(104 - 0.05 * 12, 10);
    expect(extent.max).toBeCloseTo(116 + 0.05 * 12, 10);
    const ema = candles.map((_, i) => (i === 7 ? 150 : NaN));
    expect(layoutOf({ vol: true, rsi: true }, { ...NONE, ema }).price.extent.max).toBeGreaterThan(150);
    expect(layoutOf({ vol: true, rsi: true }).volume?.max).toBe(15_000);
  });

  it('centres bars across the plot', () => {
    const layout = layoutOf({ vol: true, rsi: true });
    expect(barX(layout, 5)).toBeCloseTo(layout.padL + layout.plotW / 20, 10);
    expect(barX(layout, 14)).toBeCloseTo(layout.padL + layout.plotW * 0.95, 10);
  });
});

describe('visibleSpans', () => {
  const layout = layoutOf({ vol: true, rsi: true }); // bars 5 to 14
  const right = layout.padL + layout.plotW;
  const edges = (from: number, to: number) => visibleSpans([{ from, to, side: 'LONG' }], layout).map((s) => [s.x, s.x + s.width]);

  it('runs from the entry bar to the exit bar', () => {
    const [[x, end]] = edges(6, 9);
    expect(x).toBeCloseTo(barX(layout, 6), 10);
    expect(end).toBeCloseTo(barX(layout, 9), 10);
  });

  it('stops at the edges of the window, whatever lies beyond them', () => {
    expect(edges(0, 9)[0][0]).toBe(layout.padL);
    expect(edges(12, 15)[0][1]).toBeCloseTo(right, 10);
    // Replay: 1 more bar or 5 more bars of holding must look the same.
    expect(edges(12, 19)).toEqual(edges(12, 15));
    expect(edges(0, 19)).toEqual([[layout.padL, right]]);
  });

  it('leaves out positions outside the window or closed on their entry bar', () => {
    for (const [from, to] of [[0, 4], [0, 5], [14, 19], [15, 19], [8, 8]]) expect(edges(from, to)).toEqual([]);
  });
});

describe('crosshairValue', () => {
  const layout = layoutOf({ vol: true, rsi: true });
  const { price, volume, rsi } = layout;

  it('reads back the price drawn at that height', () => {
    expect(crosshairValue(layout, valueToY(108.25, price.extent, price.top, price.height))).toBe('108.25');
  });

  it('reads volume and RSI in their own panes', () => {
    expect(crosshairValue(layout, volume!.top)).toBe('15.00K');
    expect(crosshairValue(layout, volume!.top + volume!.height)).toBe('0.00');
    expect(crosshairValue(layout, rsi!.top + rsi!.height * 0.3)).toBe('70.0');
  });

  it('reads nothing between the panes or on the time axis', () => {
    for (const y of [2, price.top + price.height + 3, volume!.top + volume!.height + 3, layout.axisTop + 5]) {
      expect(crosshairValue(layout, y)).toBeNull();
    }
  });
});

describe('compactAmount', () => {
  it.each([[0.5, '0.50'], [999, '999.00'], [1500, '1.50K'], [2_340_000, '2.34M'], [7.1e9, '7.10B'], [3e12, '3.00T']])('%s reads %s', (value, text) => {
    expect(compactAmount(value)).toBe(text);
  });
});

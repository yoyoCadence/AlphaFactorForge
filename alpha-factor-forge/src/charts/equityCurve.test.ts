import { describe, expect, it } from 'vitest';
import type { Candle } from '../core/backtest';
import { runParamsBacktest } from '../services/backtestRunner';
import { runBuyHold } from '../services/buyHoldCurve';
import { RUN_START_EQUITY } from '../services/runArtifact';
import { defaultStrategy } from '../services/strategy';
import { SKIN_ORDER, THEMES } from '../theme/theme';
import { axisPercent, buildEquityCurve, drawIndexes, equityColours, linePath, niceTicks, signedPercent } from './equityCurve';

const points = (...equity: number[]) => equity.map((value, i) => ({ time: i * 60_000, equity: value }));

describe('buildEquityCurve', () => {
  it('measures returns from the starting equity and drawdown from the running peak', () => {
    const curve = buildEquityCurve(points(110, 99, 121), points(100, 150, 50), 100);
    expect(curve.times).toEqual([0, 60_000, 120_000]);
    expect(curve.strategy.map((v) => Number(v.toFixed(12)))).toEqual([0.1, -0.01, 0.21]);
    expect(curve.buyHold).toEqual([0, 0.5, -0.5]);
    expect(curve.drawdown.map((v) => Number(v.toFixed(12)))).toEqual([0, -0.1, 0]);
  });

  it('counts the starting equity as the first peak', () => {
    expect(buildEquityCurve(points(80, 90), points(100, 100), 100).drawdown[0]).toBeCloseTo(-0.2, 12);
  });

  it('refuses a buy-and-hold curve over other bars, or no starting equity', () => {
    expect(() => buildEquityCurve(points(1, 2), points(1), 1)).toThrow(/exactly the bars/);
    const shifted = points(1, 2).map((p) => ({ ...p, time: p.time + 1 }));
    expect(() => buildEquityCurve(points(1, 2), shifted, 1)).toThrow(/exactly the bars/);
    for (const start of [0, -1, NaN]) expect(() => buildEquityCurve(points(1), points(1), start)).toThrow(/positive/);
  });

  it.each(['close', 'nextOpen'] as const)('agrees with the metrics table of a real run (%s)', (fillMode) => {
    const candles: Candle[] = Array.from({ length: 400 }, (_, i) => {
      const c = 100 + 18 * Math.sin(i / 11) + 7 * Math.sin(i / 3.3) + i * 0.02;
      return { t: i * 3_600_000, o: c - 0.3, h: c + 1.2, l: c - 1.4, c, v: 100 };
    });
    const strat = { ...defaultStrategy(), fillMode, feePct: 0.1, slipPct: 0.05 };
    const run = runParamsBacktest({ candles, strat, interval: '1h', startEquity: RUN_START_EQUITY });
    const hold = runBuyHold({ candles, interval: '1h', startEquity: RUN_START_EQUITY, costs: strat });
    expect(run.metrics.tradeCount).toBeGreaterThan(3);
    const curve = buildEquityCurve(run.equity, hold.equity, RUN_START_EQUITY);
    expect(curve.strategy).toHaveLength(candles.length);
    expect(curve.strategy[candles.length - 1]).toBe(run.metrics.netReturn);
    expect(curve.buyHold[candles.length - 1]).toBe(hold.metrics.netReturn);
    expect(-Math.min(...curve.drawdown)).toBe(run.metrics.maxDrawdown);
    // Naming the starting equity must not change what a run used to return.
    expect(run).toEqual(runParamsBacktest({ candles, strat, interval: '1h' }));
  });
});

describe('drawIndexes', () => {
  it('keeps every bar when there is room', () => {
    expect(drawIndexes([3, 1, 2], 5)).toEqual([0, 1, 2]);
    expect(drawIndexes([], 5)).toEqual([]);
  });

  it('keeps the ends and any one-bar spike or crash, in order and in budget', () => {
    const values = new Array<number>(10_000).fill(0);
    values[4_321] = 9;
    values[7_777] = -9;
    const picked = drawIndexes(values, 100);
    for (const index of [0, 4_321, 7_777, 9_999]) expect(picked).toContain(index);
    expect(picked.length).toBeLessThanOrEqual(202);
    expect(picked).toEqual([...new Set(picked)].sort((a, b) => a - b));
  });
});

describe('axis text', () => {
  it('uses round steps and an exact zero', () => {
    expect(niceTicks(-0.12, 0.31, 4)).toEqual([0, 0.2]);
    expect(niceTicks(-0.25, 0.31, 6).map((v) => Number(v.toFixed(9)))).toEqual([-0.2, -0.1, 0, 0.1, 0.2, 0.3]);
    expect(Object.is(niceTicks(-0.5, 0.5, 2)[1], 0)).toBe(true);
    expect(niceTicks(0.4, 0.4, 4)).toEqual([0.4]);
  });

  it.each([
    [0.2, 0.2, '20%'], [0.1, 0.1, '10%'], [0.01, 0.01, '1%'], [0.005, 0.005, '0.5%'],
    [0.0002, 0.0002, '0.02%'], [2, 1, '200%'], [0, 0, '0%'],
  ])('labels %s with step %s as %s', (value, step, text) => {
    expect(axisPercent(value, step)).toBe(text);
  });

  it('never gives neighbouring ticks the same label', () => {
    for (const span of [0.0003, 0.002, 0.07, 0.9, 14]) {
      const ticks = niceTicks(-span, span, 4);
      const labels = ticks.map((v) => axisPercent(v, ticks[1] - ticks[0]));
      expect(new Set(labels).size).toBe(ticks.length);
    }
  });

  it('signs a readout, except for zero', () => {
    expect([0.1234, -0.05, 0, -0.00001].map(signedPercent)).toEqual(['+12.34%', '-5.00%', '0.00%', '0.00%']);
  });
});

/** WCAG relative luminance of `#rrggbb`. */
function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a: string, b: string) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

// The two lines share a panel and only colour and weight tell them apart, so
// they must differ in lightness, which survives every kind of colour blindness.
it.each(SKIN_ORDER)('skin %s keeps the two lines apart and visible', (id) => {
  const colour = equityColours(THEMES[id]);
  const { bg } = THEMES[id].chart;
  for (const value of [...Object.values(colour), bg]) expect(value).toMatch(/^#[0-9a-f]{6}$/i);
  for (const value of Object.values(colour)) expect(contrast(value, bg)).toBeGreaterThanOrEqual(3);
  expect(contrast(colour.strategy, colour.buyHold)).toBeGreaterThanOrEqual(1.8);
  expect(colour.strategy).not.toBe(colour.drawdown);
});

it('builds one path through the points', () => {
  expect(linePath([0, 2], (i) => i * 10, (i) => i)).toBe('M0.00,0.00L20.00,2.00');
  expect(linePath([], () => 0, () => 0)).toBe('');
});

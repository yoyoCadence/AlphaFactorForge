import { describe, expect, it } from 'vitest';
import { runParamsBacktest } from './backtestRunner';
import { toCoreCandles } from './candleAdapter';
import { makeSampleCandles } from './sampleData';
import { defaultStrategy, type ParamsStrategy } from './strategy';
import type { ClosedTrade } from '../core/metrics';
import { stressBand, stressTrades, takeTrades, tradePaths, type TradePath } from './tradeStress';

const START = 10_000;
const candles = toCoreCandles(makeSampleCandles({ count: 900 }));
const inOrder = (n: number) => Array.from({ length: n }, (_, i) => i);
/** A trade that goes straight to its end. */
const straight = (end: number): TradePath => ({ end, low: Math.min(1, end), high: Math.max(1, end), drawdown: Math.max(0, 1 - end) });

describe('tradePaths', () => {
  const variants: Partial<ParamsStrategy>[] = [];
  for (const direction of ['long', 'short', 'both'] as const) {
    for (const fillMode of ['close', 'nextOpen'] as const) {
      for (const risk of [{}, { slPct: 1, tpPct: 2 }, { sizePct: 40 }]) variants.push({ direction, fillMode, ...risk });
    }
  }
  it.each(variants)('rebuilds the backtest it came from: %o', (variant) => {
    const strat = { ...defaultStrategy(), feePct: 0.05, slipPct: 0.02, ...variant };
    const result = runParamsBacktest({ candles, strat, interval: '1h', startEquity: START });
    expect(result.trades.length).toBeGreaterThan(5);
    const { netReturn, drawdown } = takeTrades(tradePaths(result, START), inOrder(result.trades.length));
    expect(netReturn).toBeCloseTo(result.metrics.netReturn, 10);
    // Between an exit and an entry on the same bar the account is worth its
    // settled value, which the curve has no point for: at most the costs of one
    // entry deeper.
    expect(drawdown).toBeGreaterThan(result.metrics.maxDrawdown - 1e-10);
    expect(drawdown).toBeLessThan(result.metrics.maxDrawdown + (variant.direction === 'both' ? 0.0008 : 1e-10));
  });
});

describe('tradePaths by hand', () => {
  it('follows each bar of a trade, and ends it on its settled value', () => {
    const trade = (entryTime: number, bars: number, pnl: number) => ({ entryTime, bars, pnl } as ClosedTrade);
    // 100 → 120 → 60 → 90, then settled at 80. Its exit bar shows 50, because
    // the second trade has begun there; that one ends at 40.
    const equity = [100, 100, 120, 60, 90, 50, 40].map((value, time) => ({ time, equity: value }));
    const [first, second] = tradePaths({ trades: [trade(1, 4, -20), trade(5, 1, -40)], equity }, 100);
    expect(first).toEqual({ end: 0.8, low: 0.6, high: 1.2, drawdown: 0.5 });
    expect(second).toEqual({ end: 0.5, low: 0.5, high: 1, drawdown: 0.5 });
  });
});

describe('takeTrades', () => {
  it('finds a fall that spans trades, and one inside a trade', () => {
    const paths = [straight(1.5), straight(0.8), straight(0.5)];
    expect(takeTrades(paths, [0, 1, 2])).toEqual({ netReturn: expect.closeTo(-0.4), drawdown: expect.closeTo(0.6) });
    expect(takeTrades(paths, [1, 0, 2]).drawdown).toBeCloseTo(0.5);
    expect(takeTrades([{ end: 1.1, low: 0.7, high: 1.4, drawdown: 0.5 }], [0]).drawdown).toBe(0.5);
    // A high inside one trade is the peak the next one falls from.
    expect(takeTrades([{ end: 1.1, low: 1, high: 2, drawdown: 0.45 }, straight(0.5)], [0, 1]).drawdown).toBeCloseTo(1 - 0.55 / 2);
  });

  it('stops when the account is gone', () => {
    expect(takeTrades([straight(-0.2), straight(3)], [0, 1])).toEqual({ netReturn: -1.2, drawdown: 1.2 });
  });
});

describe('stressBand', () => {
  it('leaves one in twenty beyond each end', () => {
    const values = [...inOrder(20)].reverse().map((i) => i + 1);
    expect(stressBand(values, 'low')).toEqual({ better: 1, middle: 10, worse: 19 });
    expect(stressBand(values, 'high')).toEqual({ better: 20, middle: 11, worse: 2 });
  });
});

describe('stressTrades', () => {
  it('needs two trades', () => {
    expect(stressTrades([])).toBeNull();
    expect(stressTrades([straight(2)])).toBeNull();
    expect(stressTrades([straight(2), straight(0.5)])).not.toBeNull();
  });

  it('matches what can be worked out by hand for two trades', () => {
    // Reordered: up then down and down then up both fall by half. Redrawn: four
    // equally likely pairs, with accounts of 4, 1, 1 and 0.25.
    const result = stressTrades([straight(2), straight(0.5)], 20_000)!;
    expect(result.reordered).toEqual({ drawdown: { worse: 0.5, middle: 0.5, better: 0.5 }, deeper: 0 });
    expect(result.redrawn.netReturn).toEqual({ worse: -0.75, middle: 0, better: 3 });
    expect(result.redrawn.drawdown).toEqual({ worse: 0.75, middle: 0.5, better: 0 });
    expect(result.redrawn.losing).toBeCloseTo(0.25, 1);
  });

  it('does not count rounding as a deeper fall or a loss', () => {
    // Every order of trades that all lose falls equally far.
    const losses = stressTrades([straight(0.97), straight(0.98), straight(0.99)])!;
    expect(losses.reordered.deeper).toBe(0);
    expect(losses.redrawn.losing).toBe(1);
    // Whatever is drawn, the account ends where it began, give or take rounding.
    const even = stressTrades(Array.from({ length: 9 }, () => straight(1 - 1e-15)))!;
    expect(even.redrawn.losing).toBe(0);
  });

  it('tries every order equally often', () => {
    // The fall is deeper when the spike comes before the dip: in half of the
    // six orders, but in one of the three that only rotate the given one.
    const dip: TradePath = { end: 1, low: 0.4, high: 1, drawdown: 0.6 };
    const spike: TradePath = { end: 1, low: 1, high: 2, drawdown: 0.5 };
    const { reordered } = stressTrades([dip, spike, straight(1)], 20_000)!;
    expect(reordered.deeper).toBeGreaterThan(0.48);
    expect(reordered.deeper).toBeLessThan(0.52);
    expect(reordered.drawdown).toMatchObject({ better: 0.6, worse: 0.8 });
  });

  it('repeats itself for one seed and not for another', () => {
    const paths = inOrder(40).map((i) => straight(1 + 0.1 * Math.sin(i * 7)));
    expect(stressTrades(paths)).toEqual(stressTrades(paths));
    expect(stressTrades(paths, 1000, 1)).not.toEqual(stressTrades(paths, 1000, 2));
    const { reordered, redrawn, runs, trades } = stressTrades(paths)!;
    expect([runs, trades]).toEqual([1000, 40]);
    for (const { worse, middle, better } of [reordered.drawdown, redrawn.drawdown]) {
      expect(worse).toBeGreaterThan(middle);
      expect(middle).toBeGreaterThan(better);
    }
  });
});

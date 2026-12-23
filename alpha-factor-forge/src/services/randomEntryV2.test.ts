import { describe, expect, it } from 'vitest';
import { runBacktest, settlePlannedTrades, type BacktestResult, type Candle, type Direction, type FillMode, type PlannedTrade } from '../core/backtest';
import type { ClosedTrade } from '../core/metrics';
import { DEFAULT_RANDOM_ENTRY_RUNS } from './randomEntry';
import { placeTrades, runRandomEntryV2, type HeldTrade } from './randomEntryV2';
import { mulberry32 } from './sampleData';

const closes = (values: number[]): Candle[] => values.map((c, t) => ({ t, o: c, h: c, l: c, c, v: 1 }));

/** A random walk in log price: `drift` and 1.2% noise per bar. */
function walk(rand: () => number, count: number, drift: number): Candle[] {
  let price = 100;
  return closes(Array.from({ length: count }, () => {
    const now = price;
    price *= Math.exp(drift + 0.012 * Math.sqrt(-2 * Math.log(1 - rand())) * Math.cos(2 * Math.PI * rand()));
    return now;
  }));
}

/** A candidate whose signals ignore the price. */
function blindCandidate(rand: () => number, candles: Candle[], how: { enter: number; leave: number; direction: Direction; sizePct?: number; fillMode?: FillMode; stopLossPct?: number; takeProfitPct?: number }): BacktestResult {
  const entry = candles.map(() => rand() < how.enter);
  const exit = candles.map(() => rand() < how.leave);
  return runBacktest(candles, { entry, exit }, {
    exec: { direction: how.direction, sizingPct: (how.sizePct ?? 100) / 100, fillMode: how.fillMode ?? 'close' },
    cost: { feePct: 0.0005, slippagePct: 0.0002 },
    risk: { stopLossPct: how.stopLossPct, takeProfitPct: how.takeProfitPct },
    barsPerYear: 365,
  });
}
const costs = { feePct: 0.05, slipPct: 0.02 };

const held = (...trades: Array<[number, 'LONG' | 'SHORT']>): HeldTrade[] => trades.map(([bars, side]) => ({ bars, side }));
const candidate = (trades: HeldTrade[], netReturn: number): BacktestResult => ({
  trades: trades.map((trade) => ({ ...trade }) as ClosedTrade),
  equity: [],
  metrics: { netReturn } as BacktestResult['metrics'],
});

describe('placeTrades', () => {
  it('uses one draw less than trades to shuffle, and one per trade to place', () => {
    let draws = 0;
    placeTrades(() => { draws += 1; return 0; }, 0, 20, held([2, 'LONG'], [3, 'SHORT'], [4, 'LONG']));
    expect(draws).toBe(5);
  });

  it('packs the trades at either end when the draws are extreme', () => {
    const pool = held([2, 'LONG'], [3, 'SHORT']);
    // 0 swaps the two; 1 - e keeps them.
    expect(placeTrades(() => 0, 5, 20, pool)).toEqual([
      { side: 'SHORT', entryIdx: 5, exitIdx: 8 },
      { side: 'LONG', entryIdx: 8, exitIdx: 10 },
    ]);
    expect(placeTrades(() => 1 - 2 ** -32, 5, 20, pool)).toEqual([
      { side: 'LONG', entryIdx: 15, exitIdx: 17 },
      { side: 'SHORT', entryIdx: 17, exitIdx: 20 },
    ]);
  });

  it('keeps every trade of the pool, in order and inside the segment', () => {
    const rand = mulberry32(11);
    const pool = held([1, 'LONG'], [2, 'SHORT'], [2, 'LONG'], [30, 'LONG'], [9, 'SHORT']);
    const key = (trades: Array<{ side: string; bars: number }>) => trades.map(({ side, bars }) => `${side}${bars}`).sort().join();
    const starts = new Set<number>();
    const ends = new Set<number>();
    for (let run = 0; run < 300; run++) {
      const placed = placeTrades(rand, 10, 60, pool); // 44 of 50 bars are held
      expect(key(placed.map((t) => ({ side: t.side, bars: t.exitIdx - t.entryIdx })))).toBe(key(pool));
      placed.forEach((trade, i) => expect(trade.entryIdx).toBeGreaterThanOrEqual(i === 0 ? 10 : placed[i - 1].exitIdx));
      expect(placed[placed.length - 1].exitIdx).toBeLessThanOrEqual(60);
      starts.add(placed[0].entryIdx);
      ends.add(placed[placed.length - 1].exitIdx);
    }
    expect(starts).toContain(10); // both ends of the segment are used
    expect(ends).toContain(60);
  });

  it('places a single trade on every possible bar equally often', () => {
    const rand = mulberry32(5);
    const starts = new Array<number>(8).fill(0);
    for (let run = 0; run < 8_000; run++) starts[placeTrades(rand, 0, 10, held([3, 'LONG']))[0].entryIdx] += 1;
    for (const count of starts) expect(count).toBeGreaterThan(880); // 1,000 expected
  });

  it('cuts the last trade by the one bar that a trade opened on the last bar can add', () => {
    expect(placeTrades(() => 0.99, 0, 4, held([2, 'LONG'], [3, 'LONG']))).toEqual([
      { side: 'LONG', entryIdx: 0, exitIdx: 2 },
      { side: 'LONG', entryIdx: 2, exitIdx: 4 },
    ]);
  });
});

describe('settlePlannedTrades', () => {
  it.each(['long', 'short'] as const)('earns exactly what the engine earns (%s)', (direction) => {
    const rand = mulberry32(3);
    const candles = walk(rand, 200, 0);
    for (let round = 0; round < 30; round++) {
      const plan = placeTrades(rand, 20, 180, held([1, 'LONG'], [7, 'LONG'], [40, 'LONG'], [40, 'LONG'], [60, 'LONG'])).map(
        (trade): PlannedTrade => ({ ...trade, side: direction === 'long' ? 'LONG' : 'SHORT' }),
      );
      const entry = candles.map(() => false);
      const exit = candles.map(() => false);
      for (const trade of plan) { entry[trade.entryIdx] = true; exit[trade.exitIdx] = true; }
      const cost = { feePct: 0.001, slippagePct: 0.0005 };
      const engine = runBacktest(candles, { entry, exit }, { exec: { direction, sizingPct: 0.4, fillMode: 'close' }, cost, barsPerYear: 365, startEquity: 777, from: 20, to: 180 });
      expect(engine.trades).toHaveLength(5);
      expect(settlePlannedTrades(candles, plan, { sizingPct: 0.4, cost, startEquity: 777 })).toBe(engine.metrics.netReturn);
    }
  });

  it('refuses costs that are not fractions', () => {
    expect(() => settlePlannedTrades(closes([1, 2]), [], { sizingPct: 1, cost: { feePct: 5, slippagePct: 0 } })).toThrow(/cost.feePct/);
    expect(() => settlePlannedTrades(closes([1, 2]), [], { sizingPct: 1, cost: { feePct: 0, slippagePct: NaN } })).toThrow(/cost.slippagePct/);
    expect(() => settlePlannedTrades(closes([1, 2]), [], { sizingPct: 2, cost: { feePct: 0, slippagePct: 0 } })).toThrow(/exec.sizingPct/);
  });
});

describe('runRandomEntryV2', () => {
  const candles = walk(mulberry32(1), 60, 0);
  const base = { candles, costs, sizePct: 100, seed: 42, runs: 40, candidateResult: candidate(held([2, 'LONG'], [4, 'SHORT']), 0.05) };

  it('gives the same result for the same seed, and another for another seed', () => {
    const first = runRandomEntryV2(base)!;
    expect(runRandomEntryV2(base)).toEqual(first);
    expect(first.netReturns).toHaveLength(40);
    expect(runRandomEntryV2({ ...base, seed: 43 })!.netReturns).not.toEqual(first.netReturns);
    expect(runRandomEntryV2({ ...base, runs: undefined })!.runs).toBe(DEFAULT_RANDOM_ENTRY_RUNS);
  });

  it('has no evidence for a candidate that never traded', () => {
    expect(runRandomEntryV2({ ...base, candidateResult: candidate([], 0) })).toBeNull();
  });

  it('compares like with like: side and position size of the candidate', () => {
    const falling = closes(Array.from({ length: 60 }, (_, i) => 100 * 0.99 ** i));
    const free = { feePct: 0, slipPct: 0 };
    const run = (side: 'LONG' | 'SHORT', sizePct: number) =>
      runRandomEntryV2({ ...base, candles: falling, costs: free, sizePct, candidateResult: candidate(held([5, side]), 0) })!.netReturns;
    expect(Math.min(...run('SHORT', 100))).toBeGreaterThan(0.04);
    expect(Math.max(...run('LONG', 100))).toBeLessThan(-0.04);
    expect(run('LONG', 25)[0]).toBeCloseTo(run('LONG', 100)[0] / 4, 12);
  });

  it('holds a trade that opened and closed on one bar for one bar', () => {
    const rising = closes(Array.from({ length: 60 }, (_, i) => 100 * 1.01 ** i));
    const free = { feePct: 0, slipPct: 0 };
    const { netReturns } = runRandomEntryV2({ ...base, candles: rising, costs: free, candidateResult: candidate(held([0, 'LONG']), 0) })!;
    for (const value of netReturns) expect(value).toBeCloseTo(0.01, 10);
  });

  it('lets nobody win when every order earns the same', () => {
    // Always in the market: only the order of the holding times can change.
    const pool = held([10, 'LONG'], [20, 'LONG'], [29, 'LONG']);
    const run = (netReturn: number) => runRandomEntryV2({ ...base, runs: 200, candidateResult: candidate(pool, netReturn) })!;
    const { netReturns } = run(0);
    const luckiest = Math.max(...netReturns);
    expect(luckiest).toBeGreaterThan(Math.min(...netReturns)); // only by rounding
    expect(run(luckiest).candidatePercentile).toBe(0);
    expect(run(luckiest + 1e-9).candidatePercentile).toBe(100);
  });

  it('refuses invalid runs, seeds, segments and trades of another segment', () => {
    expect(() => runRandomEntryV2({ ...base, runs: 0 })).toThrow(/runs must be/);
    expect(() => runRandomEntryV2({ ...base, runs: 1001 })).toThrow(/runs must be/);
    expect(() => runRandomEntryV2({ ...base, seed: -1 })).toThrow(/seed must be/);
    expect(() => runRandomEntryV2({ ...base, candles: [] })).toThrow(/non-empty candle series/);
    expect(() => runRandomEntryV2({ ...base, from: 5, to: 2 })).toThrow(/non-empty \[from, to\]/);
    expect(() => runRandomEntryV2({ ...base, from: 0, to: 4 })).toThrow(/do not fit/); // 6 bars held in 5
  });

  it('fits every candidate the engine can produce', () => {
    const rand = mulberry32(8);
    let opened = 0;
    for (const direction of ['long', 'short', 'both'] as const) {
      for (const fillMode of ['close', 'nextOpen'] as const) {
        for (let round = 0; round < 60; round++) {
          // Short segments, eager entries and tight stops: many trades of 0 bars.
          const path = walk(rand, 12, 0).map((c) => ({ ...c, h: c.c * 1.02, l: c.c * 0.98 }));
          const result = blindCandidate(rand, path, { enter: 0.8, leave: 0.4, direction, fillMode, stopLossPct: round % 2 ? 0.005 : undefined });
          opened += result.trades.filter((t) => t.bars === 0).length;
          expect(() => runRandomEntryV2({ candles: path, costs, sizePct: 100, seed: 1, runs: 1, candidateResult: result })).not.toThrow();
        }
      }
    }
    expect(opened).toBeGreaterThan(100);
  });
});

// The reason for version 2. Version 1 lets 95% of the blind short candidates
// through in a falling market, and none that is always in the market.
describe('calibration: a candidate that ignores the price passes about 5% of the time', () => {
  it.each([
    ['long, half the time', { enter: 0.12, leave: 0.12, direction: 'long' }, 0],
    ['short, falling market', { enter: 0.12, leave: 0.12, direction: 'short' }, -0.0015],
    ['long, nearly always in the market', { enter: 0.9, leave: 0.06, direction: 'long' }, 0],
    ['both sides, always in the market', { enter: 0.05, leave: 0.05, direction: 'both' }, -0.0005],
    ['long, a quarter of the money, falling market', { enter: 0.12, leave: 0.12, direction: 'long', sizePct: 25 }, -0.0015],
    ['short with a stop and a target, falling market', { enter: 0.12, leave: 0.05, direction: 'short', stopLossPct: 0.03, takeProfitPct: 0.03 }, -0.0015],
  ] as const)('%s', (_name, how, drift) => {
    const rand = mulberry32(20261223);
    const count = 500;
    let passed = 0;
    for (let i = 0; i < count; i++) {
      const candles = walk(rand, 500, drift);
      const result = runRandomEntryV2({ candles, costs, sizePct: 'sizePct' in how ? how.sizePct : 100, seed: i, candidateResult: blindCandidate(rand, candles, how) });
      if (result && result.candidatePercentile >= 95) passed += 1;
    }
    // 5.5% expected; 500 candidates give a standard error of 1 point.
    expect(passed / count).toBeGreaterThan(0.025);
    expect(passed / count).toBeLessThan(0.085);
  });
});

import { describe, expect, it } from 'vitest';
import type { BacktestResult } from '../core/backtest';
import { computeMetrics } from '../core/metrics';
import {
  assessOverfitRisk,
  extremeExposure,
  fewTrades,
  luckOfTrades,
  luckyParameters,
  outOfSampleDecay,
  RISK_RULES,
  type SweepEvidence,
} from './overfitRisk';
import { SWEEP_METRIC_IDS, type SweepConfig, type SweepMetricId } from './paramSweep';
import { describeRunContext, type RunContext } from './runArtifact';
import { defaultStrategy, type ParamsStrategy } from './strategy';
import { createSweepArtifact, describeSweepContext } from './sweepArtifact';

it.each([
  [0, 'red'], [9, 'red'], [10, 'yellow'], [29, 'yellow'], [30, 'none'], [500, 'none'],
])('%i trades: %s', (trades, level) => {
  expect(fewTrades(trades)).toEqual({ level, finding: `${trades} 筆` });
});

it.each([
  [0.049, 'yellow'], [0.05, 'none'], [0.95, 'none'], [0.951, 'yellow'], [0, 'yellow'], [1, 'yellow'],
])('in the market for %d of the bars: %s', (exposure, level) => {
  expect(extremeExposure(exposure).level).toBe(level);
});

describe('out-of-sample decay', () => {
  const decay = (inSample: number, outSample: number, trades: number) => outOfSampleDecay({
    inSample: { avgTradeReturn: inSample, tradeCount: 40 },
    outSample: { avgTradeReturn: outSample, tradeCount: trades },
  });

  it.each([
    ['a loss over 30 trades', -0.0001, 30, 'red'],
    ['a loss over 29 trades', -0.0001, 29, 'yellow'],
    ['a loss over 10 trades', -0.05, 10, 'yellow'],
    ['no gain and no loss', 0, 100, 'yellow'],
    ['just under half of the gain', 0.0099, 100, 'yellow'],
    ['half of the gain', 0.01, 100, 'none'],
    ['a larger gain', 0.03, 10, 'none'],
  ])('%s', (_, outSample, trades, level) => {
    expect(decay(0.02, outSample, trades).level).toBe(level);
  });

  it('says what it compared', () => {
    expect(decay(0.02, -0.001, 12).finding).toBe('每筆平均：樣本內 2.00%，樣本外 -0.10%（12 筆）');
  });

  it('cannot tell without Holdout, with few trades, or without a gain to lose', () => {
    expect(outOfSampleDecay(null)).toEqual({ level: 'unknown', finding: '沒有開啟 Holdout' });
    expect(decay(0.02, -0.05, 9)).toEqual({ level: 'unknown', finding: '樣本外只有 9 筆交易' });
    for (const inSample of [-0.01, 0]) {
      expect(decay(inSample, -0.05, 50)).toEqual({ level: 'unknown', finding: '樣本內就沒有獲利，無從比較' });
    }
  });
});

describe('luck of the trades', () => {
  const losing = (share: number) => luckOfTrades({ redrawn: { losing: share } } as Parameters<typeof luckOfTrades>[0]);

  it.each([[0, 'none'], [0.1, 'none'], [0.101, 'yellow'], [0.25, 'yellow'], [0.251, 'red'], [1, 'red']])('%d of the redrawn runs lose: %s', (share, level) => {
    expect(losing(share).level).toBe(level);
  });

  it('says how many, or why it cannot tell', () => {
    expect(losing(0.138).finding).toBe('重抽後 13.8% 變成虧損');
    expect(luckOfTrades(null)).toEqual({ level: 'unknown', finding: '至少要有 2 筆交易' });
    expect(luckOfTrades(undefined)).toEqual({ level: 'unknown', finding: '計算中…' });
    expect(luckOfTrades(undefined, 'worker lost')).toEqual({ level: 'unknown', finding: '壓力測試失敗' });
  });
});

describe('lucky parameters', () => {
  const run = (over: Partial<ParamsStrategy> = {}, holdout = false): RunContext => describeRunContext({
    dataset: { id: 1, hash: 'h', symbol: 'S', interval: '1h', startTime: 0, endTime: 99, barCount: 100 },
    strategy: { ...defaultStrategy(), fastMA: 9, slowMA: 21, ...over },
    holdout,
    holdoutPct: 30,
  });
  /** A finished sweep of 快線 MA = 8, 9, 10 around the default strategy. */
  const sweep = (values: (number | null)[], { metric = 'net' as SweepMetricId, trades = 20, context = run(), minTrades = 10 } = {}): SweepEvidence => {
    const config: SweepConfig = { x: { key: 'fastMA', min: 8, max: 10, step: 1 }, y: null, metric };
    return {
      minTrades,
      completed: createSweepArtifact({
        context: describeSweepContext({ run: context, config }),
        result: {
          xs: [8, 9, 10], ys: [null], metric, xKey: 'fastMA', yKey: null, best: null, lo: 0, hi: 0,
          grid: [values.map((value, i) => ({ x: 8 + i, y: null, metric: value, trades }))],
        },
      }),
    };
  };

  it.each([
    ['a losing neighbour', [0.2, 0.2, -0.0001], 'red'],
    ['a neighbour just under half', [0.0999, 0.2, 0.2], 'yellow'],
    ['a neighbour that breaks even', [0.2, 0.2, 0], 'yellow'],
    ['neighbours at half', [0.1, 0.2, 0.1], 'none'],
    ['better neighbours', [0.5, 0.2, 0.5], 'none'],
    ['a combination that loses itself', [0.1, -0.1, 0.1], 'red'],
  ])('%s', (_, values, level) => {
    expect(luckyParameters(run(), sweep(values)).level).toBe(level);
  });

  it('names the metric and shows it the way the sweep does', () => {
    expect(luckyParameters(run(), sweep([0.2, 0.3, 0.05])).finding).toBe('淨報酬：這一組 30.00%，它和鄰格中最差的是 5.00%');
    expect(luckyParameters(run(), sweep([1.5, 1.2, -0.3], { metric: 'sharpe' }))).toEqual({ level: 'red', finding: '夏普：這一組 1.20，它和鄰格中最差的是 -0.30' });
  });

  it('judges only metrics that break even at zero', () => {
    const judged = SWEEP_METRIC_IDS.filter((metric) => luckyParameters(run(), sweep([1, 1, 1], { metric })).level !== 'unknown');
    expect(judged).toEqual(['net', 'sharpe', 'calmar']);
  });

  it('reads both parameters of a two-dimensional sweep', () => {
    const config: SweepConfig = { x: { key: 'fastMA', min: 8, max: 10, step: 1 }, y: { key: 'slowMA', min: 20, max: 23, step: 1 }, metric: 'net' };
    const xs = [8, 9, 10];
    const ys = [20, 21, 22, 23];
    // Only the last row loses; it is next to slowMA 22 and not to 21.
    const grid = ys.map((y) => xs.map((x) => ({ x, y, metric: y === 23 ? -1 : 1, trades: 20 })));
    const completed = createSweepArtifact({
      context: describeSweepContext({ run: run(), config }),
      result: { xs, ys, metric: 'net', xKey: 'fastMA', yKey: 'slowMA', best: null, lo: 0, hi: 0, grid },
    });
    const level = (slowMA: number) => luckyParameters(run({ slowMA }), { completed, minTrades: 10 }).level;
    expect([20, 21, 22, 23, 24].map(level)).toEqual(['unknown', 'none', 'red', 'unknown', 'unknown']);
  });

  it('cannot tell from a sweep that is missing, elsewhere, or of other inputs', () => {
    const good = [1, 1, 1];
    const other = { level: 'unknown', finding: '目前的掃描沒有測過這組參數' };
    expect(luckyParameters(run(), null)).toEqual({ level: 'unknown', finding: '沒有參數掃描可以對照' });
    expect(luckyParameters(run({ fastMA: 11 }), sweep(good))).toEqual(other);
    expect(luckyParameters(run({ feePct: 0.3 }), sweep(good))).toEqual(other);
    expect(luckyParameters(run({}, true), sweep(good))).toEqual(other);
    // With Holdout on in both, the sweep saw the in-sample part only.
    expect(luckyParameters(run({}, true), sweep(good, { context: run({}, true) })).level).toBe('none');
  });

  it('cannot tell at an edge, beside a failed cell, or beside one with few trades', () => {
    expect(luckyParameters(run({ fastMA: 8 }), sweep([1, 1, 1])).finding).toBe('在掃描範圍的邊緣，外側沒有測過');
    expect(luckyParameters(run(), sweep([1, 1, null])).finding).toBe('有鄰格無法回測');
    expect(luckyParameters(run(), sweep([1, 1, 1], { trades: 9 })).finding).toBe('有鄰格的交易太少');
    expect(luckyParameters(run(), sweep([1, 1, 1], { trades: 9, minTrades: 9 })).level).toBe('none');
  });

  it('is asked with the context, sweep and results of one run', () => {
    const base = computeMetrics({ trades: [], equity: [{ time: 0, equity: 1 }], totalBars: 1, barsPerYear: 365 });
    const result = (tradeCount: number, avgTradeReturn: number) => ({ trades: [], equity: [], metrics: { ...base, tradeCount, avgTradeReturn, exposure: 0.5 } }) as unknown as BacktestResult;
    const flags = assessOverfitRisk(
      { context: run({}, true), result: result(45, 0.01), holdoutResult: { inSample: result(12, 0.02), outSample: result(33, -0.01) } },
      sweep([1, 1, 1], { context: run({}, true) }),
      { stress: null },
    );
    expect(flags.map(({ id, level }) => [id, level])).toEqual([
      ['trades', 'none'], ['decay', 'red'], ['neighbours', 'none'], ['exposure', 'none'], ['luck', 'unknown'],
    ]);
    for (const { id, name, rule } of flags) expect({ name, rule }).toEqual(RISK_RULES[id]);
  });
});

it('states every threshold in the help text', () => {
  const numbers = Object.fromEntries(Object.entries(RISK_RULES).map(([id, { rule }]) => [id, rule.match(/\d+%?/g)]));
  expect(numbers).toEqual({
    trades: ['10', '30'],
    decay: ['30', '50%', '10'],
    neighbours: ['50%'],
    exposure: ['95%', '5%'],
    luck: ['25%', '10%'],
  });
});

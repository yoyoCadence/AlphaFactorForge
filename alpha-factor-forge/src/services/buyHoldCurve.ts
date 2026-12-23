// FEAT-RESULT-VIZ-001 — the buy-and-hold curve the equity chart compares with.
//
// The same run as the benchmark suite's `buyHold` (benchmarks.ts), without
// paying for the other three on every manual backtest. That file's source hash
// is pinned by the parity fixtures, so it is not edited to export its helper;
// buyHoldCurve.test.ts requires the two results to be equal instead.

import { runBacktest, type BacktestResult, type Candle } from '../core/backtest';
import { barsPerYear, toExecCostFractions } from './backtestRunner';
import type { BenchmarkCosts } from './benchmarks';

export interface RunBuyHoldArgs {
  candles: Candle[];
  interval: string;
  /** The run's own fee and slippage, so both curves pay the same. */
  costs: BenchmarkCosts;
  startEquity?: number;
}

/** Buy at the first bar's close with all the money, hold to the last bar. */
export function runBuyHold({ candles, interval, costs, startEquity }: RunBuyHoldArgs): BacktestResult {
  const { feePct, slippagePct, sizingPct } = toExecCostFractions({ feePct: costs.feePct, slipPct: costs.slipPct, sizePct: 100 });
  return runBacktest(candles, { entry: candles.map((_, i) => i === 0), exit: candles.map(() => false) }, {
    exec: { direction: 'long', sizingPct, fillMode: 'close' },
    cost: { feePct, slippagePct },
    risk: {},
    barsPerYear: barsPerYear(interval),
    startEquity,
  });
}

// Orchestrates a single params-mode backtest: strategy -> signals -> engine.
//
// Bridges the legacy UI's units to core/backtest: legacy percentages
// (feePct 0.05, sizePct 100, slPct 0) -> fractions; interval string ->
// barsPerYear for annualised metrics. Pure (no IO); safe in a Web Worker.

import {
  runBacktest,
  type Candle,
  type BacktestConfig,
  type BacktestResult,
} from '../core/backtest';
import { buildSignals } from './strategySignals';
import { assertStrategyParams } from './strategyValidation';
import type { ParamsStrategy } from './strategy';

/** Approx. bars per year per interval, for CAGR/Sharpe annualisation. */
export const BARS_PER_YEAR: Record<string, number> = {
  '1m': 525_600,
  '3m': 175_200,
  '5m': 105_120,
  '15m': 35_040,
  '1h': 8_760,
  '4h': 2_190,
  '1d': 365,
};

/** Whether metrics can be annualised for an interval. */
export function isKnownInterval(interval: string): boolean {
  return Object.prototype.hasOwnProperty.call(BARS_PER_YEAR, interval);
}

/** Bars per year for an interval. An unknown one is refused
 *  (INTERVAL-CONTRACT-001): counting its bars as days gives a wrong CAGR and
 *  Sharpe that nothing marks as wrong. Bars are counted as they are, so missing
 *  ones shorten the time; the dataset section warns about them. */
export function barsPerYear(interval: string): number {
  if (!isKnownInterval(interval)) {
    throw new RangeError(
      `unsupported interval ${JSON.stringify(interval)}: annualized metrics need one of ${Object.keys(BARS_PER_YEAR).join(', ')}`,
    );
  }
  return BARS_PER_YEAR[interval];
}

export interface ExecCostFractions {
  feePct: number; // per side, fraction, >= 0
  slippagePct: number; // per side, fraction, >= 0
  sizingPct: number; // fraction of equity, clamped to [0.01, 1]
}

/**
 * Legacy execution-model unit conversion + clamping, mirroring
 * AlphaFactorForge.dc.html (runBacktestCore):
 *   fee  = Math.max(0, feePct||0) / 100
 *   slip = Math.max(0, slipPct||0) / 100
 *   size = Math.min(1, Math.max(0.01, (sizePct||100) / 100))
 * Clamping matters for edge inputs: negative fee/slip must NOT become a rebate,
 * and sizePct 0 falls back to 100% (then the 0.01 floor / 1.0 cap apply).
 */
export function toExecCostFractions(
  strat: Pick<ParamsStrategy, 'feePct' | 'slipPct' | 'sizePct'>,
): ExecCostFractions {
  return {
    feePct: Math.max(0, strat.feePct || 0) / 100,
    slippagePct: Math.max(0, strat.slipPct || 0) / 100,
    sizingPct: Math.min(1, Math.max(0.01, (strat.sizePct || 100) / 100)),
  };
}

export interface RunParamsBacktestArgs {
  candles: Candle[];
  strat: ParamsStrategy;
  interval: string;
  startEquity?: number;
  /** restrict to [from, to] candle index range (inclusive). */
  from?: number;
  to?: number;
}

/** Run a params-mode backtest end to end. Deterministic. */
export function runParamsBacktest(args: RunParamsBacktestArgs): BacktestResult {
  const { candles, strat, interval } = args;
  // STRATEGY-VALIDATION-001 — the single funnel for every manual execution
  // (panel run, Holdout segments, and each parameter-sweep variant). An
  // indicator period that cannot produce a series must fail visibly here
  // instead of reaching the indicators, where it silently becomes NaN and then
  // a confident zero-trade result.
  assertStrategyParams(strat);
  const signals = buildSignals(candles, strat);
  const { feePct, slippagePct, sizingPct } = toExecCostFractions(strat);

  const cfg: BacktestConfig = {
    exec: {
      direction: strat.direction,
      sizingPct,
      fillMode: strat.fillMode,
    },
    cost: {
      feePct,
      slippagePct,
    },
    risk: {
      stopLossPct: strat.slPct > 0 ? strat.slPct / 100 : undefined,
      takeProfitPct: strat.tpPct > 0 ? strat.tpPct / 100 : undefined,
    },
    barsPerYear: barsPerYear(interval),
    startEquity: args.startEquity,
    from: args.from,
    to: args.to,
  };

  return runBacktest(candles, signals, cfg);
}

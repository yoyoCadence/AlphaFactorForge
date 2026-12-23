// Strategy config for the UI port. One flat object (like the legacy defStrat),
// with `mode` selecting how signals are built:
//   - 'params' (Slice 1): pick a built-in entry/exit SignalId.
//   - 'blocks' (Slice 4a): AND-lists of {operand, op, operand|const} rules.
// 'code' mode (Slice 4b) will be added with a SAFE whitelist-AST interpreter —
// never new Function/eval — and stays manual-only.
//
// Percentages use the legacy UNIT convention (feePct 0.05 = 0.05%, sizePct 100
// = all-in, slPct 0 = off); backtestRunner converts these to fractions.

import type { Direction, FillMode } from '../core/backtest';

/** Built-in entry/exit signal ids (params mode). `stoch*` await a core STOCH
 *  indicator (Phase B) and are rejected at runtime until then. */
export type SignalId =
  | 'maCrossUp'
  | 'maCrossDown'
  | 'emaCrossUp'
  | 'emaCrossDown'
  | 'priceAboveSlow'
  | 'priceBelowSlow'
  | 'rsiOversold'
  | 'rsiOverbought'
  | 'macdCrossUp'
  | 'macdCrossDown'
  | 'bbLowerTouch'
  | 'bbUpperTouch'
  | 'stochOversold'
  | 'stochOverbought';

/** Comparison operators for blocks-mode rules (superset of the params ops). */
export type RuleOp = '>' | '<' | '>=' | '<=' | 'crossUp' | 'crossDown';

/** Named operands a blocks rule can reference. Limited to series the current
 *  core indicator set can produce (stoch/atr/volMa await later indicators). */
export const OPERAND_IDS = [
  'price', 'open', 'high', 'low', 'volume',
  'maFast', 'maSlow', 'ema', 'rsi',
  'macd', 'macdSignal', 'macdHist',
  'bbUpper', 'bbMid', 'bbLower',
] as const;
export type OperandId = (typeof OPERAND_IDS)[number];

/** One blocks-mode condition: `l op r`, where `r` is an operand id OR a numeric
 *  constant written as a string (e.g. "70"). All rules in a list AND together. */
export interface Rule {
  l: OperandId;
  op: RuleOp;
  r: string;
}

export interface ParamsStrategy {
  mode: 'params' | 'blocks' | 'code';
  // indicator periods
  fastMA: number;
  slowMA: number;
  emaPeriod: number;
  rsiPeriod: number;
  rsiBuy: number;
  rsiSell: number;
  macdFast: number;
  macdSlow: number;
  macdSignal: number;
  bbPeriod: number;
  bbMult: number;
  // params-mode signals
  entrySig: SignalId;
  exitSig: SignalId;
  // blocks-mode rules (AND within each list)
  entryRules: Rule[];
  exitRules: Rule[];
  // code-mode expressions (manual-only; evaluated by the safe interpreter)
  entryCode: string;
  exitCode: string;
  /** DSL-WARMUP-NOT-001 S2: present only on a code-mode strategy whose
   *  expressions use three-valued logic (see CODE_LOGIC_KLEENE). Absent means
   *  the legacy meaning. It is part of the saved definition, so it is covered
   *  by the strategy-v2 identity, and a run is always evaluated with exactly the
   *  logic its identity names. Never present outside code mode (withMode). */
  codeLogic?: CodeLogic;
  // risk (legacy percent units; 0 = off)
  slPct: number;
  tpPct: number;
  // execution + cost (legacy percent units)
  feePct: number;
  slipPct: number;
  sizePct: number;
  fillMode: FillMode;
  direction: Direction;
}

/**
 * DSL-WARMUP-NOT-001 S2 (docs/plans/dsl-warmup-not-v1.md §4.2): code-mode
 * three-valued logic. A comparison on a non-finite value is unknown (NaN)
 * instead of 0, and `!`, `&&`, `||` and the crosses follow Kleene logic, so a
 * negated condition cannot fire while an indicator is warming up or after a
 * division by zero. Without the marker, code mode keeps its legacy meaning,
 * where `!NaN` is 1.
 */
export const CODE_LOGIC_KLEENE = 'kleene-nan-v1' as const;
export type CodeLogic = typeof CODE_LOGIC_KLEENE;

/**
 * Switch the editing mode. Entering code mode from another mode is new
 * authoring, so it gets three-valued logic; leaving code mode drops the marker,
 * which no other mode carries; staying in code mode keeps whatever the
 * strategy already had, so a loaded legacy strategy stays legacy until the
 * user upgrades it explicitly (withCodeLogic).
 */
export function withMode(strategy: ParamsStrategy, mode: ParamsStrategy['mode']): ParamsStrategy {
  if (mode === strategy.mode) return strategy;
  const { codeLogic: _dropped, ...rest } = strategy;
  return mode === 'code' ? { ...rest, mode, codeLogic: CODE_LOGIC_KLEENE } : { ...rest, mode };
}

/** Explicitly move a legacy code strategy to three-valued logic. Its identity
 *  changes, and results can change on warm-up and missing-value bars. */
export function withCodeLogic(strategy: ParamsStrategy): ParamsStrategy {
  if (strategy.mode !== 'code') throw new Error('codeLogic applies to code mode only');
  return { ...strategy, codeLogic: CODE_LOGIC_KLEENE };
}

/**
 * Defaults copied verbatim from the legacy defStrat() params subset. They fill
 * what old stored definitions left out and are the base of the parity fixtures,
 * so they keep the legacy fill at the signal bar's close. What a person or the
 * app starts from is newStrategy().
 */
export function defaultStrategy(): ParamsStrategy {
  return {
    mode: 'params',
    fastMA: 9,
    slowMA: 21,
    emaPeriod: 50,
    rsiPeriod: 14,
    rsiBuy: 30,
    rsiSell: 70,
    macdFast: 12,
    macdSlow: 26,
    macdSignal: 9,
    bbPeriod: 20,
    bbMult: 2,
    entrySig: 'maCrossUp',
    exitSig: 'maCrossDown',
    entryRules: [{ l: 'maFast', op: 'crossUp', r: 'maSlow' }],
    exitRules: [{ l: 'maFast', op: 'crossDown', r: 'maSlow' }],
    entryCode: 'crossUp(macd, macdSignal)',
    exitCode: 'crossDown(macd, macdSignal)',
    slPct: 0,
    tpPct: 0,
    feePct: 0.05,
    slipPct: 0.02,
    sizePct: 100,
    fillMode: 'close',
    direction: 'long',
  };
}

/**
 * The strategy a new draft starts from (EXECUTION-TIMING-DECISION-001): the
 * defaults, filled at the next bar's open. A fill at the close of the bar that
 * gave the signal uses a price that is known only once it can no longer be
 * traded.
 */
export function newStrategy(): ParamsStrategy {
  return { ...defaultStrategy(), fillMode: 'nextOpen' };
}

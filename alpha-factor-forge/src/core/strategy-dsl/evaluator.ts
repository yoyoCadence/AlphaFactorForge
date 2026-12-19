// Pure evaluator for already-admitted `strategy-dsl-v1` / `-v2` trees.
//
// One three-valued evaluator serves both versions (DSL-WARMUP-NOT-001,
// docs/plans/dsl-warmup-not-v1.md). A comparison on a non-finite value yields
// `unknown`: `false` under v1 (its legacy meaning, so `NOT` turns warm-up into a
// signal), `null` under v2. With unknown spelled `false`, Kleene logic
// reproduces v1 exactly, so the legacy path cannot drift. Only a known-true
// root fires.

import type { Candle, Signals } from '../backtest';
import { atr, ema, highest, lowest, roc, rsi, sma, stddev, wma } from '../indicators';
import { STRATEGY_DSL_VERSION_V2, type ExprNode, type ParamSpec, type PriceSource, type StrategyDSL } from './schema';
import { validateDSL } from './validator';

export interface DslEvaluation {
  signals: Signals;
  maxLookbackBars: number;
  nodeCount: number;
  parameterCount: number;
}

/** `true`, `false`, or `null` for unknown (v2 only; v1's unknown is `false`). */
type Logical = boolean | null;

type Evaluated =
  | { type: 'number'; values: number[] }
  | { type: 'boolean'; values: Logical[] };

/** Kleene AND: false wins, then unknown. */
function kleeneAnd(left: Logical, right: Logical): Logical {
  if (left === false || right === false) return false;
  return left === true && right === true ? true : null;
}

/**
 * Kleene AND over `count` values read by `at`. A known false decides it at
 * once, so the scan returns there (long RISING/FALLING windows stay as cheap
 * as v1's early return); an unknown must NOT stop the scan, because a later
 * false still decides the result. Exported for its tests only.
 */
export function kleeneEvery(count: number, at: (index: number) => Logical): Logical {
  let all: Logical = true;
  for (let index = 0; index < count; index++) {
    const value = at(index);
    if (value === false) return false;
    all = kleeneAnd(all, value);
  }
  return all;
}

/** Kleene OR: true wins, then unknown. */
function kleeneOr(left: Logical, right: Logical): Logical {
  if (left === true || right === true) return true;
  return left === false && right === false ? false : null;
}

function source(candles: readonly Candle[], id: PriceSource): number[] {
  return candles.map((candle) => {
    if (id === 'OPEN') return candle.o;
    if (id === 'HIGH') return candle.h;
    if (id === 'LOW') return candle.l;
    if (id === 'VOLUME') return candle.v;
    if (id === 'HLC3') return (candle.h + candle.l + candle.c) / 3;
    return candle.c;
  });
}

function parameterValues(dsl: StrategyDSL): Map<string, number> {
  return new Map(Object.entries(dsl.params).map(([name, spec]) => [
    name,
    typeof spec === 'number' ? spec : (spec as ParamSpec).default,
  ]));
}

function scalar(value: number | string | undefined, values: ReadonlyMap<string, number>): number {
  if (typeof value === 'number') return value;
  return values.get((value as string).slice(1)) as number;
}

function numeric(result: Evaluated): number[] {
  if (result.type !== 'number') throw new TypeError('validated DSL type invariant failed');
  return result.values;
}

function logical(result: Evaluated): Logical[] {
  if (result.type !== 'boolean') throw new TypeError('validated DSL type invariant failed');
  return result.values;
}

function evaluate(
  node: ExprNode,
  candles: readonly Candle[],
  values: ReadonlyMap<string, number>,
  unknown: Logical,
): Evaluated {
  if ('ind' in node) {
    if (['CLOSE', 'OPEN', 'HIGH', 'LOW', 'HLC3'].includes(node.ind)) {
      return { type: 'number', values: source(candles, node.ind as PriceSource) };
    }
    const length = scalar(node.len, values);
    if (node.ind === 'ATR') {
      return {
        type: 'number',
        values: atr(source(candles, 'HIGH'), source(candles, 'LOW'), source(candles, 'CLOSE'), length),
      };
    }
    const input = source(candles, node.src as PriceSource);
    if (node.ind === 'EMA') return { type: 'number', values: ema(input, length) };
    if (node.ind === 'SMA') return { type: 'number', values: sma(input, length) };
    if (node.ind === 'WMA') return { type: 'number', values: wma(input, length) };
    if (node.ind === 'RSI') return { type: 'number', values: rsi(input, length) };
    if (node.ind === 'ROC') return { type: 'number', values: roc(input, length) };
    if (node.ind === 'STDDEV') return { type: 'number', values: stddev(input, length) };
    if (node.ind === 'HIGHEST') return { type: 'number', values: highest(input, length) };
    return { type: 'number', values: lowest(input, length) };
  }

  if (node.op === 'CONST') {
    return { type: 'number', values: new Array(candles.length).fill(scalar(node.v, values)) };
  }
  const children = (node.args ?? []).map((child) => evaluate(child, candles, values, unknown));
  if (node.op === 'SHIFT') {
    const offset = scalar(node.n, values);
    if (children[0].type === 'boolean') {
      const input = logical(children[0]);
      return { type: 'boolean', values: input.map((_, index) => (index >= offset ? input[index - offset] : unknown)) };
    }
    const input = numeric(children[0]);
    return { type: 'number', values: input.map((_, index) => index >= offset ? input[index - offset] : Number.NaN) };
  }
  if (node.op === 'RISING' || node.op === 'FALLING') {
    const input = numeric(children[0]);
    const periods = scalar(node.n, values);
    return {
      type: 'boolean',
      values: input.map((_, index) => {
        if (index < periods) return unknown;
        // Kleene AND over the window's pairs: one finite pair against the
        // direction is false even if another pair is unknown.
        return kleeneEvery(periods, (offset) => {
          const current = input[index - offset];
          const previous = input[index - offset - 1];
          return Number.isFinite(current) && Number.isFinite(previous)
            ? (node.op === 'RISING' ? current > previous : current < previous)
            : unknown;
        });
      }),
    };
  }
  if (node.op === 'AND' || node.op === 'OR') {
    const left = logical(children[0]);
    const right = logical(children[1]);
    return { type: 'boolean', values: left.map((value, index) => node.op === 'AND' ? kleeneAnd(value, right[index]) : kleeneOr(value, right[index])) };
  }
  if (node.op === 'NOT') {
    return { type: 'boolean', values: logical(children[0]).map((value) => (value === null ? null : !value)) };
  }
  const left = numeric(children[0]);
  const right = children[1] ? numeric(children[1]) : [];
  if (['GT', 'LT', 'GTE', 'LTE', 'CROSS_UP', 'CROSS_DOWN'].includes(node.op)) {
    // A comparison is unknown when either side is not finite.
    const compare = (a: number, b: number, op: string): Logical => {
      if (!Number.isFinite(a) || !Number.isFinite(b)) return unknown;
      if (op === 'GT') return a > b;
      if (op === 'LT') return a < b;
      if (op === 'GTE') return a >= b;
      return a <= b;
    };
    return {
      type: 'boolean',
      values: left.map((a, index) => {
        const b = right[index];
        if (node.op !== 'CROSS_UP' && node.op !== 'CROSS_DOWN') return compare(a, b, node.op);
        // A cross is the Kleene AND of the previous bar's and the current
        // bar's comparisons; bar 0 has no previous bar.
        const [before, now] = node.op === 'CROSS_UP' ? ['LTE', 'GT'] : ['GTE', 'LT'];
        const previous = index === 0 ? unknown : compare(left[index - 1], right[index - 1], before);
        return kleeneAnd(previous, compare(a, b, now));
      }),
    };
  }
  return {
    type: 'number',
    values: left.map((a, index) => {
      if (node.op === 'ABS') return Number.isFinite(a) ? Math.abs(a) : Number.NaN;
      const b = right[index];
      if (!Number.isFinite(a) || !Number.isFinite(b)) return Number.NaN;
      if (node.op === 'ADD') return a + b;
      if (node.op === 'SUB') return a - b;
      if (node.op === 'MUL') return a * b;
      if (node.op === 'DIV') return b === 0 ? Number.NaN : a / b;
      if (node.op === 'MIN') return Math.min(a, b);
      if (node.op === 'MAX') return Math.max(a, b);
      const high = numeric(children[2])[index];
      return Number.isFinite(high) ? Math.min(Math.max(a, b), high) : Number.NaN;
    }),
  };
}

export function evaluateDSL(candles: readonly Candle[], input: unknown): DslEvaluation {
  const validation = validateDSL(input);
  if (!validation.ok) throw new RangeError(`invalid ${validation.errors.join('; ')}`);
  const dsl = input as StrategyDSL;
  const values = parameterValues(dsl);
  const unknown: Logical = dsl.version === STRATEGY_DSL_VERSION_V2 ? null : false;
  // Only a known-true root fires.
  const fires = (result: Evaluated) => logical(result).map((value) => value === true);
  return {
    signals: {
      entry: fires(evaluate(dsl.entry, candles, values, unknown)),
      exit: fires(evaluate(dsl.exit, candles, values, unknown)),
    },
    maxLookbackBars: validation.maxLookbackBars,
    nodeCount: validation.nodeCount,
    parameterCount: validation.parameterCount,
  };
}

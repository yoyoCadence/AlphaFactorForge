// TEST-NO-LOOKAHEAD-001: no signal or indicator may read a bar that has not
// happened yet. Stated as a property, for every bar count k:
//
//   the first k results computed from all bars
//     = the results computed from only the first k bars
//     = the first k results after every later bar is replaced.
//
// It covers every indicator and all four signal builders (params, blocks,
// code, DSL). The Rust port has the same property in
// src-tauri/src/discovery_core/no_lookahead_tests.rs.
import { describe, expect, it } from 'vitest';
import type { Candle } from '../core/backtest';
import * as ind from '../core/indicators';
import { evaluateDSL } from '../core/strategy-dsl/evaluator';
import {
  INDICATOR_WHITELIST, STRATEGY_DSL_VERSIONS, type ExprNode, type IndicatorName,
} from '../core/strategy-dsl/schema';
import { mulberry32 } from './sampleData';
import { CODE_LOGIC_KLEENE, OPERAND_IDS, defaultStrategy, type ParamsStrategy, type RuleOp } from './strategy';
import { SUPPORTED_SIGNALS, buildSignals, type SignalSeries } from './strategySignals';

const BARS = 160;
const SEEDS = [1, 2, 3];

/** A volatile walk: strong enough swings that every signal fires. */
function walk(seed: number, bars = BARS): Candle[] {
  const rand = mulberry32(seed);
  let price = 100;
  return Array.from({ length: bars }, (_, i) => {
    const o = price;
    const c = Math.max(1, o * (1 + (rand() - 0.5) * 0.08 + Math.sin(i / 9) * 0.015));
    const h = Math.max(o, c) * (1 + rand() * 0.01);
    const l = Math.min(o, c) * (1 - rand() * 0.01);
    price = c;
    return { t: i * 3_600_000, o, h, l, c, v: 100 + rand() * 200 };
  });
}

type Series = readonly (number | boolean)[];

/** First bar whose result depends on a later bar, or null. */
function firstLeak(compute: (candles: Candle[]) => Series[], candles: Candle[]): string | null {
  const full = compute(candles);
  // Prices far outside the walk, so any read of a later bar changes a result.
  const other = walk(99, candles.length).map((bar) => ({
    ...bar, o: bar.o * 7, h: bar.h * 7, l: bar.l * 7, c: bar.c * 7, v: bar.v * 7,
  }));
  for (let k = 1; k < candles.length; k++) {
    const past = candles.slice(0, k);
    const variants = { truncated: past, replaced: [...past, ...other.slice(k)] };
    for (const [name, input] of Object.entries(variants)) {
      const got = compute(input);
      for (let s = 0; s < full.length; s++) {
        for (let i = 0; i < k; i++) {
          if (!Object.is(got[s][i], full[s][i])) return `series ${s}, bar ${i}, ${k} bars known, ${name}`;
        }
      }
    }
  }
  return null;
}

const pair = (signals: SignalSeries): Series[] => [signals.entry, signals.exit];
const fires = (series: Series): boolean => series.some((value) => value === true);
const closes = (candles: Candle[]) => candles.map((c) => c.c);
const ohlc = (candles: Candle[]) => [candles.map((c) => c.h), candles.map((c) => c.l), closes(candles)] as const;

/** Short periods, so warm-up ends early and most bars are really compared. */
function shortStrategy(over: Partial<ParamsStrategy> = {}): ParamsStrategy {
  return {
    ...defaultStrategy(),
    fastMA: 3, slowMA: 8, emaPeriod: 10, rsiPeriod: 5, rsiBuy: 40, rsiSell: 60,
    macdFast: 4, macdSlow: 9, macdSignal: 3, bbPeriod: 8, bbMult: 1,
    ...over,
  };
}

describe('no signal reads a future bar', () => {
  it('detects a leak of one bar, and one that only rescales by the whole series', () => {
    const candles = walk(1);
    const nextBar = (c: Candle[]): Series[] => [c.map((bar, i) => i + 1 < c.length && c[i + 1].c > bar.c)];
    const rescaled = (c: Candle[]): Series[] => {
      const max = Math.max(...closes(c));
      return [c.map((bar) => bar.c / max)];
    };
    expect(firstLeak(nextBar, candles)).not.toBeNull();
    expect(firstLeak(rescaled, candles)).not.toBeNull();
  });

  const indicators: Record<string, (c: Candle[]) => Series[]> = {
    sma: (c) => [ind.sma(closes(c), 7)],
    ema: (c) => [ind.ema(closes(c), 7)],
    wma: (c) => [ind.wma(closes(c), 7)],
    rsi: (c) => [ind.rsi(closes(c), 7)],
    macd: (c) => { const m = ind.macd(closes(c), 4, 9, 3); return [m.macd, m.signal, m.hist]; },
    trueRange: (c) => [ind.trueRange(...ohlc(c))],
    atr: (c) => [ind.atr(...ohlc(c), 7)],
    bbands: (c) => { const b = ind.bbands(closes(c), 7, 2); return [b.upper, b.middle, b.lower]; },
    stddev: (c) => [ind.stddev(closes(c), 7)],
    highest: (c) => [ind.highest(closes(c), 7)],
    lowest: (c) => [ind.lowest(closes(c), 7)],
    roc: (c) => [ind.roc(closes(c), 7)],
  };

  it('covers every exported indicator', () => {
    const exported = Object.entries(ind).filter(([, value]) => typeof value === 'function').map(([name]) => name);
    expect(Object.keys(indicators).sort()).toEqual(exported.sort());
  });

  it.each(Object.keys(indicators))('indicator %s', (name) => {
    for (const seed of SEEDS) {
      const candles = walk(seed);
      expect(indicators[name](candles)[0].some((v) => Number.isFinite(v))).toBe(true);
      expect(firstLeak(indicators[name], candles), `seed ${seed}`).toBeNull();
    }
  });

  it.each(SUPPORTED_SIGNALS)('params signal %s', (id) => {
    const strategy = shortStrategy({ entrySig: id, exitSig: id });
    let fired = false;
    for (const seed of SEEDS) {
      const candles = walk(seed);
      fired ||= fires(buildSignals(candles, strategy).entry);
      expect(firstLeak((c) => pair(buildSignals(c, strategy)), candles), `seed ${seed}`).toBeNull();
    }
    expect(fired).toBe(true);
  });

  it.each(OPERAND_IDS)('blocks operand %s', (operand) => {
    // Compared with its own typical level, so the rule is true on some bars.
    const level: Partial<Record<string, string>> = { rsi: '50', macd: '0', macdSignal: '0', macdHist: '0', volume: '200' };
    const right = level[operand] ?? (operand === 'price' ? 'maSlow' : 'price');
    let fired = false;
    for (const [up, down] of [['>', '<='], ['>=', '<'], ['crossUp', 'crossDown']] as [RuleOp, RuleOp][]) {
      const strategy = shortStrategy({
        mode: 'blocks',
        entryRules: [{ l: operand, op: up, r: right }],
        exitRules: [{ l: operand, op: down, r: right }],
      });
      for (const seed of SEEDS) {
        const candles = walk(seed);
        const signals = buildSignals(candles, strategy);
        fired ||= fires(signals.entry) || fires(signals.exit);
        expect(firstLeak((c) => pair(buildSignals(c, strategy)), candles), `${up} seed ${seed}`).toBeNull();
      }
    }
    expect(fired).toBe(true);
  });

  it.each([undefined, CODE_LOGIC_KLEENE])('code expressions, logic %s', (codeLogic) => {
    const strategy = shortStrategy({
      mode: 'code',
      entryCode: '(crossUp(maFast, maSlow) || prev(rsi) < 45) && !(price > bbUpper)',
      exitCode: 'crossDown(macd, macdSignal) || prev(price) > high * 1.02 || volume / 2 != 100 && low - open > 0',
      ...(codeLogic ? { codeLogic } : {}),
    });
    for (const seed of SEEDS) {
      const candles = walk(seed);
      const signals = buildSignals(candles, strategy);
      expect(fires(signals.entry) && fires(signals.exit)).toBe(true);
      expect(firstLeak((c) => pair(buildSignals(c, strategy)), candles), `seed ${seed}`).toBeNull();
    }
  });
});

describe.each(STRATEGY_DSL_VERSIONS)('no %s node reads a future bar', (version) => {
  const PRICE_ONLY: IndicatorName[] = ['CLOSE', 'OPEN', 'HIGH', 'LOW', 'HLC3'];
  const leaf = (name: IndicatorName, len = 5): ExprNode =>
    PRICE_ONLY.includes(name) ? { ind: name } : name === 'ATR' ? { ind: name, len } : { ind: name, src: 'CLOSE', len };
  const close: ExprNode = { ind: 'CLOSE' };
  const slow: ExprNode = { ind: 'SMA', src: 'CLOSE', len: 6 };
  const num = (v: number): ExprNode => ({ op: 'CONST', v });
  const op = (name: string, ...args: ExprNode[]) => ({ op: name, args }) as ExprNode;

  const check = (entry: ExprNode, exit: ExprNode) => {
    const dsl = { version, name: 'no lookahead', params: {}, entry, exit };
    let fired = false;
    for (const seed of SEEDS) {
      const candles = walk(seed);
      const { signals } = evaluateDSL(candles, dsl);
      fired ||= fires(signals.entry) || fires(signals.exit);
      expect(firstLeak((c) => pair(evaluateDSL(c, dsl).signals), candles), `seed ${seed}`).toBeNull();
    }
    expect(fired).toBe(true);
  };

  it.each(INDICATOR_WHITELIST)('indicator %s', (name) => {
    // Against its own value two bars ago: needs no knowledge of its scale.
    const past = { op: 'SHIFT', args: [leaf(name)], n: 2 } as ExprNode;
    check(op('GT', leaf(name), past), op('CROSS_DOWN', leaf(name), past));
  });

  it('operators', () => {
    const above = op('GT', close, slow);
    check(op('AND', op('GTE', close, slow), op('NOT', op('LT', { ind: 'RSI', src: 'CLOSE', len: 5 }, num(45)))),
      op('OR', op('LTE', close, op('MUL', slow, num(0.97))), op('CROSS_UP', close, slow)));
    check({ op: 'RISING', args: [close], n: 3 } as ExprNode, { op: 'FALLING', args: [slow], n: 3 } as ExprNode);
    check({ op: 'SHIFT', args: [above], n: 2 } as ExprNode, { op: 'SHIFT', args: [op('LT', close, slow)], n: 1 } as ExprNode);
    check(op('GT', op('ABS', op('SUB', close, slow)), op('DIV', slow, num(20))),
      op('LT', op('MIN', close, slow), op('MAX', op('ADD', close, num(-2)), slow)));
    check(op('GT', op('CLAMP', close, num(50), num(150)), slow), op('NOT', above));
  });
});

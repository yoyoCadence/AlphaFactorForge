// DSL-WARMUP-NOT-001 S2: code-mode three-valued logic behind the
// `codeLogic: kleene-nan-v1` marker (docs/plans/dsl-warmup-not-v1.md §4.2).
import { describe, expect, it } from 'vitest';
import { strategyHash } from '../core/hashing';
import type { StrategyDef } from '../tauri-client/commands';
import { compileExpression, isTruthy, type ExpressionLogic } from './exprInterpreter';
import { manualStrategyDefinition } from './manualStrategyDefinition';
import { buildCodeSignals } from './strategySignals';
import { strategyFromDef } from './strategyLibrary';
import {
  CODE_LOGIC_KLEENE,
  defaultStrategy,
  OPERAND_IDS,
  withCodeLogic,
  withMode,
  type ParamsStrategy,
} from './strategy';

const NAN = Number.NaN;
/** rsi warms up for two bars; bar 3 is a doji (high == low). */
const SERIES: Record<string, number[]> = {
  rsi: [NAN, NAN, 75, 60, 40],
  price: [1, 2, 3, 4, 5],
  high: [1.5, 2.5, 3.5, 4, 5.5],
  low: [0.5, 1.5, 2.5, 4, 4.5],
  maFast: [NAN, 3, 4, 1, 5],
  maSlow: [2, 2, 2, 2, 2],
};

function values(source: string, logic: ExpressionLogic): number[] {
  const compiled = compileExpression(source, OPERAND_IDS, undefined, logic);
  return SERIES.price.map((_, i) => compiled.evaluate(SERIES, i));
}

function fires(source: string, logic: ExpressionLogic): boolean[] {
  return values(source, logic).map(isTruthy);
}

describe('code-mode three-valued logic', () => {
  it('keeps every negation of a warm-up comparison from firing', () => {
    // The legacy evaluator fires on bars 0 and 1 for all three spellings.
    for (const source of ['!(rsi > 70)', '(rsi > 70) == 0', '1 - (rsi > 70)']) {
      expect(fires(source, 'legacy'), source).toEqual([true, true, false, true, true]);
      expect(fires(source, 'kleene'), source).toEqual([false, false, false, true, true]);
      expect(values(source, 'kleene').slice(0, 2).every(Number.isNaN), source).toBe(true);
    }
  });

  it('applies Kleene AND and OR: false beats unknown for AND, true beats it for OR', () => {
    // AND(unknown, false) is false, so its negation fires during warm-up.
    expect(fires('!((rsi > 70) && (price > 100))', 'kleene')).toEqual([true, true, true, true, true]);
    // OR(unknown, false) stays unknown, so its negation does not.
    expect(fires('!((rsi > 70) || (price > 100))', 'kleene')).toEqual([false, false, false, true, true]);
    // OR(unknown, true) is true.
    expect(fires('(rsi > 70) || (price > 0)', 'kleene')).toEqual([true, true, true, true, true]);
    expect(fires('(rsi > 70) && (price > 0)', 'kleene')).toEqual([false, false, true, false, false]);
  });

  it('treats a division by zero mid-series as unknown', () => {
    const source = '!((price - low) / (high - low) > 0.5)';
    expect(fires(source, 'legacy')[3]).toBe(true);
    expect(fires(source, 'kleene')).toEqual([true, true, true, false, true]);
  });

  it('makes a cross the Kleene AND of the previous and current bars', () => {
    // Bar 1: the previous maFast is missing and maFast > maSlow now, so a
    // cross is possible but unknown; legacy calls it 0 and its negation fires.
    expect(fires('!crossUp(maFast, maSlow)', 'legacy')[1]).toBe(true);
    expect(fires('!crossUp(maFast, maSlow)', 'kleene')[1]).toBe(false);
    // Bar 0 has no previous bar, but maFast is missing too: unknown.
    expect(fires('!crossUp(maFast, maSlow)', 'kleene')[0]).toBe(false);
    // Bar 3: maFast 1 is not above maSlow 2, so no cross up is known regardless.
    expect(fires('!crossUp(maFast, maSlow)', 'kleene')[3]).toBe(true);
    expect(fires('crossUp(maFast, maSlow)', 'kleene')).toEqual([false, false, false, false, true]);
    expect(fires('crossDown(maFast, maSlow)', 'kleene')).toEqual([false, false, false, true, false]);
  });

  it('leaves expressions without negation or arithmetic on conditions unchanged', () => {
    for (const source of ['rsi > 70', 'rsi < 70 && price > 1', 'rsi > 70 || price > 4', 'crossUp(maFast, maSlow)', 'prev(price) < price']) {
      expect(fires(source, 'kleene'), source).toEqual(fires(source, 'legacy'));
    }
  });
});

function codeStrategy(overrides: Partial<ParamsStrategy> = {}): ParamsStrategy {
  return { ...withMode(defaultStrategy(), 'code'), entryCode: '!(rsi > 70)', exitCode: 'rsi < 30', ...overrides };
}

describe('the codeLogic marker', () => {
  it('is set on entering code mode, dropped on leaving it, and kept within it', () => {
    const params = defaultStrategy();
    expect('codeLogic' in params).toBe(false);
    const code = withMode(params, 'code');
    expect(code.codeLogic).toBe(CODE_LOGIC_KLEENE);
    expect('codeLogic' in withMode(code, 'params')).toBe(false);
    expect('codeLogic' in withMode(code, 'blocks')).toBe(false);
    const { codeLogic: _legacy, ...unmarked } = code;
    expect(withMode(unmarked, 'code')).toBe(unmarked);
    expect(withCodeLogic(unmarked).codeLogic).toBe(CODE_LOGIC_KLEENE);
    expect(() => withCodeLogic(params)).toThrow(/code mode only/);
  });

  it('selects the logic code signals are built with', () => {
    const candles = Array.from({ length: 30 }, (_, i) => ({ t: i * 60_000, o: 10, h: 11, l: 9, c: 10 + (i % 3), v: 1 }));
    const marked = buildCodeSignals(candles, codeStrategy());
    const { codeLogic: _x, ...legacy } = codeStrategy();
    const unmarked = buildCodeSignals(candles, legacy);
    // RSI(14) is unknown before bar 14: legacy negation fires there, Kleene does not.
    expect(unmarked.entry.slice(1, 14).every(Boolean)).toBe(true);
    expect(marked.entry.slice(0, 14).some(Boolean)).toBe(false);
    expect(marked.entry.slice(14)).toEqual(unmarked.entry.slice(14));
  });

  it('is saved exactly as carried in code mode and never in another mode', async () => {
    const marked = manualStrategyDefinition(codeStrategy());
    expect(marked.codeLogic).toBe(CODE_LOGIC_KLEENE);
    const { codeLogic: _y, ...legacy } = codeStrategy();
    expect('codeLogic' in manualStrategyDefinition(legacy)).toBe(false);
    const stray = { ...defaultStrategy(), codeLogic: CODE_LOGIC_KLEENE };
    expect('codeLogic' in manualStrategyDefinition(stray)).toBe(false);
    // Params definitions (and so their identities) are what they were before S2.
    expect(JSON.stringify(manualStrategyDefinition(stray))).toBe(JSON.stringify(manualStrategyDefinition(defaultStrategy())));
    const exec = { feePct: 0.05, slippagePct: 0.02 };
    expect(await strategyHash(marked, exec)).not.toBe(await strategyHash(manualStrategyDefinition(legacy), exec));
  });

  it('pins the marked definition and hash that Rust must reproduce', async () => {
    // Same literal as identity/manual_definition/tests.rs.
    const definition = manualStrategyDefinition(codeStrategy());
    expect(JSON.stringify(definition)).toBe(MARKED_CODE_DEFINITION_JSON);
    expect(await strategyHash(definition, { feePct: 0.05, slippagePct: 0.02 })).toBe(MARKED_CODE_HASH);
  });

  it('loads back, and refuses it outside code mode or with an unknown value', () => {
    const row = (definition: object): StrategyDef => ({
      id: 1,
      name: 'code',
      type: (definition as { mode: string }).mode,
      dsl_json: null,
      original_definition_json: JSON.stringify(definition),
      param_schema_json: null,
      strategy_hash: 'strategy-v2:unused',
      created_at: '',
      updated_at: '',
      source: 'manual',
      lifecycle: 'draft',
      parent_strategy_id: null,
    } as unknown as StrategyDef);
    const marked = manualStrategyDefinition(codeStrategy());
    expect(strategyFromDef(row(marked)).codeLogic).toBe(CODE_LOGIC_KLEENE);
    const { codeLogic: _z, ...legacy } = marked;
    expect('codeLogic' in strategyFromDef(row(legacy))).toBe(false);
    expect(() => strategyFromDef(row({ ...manualStrategyDefinition(defaultStrategy()), codeLogic: CODE_LOGIC_KLEENE }))).toThrow(/codeLogic/);
    expect(() => strategyFromDef(row({ ...marked, codeLogic: 'kleene-nan-v2' }))).toThrow(/codeLogic/);
  });
});

const MARKED_CODE_DEFINITION_JSON =
  '{"mode":"code","fastMA":9,"slowMA":21,"emaPeriod":50,"rsiPeriod":14,"rsiBuy":30,"rsiSell":70,"macdFast":12,"macdSlow":26,"macdSignal":9,"bbPeriod":20,"bbMult":2,"entrySig":"maCrossUp","exitSig":"maCrossDown","entryRules":[{"l":"maFast","op":"crossUp","r":"maSlow"}],"exitRules":[{"l":"maFast","op":"crossDown","r":"maSlow"}],"entryCode":"!(rsi > 70)","exitCode":"rsi < 30","slPct":0,"tpPct":0,"feePct":0.05,"slipPct":0.02,"sizePct":100,"fillMode":"close","direction":"long","codeLogic":"kleene-nan-v1","definitionVersion":"manual-strategy-definition-v1","numericPolicy":"json-f64-roundtrip-v1"}';
const MARKED_CODE_HASH = 'strategy-v2:ccd071ceb23e174222e37e4f1aa059aab4817e72e0116172ba0faef34ce286bd';

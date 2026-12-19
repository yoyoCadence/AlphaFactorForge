// DSL-WARMUP-NOT-001: the strategy-dsl-v2 TS/Rust parity fixture. Its
// expectations come from an independent three-valued reference
// (scripts/author-strategy-dsl-v2-fixture.py), not from either evaluator.
import { describe, expect, it } from 'vitest';
import fixtureV1 from '../../../fixtures/rs-core/strategy-dsl-v1.json';
import fixtureV2 from '../../../fixtures/rs-core/strategy-dsl-v2.json';
import { evaluateDSL, kleeneEvery } from './evaluator';
import { STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSION_V2 } from './schema';
import { validateDSL } from './validator';

function asVersion<T extends { version: string }>(dsl: T, version: string): T {
  return { ...dsl, version };
}

function hasNot(node: unknown): boolean {
  if (node === null || typeof node !== 'object') return false;
  const object = node as { op?: unknown; args?: unknown };
  return object.op === 'NOT' || (Array.isArray(object.args) && object.args.some(hasNot));
}

describe('strategy-dsl-v2 three-valued parity fixture', () => {
  it('pins v2 signals and, for the same tree, the legacy v1 signals', () => {
    expect(fixtureV2.contractVersion).toBe(STRATEGY_DSL_VERSION_V2);
    expect(fixtureV2.validCases.length).toBeGreaterThanOrEqual(7);
    for (const testCase of fixtureV2.validCases) {
      expect(testCase.dsl.version, testCase.id).toBe(STRATEGY_DSL_VERSION_V2);
      expect(validateDSL(testCase.dsl).ok, testCase.id).toBe(true);
      const v2 = evaluateDSL(fixtureV2.candles, testCase.dsl);
      expect(v2.signals.entry, testCase.id).toEqual(testCase.expected.entry);
      expect(v2.signals.exit, testCase.id).toEqual(testCase.expected.exit);
      const v1 = evaluateDSL(fixtureV2.candles, asVersion(testCase.dsl, STRATEGY_DSL_VERSION));
      expect(v1.signals.entry, testCase.id).toEqual(testCase.legacyV1.entry);
      expect(v1.signals.exit, testCase.id).toEqual(testCase.legacyV1.exit);
    }
  });

  it('keeps every NOT-free v1 case identical under v2 (P1)', () => {
    let withNot = 0;
    for (const testCase of fixtureV1.validCases) {
      const v2 = evaluateDSL(fixtureV1.candles, asVersion(testCase.dsl, STRATEGY_DSL_VERSION_V2));
      const same = JSON.stringify(v2.signals) === JSON.stringify({
        entry: testCase.expected.entry,
        exit: testCase.expected.exit,
      });
      if (hasNot(testCase.dsl.entry) || hasNot(testCase.dsl.exit)) {
        withNot++;
        expect(same, testCase.id).toBe(false);
      } else {
        expect(same, testCase.id).toBe(true);
      }
    }
    expect(withNot).toBe(1);
  });

  it('admits exactly the two DSL versions', () => {
    const [first] = fixtureV2.validCases;
    expect(validateDSL(asVersion(first.dsl, 'strategy-dsl-v3')).errors).toContain(
      'DSL.version must be "strategy-dsl-v1" or "strategy-dsl-v2"',
    );
  });
});

describe('three-valued window scan', () => {
  it('stops at a known false but not at an unknown', () => {
    const values = [true, null, false];
    const stops = kleeneEvery(10, (index) => {
      if (index >= values.length) throw new Error('scanned past a known false');
      return values[index];
    });
    expect(stops).toBe(false);
    expect(kleeneEvery(3, (index) => [null, true, false][index])).toBe(false);
    expect(kleeneEvery(2, (index) => [true, null][index])).toBe(null);
    expect(kleeneEvery(2, () => true)).toBe(true);
  });
});

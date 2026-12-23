// DSL-NAME-FALSEPOS-001: `name` is scanned with code-shaped tokens only.
// The shared fixture pins TS/Rust parity; the properties below pin that the
// narrower scan never refuses a name the old payload-wide scan admitted.
import { describe, expect, it } from 'vitest';
import fixture from '../../../fixtures/rs-core/strategy-dsl-name-scan-v1.json';
import fixtureV2 from '../../../fixtures/rs-core/strategy-dsl-v2.json';
import { STRATEGY_DSL_VERSION } from './schema';
import { NAME_SUSPICIOUS, PAYLOAD_SUSPICIOUS, validateDSL } from './validator';

const base = fixtureV2.validCases[0].dsl;

function named(name: string, version = base.version): Record<string, unknown> {
  return { ...base, version, name };
}

/** The scan before this change: every token, anywhere in the payload. */
function oldScanRefuses(document: unknown): boolean {
  const raw = JSON.stringify(document).toLowerCase();
  return PAYLOAD_SUSPICIOUS.some((token) => raw.includes(token));
}

function suspicious(document: unknown): string[] {
  return validateDSL(document).errors.filter((error) => error.startsWith('suspicious token'));
}

describe('DSL name scan', () => {
  it('admits ordinary names the word list used to refuse, in both versions', () => {
    for (const name of fixture.admitted) {
      for (const version of [STRATEGY_DSL_VERSION, base.version]) {
        expect(validateDSL(named(name, version)).ok, `${version} ${name}`).toBe(true);
      }
      expect(oldScanRefuses(named(name)), `${name} was refused before`).toBe(true);
    }
  });

  it('still refuses code-shaped names, naming the token', () => {
    for (const { name, token } of fixture.refused) {
      const errors = suspicious(named(name));
      expect(errors, name).toContain(`suspicious token in name: "${token}"`);
    }
  });

  it('never refuses a name the old scan admitted', () => {
    // Every name token contains a general token...
    for (const token of NAME_SUSPICIOUS) {
      expect(PAYLOAD_SUSPICIOUS.some((general) => token.includes(general)), token).toBe(true);
    }
    // ...so over random names, new refusal implies old refusal.
    const pieces = ['eval', '(', '.', 'window', 'process', 'fs', 'for', '=', '>', '`', 'x', ' ', 'fetch',
      "'", 'import', 'constructor', 'prototype', '__proto__', 'set', 'timeout', 'while', 'document',
      'read', 'file', 'new ', 'function', 'local', 'storage', 'global', 'this', 'require', 'child_'];
    let state = 0x5eed;
    const next = (bound: number) => {
      state = (Math.imul(state, 1103515245) + 12345) >>> 0;
      return state % bound;
    };
    let refusedNow = 0;
    for (let i = 0; i < 3000; i++) {
      const name = Array.from({ length: 1 + next(5) }, () => pieces[next(pieces.length)]).join('');
      const document = named(name.trim() || 'x');
      if (suspicious(document).length > 0) {
        refusedNow++;
        expect(oldScanRefuses(document), name).toBe(true);
      }
    }
    expect(refusedNow).toBeGreaterThan(200);
  });

  it('keeps scanning everything but the name with the general list', () => {
    const smuggled = structuredClone(base) as Record<string, unknown>;
    smuggled.params = { process: 2 };
    expect(suspicious(smuggled)).toContain('suspicious token in payload: "process"');
  });
});

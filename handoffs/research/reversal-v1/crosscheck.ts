// The same rules, run by AlphaFactorForge's own Strategy DSL evaluator and backtest engine (called by crosscheck.py).
import { readFileSync, writeFileSync } from 'node:fs';
import { runBacktest, type Candle } from '../../../alpha-factor-forge/src/core/backtest';
import { evaluateDSL } from '../../../alpha-factor-forge/src/core/strategy-dsl/evaluator';
import { validateDSL } from '../../../alpha-factor-forge/src/core/strategy-dsl/validator';

const n = (v: number) => ({ op: 'CONST', v });
const close = { ind: 'CLOSE' };
const lo = { ind: 'LOWEST', src: 'LOW', len: 9 };
const hi = { ind: 'HIGHEST', src: 'HIGH', len: 9 };
const rsv = { op: 'DIV', args: [{ op: 'SUB', args: [close, lo] }, { op: 'SUB', args: [hi, lo] }] };
const sma = (len: number) => ({ ind: 'SMA', src: 'CLOSE', len });
const le = (a: object, b: object) => ({ op: 'LTE', args: [a, b] });
const gt = (a: object, b: object) => ({ op: 'GT', args: [a, b] });
const and = (...args: object[]) => ({ op: 'AND', args });
const exit = { op: 'GTE', args: [rsv, n(0.8)] };
const RULES: Record<string, { entry: object; exit: object }> = {
  rsv5: { entry: le(rsv, n(0.05)), exit },
  rsv1: { entry: le(rsv, n(0.01)), exit },
  rsv5_ma60: { entry: and(le(rsv, n(0.05)), gt(close, sma(60))), exit },
  rsv5_deduction: { entry: and(le(rsv, n(0.05)), gt(close, { op: 'SHIFT', args: [close], n: 19 })), exit },
};

const [input, output] = process.argv.slice(-2);
const data = JSON.parse(readFileSync(input, 'utf8')) as { fee: number; names: Record<string, Candle[]> };
const out: Record<string, unknown> = {};
for (const [rule, tree] of Object.entries(RULES)) {
  const dsl = { version: 'strategy-dsl-v2', name: rule, params: {}, ...tree };
  const check = validateDSL(dsl);
  if (!check.ok) throw new Error(`${rule}: ${check.errors.join('; ')}`);
  for (const [name, candles] of Object.entries(data.names)) {
    const r = runBacktest(candles, evaluateDSL(candles, dsl).signals, {
      exec: { direction: 'long', sizingPct: 1, fillMode: 'nextOpen' }, cost: { feePct: data.fee, slippagePct: 0 }, barsPerYear: 365,
    });
    out[`${rule}|${name}`] = { equity: r.equity.map((e) => (e as unknown as Record<string, number>).equity ?? (e as unknown as Record<string, number>).value), trades: r.trades };
  }
}
writeFileSync(output, JSON.stringify(out));

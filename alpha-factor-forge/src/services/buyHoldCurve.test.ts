import { expect, it } from 'vitest';
import type { Candle } from '../core/backtest';
import { runDeterministicBenchmarks } from './benchmarks';
import { runBuyHold } from './buyHoldCurve';

const candles: Candle[] = Array.from({ length: 120 }, (_, i) => {
  const c = 50 + 9 * Math.sin(i / 7) + i * 0.05;
  return { t: i * 3_600_000, o: c - 0.2, h: c + 0.8, l: c - 0.9, c, v: 10 };
});

it.each([
  { feePct: 0, slipPct: 0 },
  { feePct: 0.1, slipPct: 0.05 },
  { feePct: -1, slipPct: 2 },
])('is the benchmark suite\'s buy-and-hold with costs %o', (costs) => {
  for (const startEquity of [undefined, 10_000, 250]) {
    for (const interval of ['1h', '1d']) {
      const args = { candles, interval, costs, startEquity };
      const suite = runDeterministicBenchmarks(args).find((run) => run.id === 'buyHold')!.result;
      const own = runBuyHold(args);
      expect(own).toEqual(suite);
      expect(own.trades).toHaveLength(1);
    }
  }
});

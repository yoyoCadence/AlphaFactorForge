// FEAT-ROBUSTNESS-001 S3 (roadmap F6) — how much of a result is the luck of its
// trades? Pure and deterministic for a given seed.
//
// Two questions, because one method cannot answer both:
//   - the same trades in another order: only the drawdown can change, since
//     returns multiply and a product does not depend on its order;
//   - as many trades drawn from the same ones, some twice and some never: the
//     return changes too.
// Both treat trades as independent. Real losses tend to come together, so the
// true risk is usually worse than what this shows.
import { mulberry32 } from './sampleData';
import type { BacktestResult } from '../core/backtest';

export const STRESS_RUNS = 1000;
export const STRESS_SEED = 20_261_222;

/** What one trade does to the account, bar by bar, relative to the account's
 *  value before it. Position size is a fraction of the account, so this does
 *  not depend on how large the account was. */
export interface TradePath {
  end: number;
  low: number;
  high: number;
  /** Deepest fall from a high within the trade. */
  drawdown: number;
}

export function tradePaths({ trades, equity }: Pick<BacktestResult, 'trades' | 'equity'>, startEquity: number): TradePath[] {
  let before = startEquity;
  let bar = 0;
  return trades.map((trade) => {
    while (equity[bar].time < trade.entryTime) bar++;
    const path: TradePath = { end: 1, low: 1, high: 1, drawdown: 0 };
    const reach = (value: number) => {
      path.end = value / before;
      path.low = Math.min(path.low, path.end);
      path.high = Math.max(path.high, path.end);
      path.drawdown = Math.max(path.drawdown, 1 - path.end / path.high);
    };
    // The exit bar's own point may already hold the next trade, so the trade
    // ends on its settled value instead.
    for (let i = 0; i < trade.bars; i++) reach(equity[bar + i].equity);
    const after = before + trade.pnl;
    reach(after);
    before = after;
    return path;
  });
}

/** Net return and maximum drawdown of an account that takes these trades in
 *  this order. The drawdown counts every bar, like the backtest's own. */
export function takeTrades(paths: readonly TradePath[], order: ArrayLike<number>): { netReturn: number; drawdown: number } {
  let account = 1;
  let peak = 1;
  let drawdown = 0;
  for (let k = 0; k < order.length && account > 0; k++) {
    const path = paths[order[k]];
    drawdown = Math.max(drawdown, path.drawdown, 1 - (account * path.low) / peak);
    peak = Math.max(peak, account * path.high);
    account *= path.end;
  }
  return { netReturn: account - 1, drawdown };
}

/** Of all runs, one in twenty is worse than `worse`, and one in twenty is
 *  better than `better`. */
export interface StressBand {
  worse: number;
  middle: number;
  better: number;
}

export interface StressResult {
  trades: number;
  runs: number;
  reordered: { drawdown: StressBand; /** Share of runs that fell deeper than the backtest. */ deeper: number };
  redrawn: { netReturn: StressBand; drawdown: StressBand; /** Share of runs that lost money. */ losing: number };
}

/** Two orders of the same trades can differ by rounding alone. A billionth of the
 *  account is far above that, and far below any difference worth counting. */
const ROUNDING = 1e-9;

/** Null below two trades: there is nothing to reorder. */
export function stressTrades(paths: readonly TradePath[], runs = STRESS_RUNS, seed = STRESS_SEED): StressResult | null {
  const n = paths.length;
  if (n < 2) return null;
  const random = mulberry32(seed);
  const order = Uint32Array.from(paths, (_, i) => i);
  const actual = takeTrades(paths, order).drawdown;
  const drawn = new Uint32Array(n);
  const reordered: number[] = [];
  const redrawn: { netReturn: number; drawdown: number }[] = [];
  for (let run = 0; run < runs; run++) {
    for (let i = n - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1));
      const swap = order[i];
      order[i] = order[j];
      order[j] = swap;
    }
    reordered.push(takeTrades(paths, order).drawdown);
    for (let i = 0; i < n; i++) drawn[i] = Math.floor(random() * n);
    redrawn.push(takeTrades(paths, drawn));
  }
  const share = <T>(all: readonly T[], test: (value: T) => boolean) => all.filter(test).length / runs;
  return {
    trades: n,
    runs,
    reordered: { drawdown: stressBand(reordered, 'low'), deeper: share(reordered, (drawdown) => drawdown > actual + ROUNDING) },
    redrawn: {
      netReturn: stressBand(redrawn.map((run) => run.netReturn), 'high'),
      drawdown: stressBand(redrawn.map((run) => run.drawdown), 'low'),
      losing: share(redrawn, (run) => run.netReturn < -ROUNDING),
    },
  };
}

/** Where one in twenty, half, and all but one in twenty of the runs lie. */
export function stressBand(values: readonly number[], good: 'low' | 'high'): StressBand {
  const bestFirst = Float64Array.from(values).sort();
  if (good === 'high') bestFirst.reverse();
  // Nearest rank: the smallest rank that covers this share of the runs.
  const at = (share: number) => bestFirst[Math.ceil(share * bestFirst.length) - 1];
  return { better: at(0.05), middle: at(0.5), worse: at(0.95) };
}

// `random-entry-v2`: is the candidate's timing better than chance?
//
// Each simulated run places the candidate's OWN trades at other times of the
// same segment: the same number, each with its side and its holding time, and
// the candidate's position size and costs. Entry timing is the only thing left
// that can make a difference. A candidate whose timing has nothing to do with
// the price therefore reaches the 95th percentile about 5% of the time,
// whatever its side, size or time in the market (docs/plans/gate-v2-v1.md).
//
// `random-entry-v1` (randomEntry.ts) is long-only with all the money and drops
// trades that do not fit. It stays for runs that pinned it.
//
// Deterministic: one mulberry32 stream, consumed in a fixed order per run:
// k - 1 draws that shuffle the trades, then k draws for their positions.
// Pure; Web Worker safe. No verdict: the threshold belongs to the Gate.

import { settlePlannedTrades, type BacktestResult, type PlannedTrade } from '../core/backtest';
import { toExecCostFractions } from './backtestRunner';
import type { RunBenchmarksArgs } from './benchmarks';
import { DEFAULT_RANDOM_ENTRY_RUNS, MAX_RANDOM_ENTRY_RUNS, type RandomEntryBenchmark } from './randomEntry';
import { mulberry32 } from './sampleData';

export const RANDOM_ENTRY_V2_CONTRACT_VERSION = 'random-entry-v2';

/** Returns this close are equal. Trades that fill the whole segment earn the
 *  same in every order, and rounding must not decide who wins. */
const TIE_TOLERANCE = 1e-12;

export interface RandomEntryV2Args extends Omit<RunBenchmarksArgs, 'interval'> {
  /** The candidate's result over the SAME candles × segment. */
  candidateResult: BacktestResult;
  /** The candidate's position size in percent, as its strategy states it. */
  sizePct: number;
  /** Explicit PRNG seed (non-negative safe integer). Same seed, same result. */
  seed: number;
  /** Simulated runs; explicit and capped. Default DEFAULT_RANDOM_ENTRY_RUNS. */
  runs?: number;
}

/** A trade without its time: what a simulated run moves around. */
export type HeldTrade = Pick<BacktestResult['trades'][number], 'side' | 'bars'>;

/**
 * Place every trade of `pool` once inside [from, to] (inclusive), in random
 * order and at random positions. A trade may start on the bar where the one
 * before it ends, as in the engine. Exported for direct unit testing.
 */
export function placeTrades(rand: () => number, from: number, to: number, pool: readonly HeldTrade[]): PlannedTrade[] {
  const order = pool.slice();
  for (let i = order.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    [order[i], order[j]] = [order[j], order[i]];
  }
  const held = order.reduce((sum, trade) => sum + trade.bars, 0);
  // One bar too many is possible: a trade that opened on the last bar has held
  // for 0 bars and counts as 1. The last trade is then cut at `to`.
  const free = Math.max(0, to - from - held);
  const starts = order.map(() => Math.floor(rand() * (free + 1))).sort((a, b) => a - b);
  let before = 0;
  return order.map(({ side, bars }, j) => {
    const entryIdx = from + starts[j] + before;
    before += bars;
    return { side, entryIdx, exitIdx: Math.min(to, entryIdx + bars) };
  });
}

/**
 * Run the benchmark, or return null when the candidate closed no trades: there
 * is no timing to judge, and `gate-v2` rejects such a candidate. Fails closed
 * on an empty series or segment, invalid runs or seed, and trades that cannot
 * come from this segment.
 */
export function runRandomEntryV2(args: RandomEntryV2Args): RandomEntryBenchmark | null {
  const { candles, costs, candidateResult, seed } = args;
  const runs = args.runs ?? DEFAULT_RANDOM_ENTRY_RUNS;
  if (!Number.isSafeInteger(runs) || runs < 1 || runs > MAX_RANDOM_ENTRY_RUNS) {
    throw new RangeError(`runs must be an integer in [1, ${MAX_RANDOM_ENTRY_RUNS}]`);
  }
  if (!Number.isSafeInteger(seed) || seed < 0) {
    throw new RangeError('seed must be a non-negative safe integer');
  }
  if (candles.length === 0) {
    throw new RangeError('random entry benchmark needs a non-empty candle series');
  }
  const from = Math.max(0, args.from ?? 0);
  const to = Math.min(candles.length - 1, args.to ?? candles.length - 1);
  if (to < from) {
    throw new RangeError('random entry benchmark needs a non-empty [from, to] segment');
  }
  if (candidateResult.trades.length === 0) return null;

  // A trade that opened and closed on one bar counts as one bar: a trade that
  // fills at the close cannot be shorter.
  const pool: HeldTrade[] = candidateResult.trades.map(({ side, bars }) => ({ side, bars: Math.max(1, bars) }));
  if (pool.reduce((sum, trade) => sum + trade.bars, 0) > to - from + 1) {
    throw new RangeError('the candidate trades do not fit the [from, to] segment');
  }

  const { feePct, slippagePct, sizingPct } = toExecCostFractions({ ...costs, sizePct: args.sizePct });
  const cfg = { sizingPct, cost: { feePct, slippagePct }, startEquity: args.startEquity };
  const rand = mulberry32(seed);
  const netReturns: number[] = [];
  for (let run = 0; run < runs; run++) {
    netReturns.push(settlePlannedTrades(candles, placeTrades(rand, from, to, pool), cfg));
  }

  const candidateNetReturn = candidateResult.metrics.netReturn;
  const tie = TIE_TOLERANCE * Math.max(1, Math.abs(candidateNetReturn));
  const beaten = netReturns.filter((r) => candidateNetReturn - r > tie).length;
  return { runs, seed, netReturns, candidateNetReturn, candidatePercentile: (beaten / runs) * 100 };
}

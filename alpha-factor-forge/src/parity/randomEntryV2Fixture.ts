// TS-reference builder for the `random-entry-v2` / `gate-v2` parity fixture
// (docs/plans/gate-v2-v1.md). Pure and deterministic; scripts/ owns file IO.
//
// A series is stored as its closing prices and a candidate as the side and
// holding time of its trades: nothing else can influence this benchmark.

import { runBacktest, type BacktestConfig, type BacktestResult, type Candle, type PlannedTrade } from '../core/backtest';
import type { ClosedTrade, Metrics } from '../core/metrics';
import type { BenchmarkCosts, BenchmarkRun } from '../services/benchmarks';
import { DETERMINISTIC_BENCHMARK_IDS } from '../services/benchmarks';
import { evaluateGate, GATE_V2_CONTRACT_VERSION } from '../services/gate';
import { MAX_RANDOM_ENTRY_RUNS } from '../services/randomEntry';
import { placeTrades, RANDOM_ENTRY_V2_CONTRACT_VERSION, runRandomEntryV2, type HeldTrade } from '../services/randomEntryV2';
import { makeSampleCandles, mulberry32 } from '../services/sampleData';
import { EXECUTION_CONTRACT_VERSION, PARITY_FIXTURE_SCHEMA_VERSION, PRNG_CONTRACT_VERSION } from './benchmarkFixture';
import { FIXTURE_SOURCE_HASH_ENCODING } from './indicatorFixture';

export const RANDOM_ENTRY_V2_PARITY_FIXTURE_VERSION = 'random-entry-v2-parity-v1';

export const candlesFromCloses = (closes: readonly number[]): Candle[] =>
  closes.map((c, t) => ({ t, o: c, h: c, l: c, c, v: 1 }));

const held = (...trades: Array<[HeldTrade['side'], number]>): HeldTrade[] => trades.map(([side, bars]) => ({ side, bars }));

interface FixtureCandidate {
  trades: HeldTrade[];
  netReturn: number;
}

const candidateResult = ({ trades, netReturn }: FixtureCandidate): BacktestResult => ({
  trades: trades.map((trade) => ({ ...trade }) as ClosedTrade),
  equity: [],
  metrics: { netReturn } as Metrics,
});

interface CaseInput {
  series: keyof ReturnType<typeof buildSeries>;
  costs: BenchmarkCosts;
  sizePct: number;
  candidate: FixtureCandidate;
  seed: number;
  runs: number | null;
  startEquity: number | null;
  from: number | null;
  to: number | null;
}

function buildSeries() {
  const daily = makeSampleCandles({ count: 180, startTime: 0, intervalMs: 86_400_000, startPrice: 100, seed: 7 });
  // Multiplied step by step: Math.pow may differ by one ULP between runtimes.
  const falling = [100];
  while (falling.length < 90) falling.push(falling[falling.length - 1] * (falling.length % 3 === 0 ? 1.004 : 0.99));
  return {
    sampleDaily: daily.map((candle) => candle.close),
    falling,
    zeroPrice: [10, 10, 0, 10, 10, 10],
  };
}

/** A real candidate: trades and return as the engine reports them. */
function engineCandidate(closes: readonly number[], every: { entry: number; exit: number }, cfg: Omit<BacktestConfig, 'barsPerYear'>): FixtureCandidate {
  const { trades, metrics } = runBacktest(
    candlesFromCloses(closes),
    { entry: closes.map((_, i) => i % every.entry === 2), exit: closes.map((_, i) => i % every.exit === 5) },
    { ...cfg, barsPerYear: 365 },
  );
  return { trades: trades.map(({ side, bars }) => ({ side, bars })), netReturn: metrics.netReturn };
}

function run(series: ReturnType<typeof buildSeries>, input: CaseInput) {
  return runRandomEntryV2({
    candles: candlesFromCloses(series[input.series]),
    costs: input.costs,
    sizePct: input.sizePct,
    candidateResult: candidateResult(input.candidate),
    seed: input.seed,
    ...(input.runs !== null ? { runs: input.runs } : {}),
    ...(input.startEquity !== null ? { startEquity: input.startEquity } : {}),
    ...(input.from !== null ? { from: input.from } : {}),
    ...(input.to !== null ? { to: input.to } : {}),
  });
}

function requireThat(id: string, condition: boolean, what: string): void {
  if (!condition) throw new Error(`${id}: ${what}`);
}

export interface RandomEntryV2FixtureSourceHashes {
  generator: string;
  randomEntryV2: string;
  gate: string;
  backtest: string;
  backtestRunner: string;
  sampleData: string;
}

export function buildRandomEntryV2ParityFixture(sourceHashes: RandomEntryV2FixtureSourceHashes) {
  const series = buildSeries();
  const costs: BenchmarkCosts = { feePct: 0.05, slipPct: 0.02 };
  const cost = { feePct: 0.0005, slippagePct: 0.0002 };
  const base = { costs, sizePct: 100, runs: 40, startEquity: null, from: null, to: null };

  const placementInputs: Array<{ id: string; seed: number; rounds: number; from: number; to: number; pool: HeldTrade[] }> = [
    { id: 'both-sides-with-idle-time', seed: 11, rounds: 5, from: 10, to: 60, pool: held(['LONG', 1], ['SHORT', 2], ['LONG', 2], ['LONG', 20], ['SHORT', 9]) },
    { id: 'one-trade', seed: 5, rounds: 5, from: 0, to: 10, pool: held(['SHORT', 3]) },
    { id: 'nearly-full-segment', seed: 3, rounds: 5, from: 0, to: 100, pool: held(['LONG', 40], ['LONG', 30], ['LONG', 29]) },
    { id: 'full-segment', seed: 4, rounds: 3, from: 7, to: 16, pool: held(['LONG', 4], ['SHORT', 5]) },
    { id: 'one-bar-too-many-is-cut', seed: 9, rounds: 4, from: 0, to: 4, pool: held(['LONG', 2], ['SHORT', 3]) },
  ];
  const placementCases = placementInputs.map(({ id, ...input }) => {
    const rand = mulberry32(input.seed);
    const placed: PlannedTrade[][] = Array.from({ length: input.rounds }, () => placeTrades(rand, input.from, input.to, input.pool));
    return { id, input, expected: { placed } };
  });

  const inputs: Array<{ id: string; input: CaseInput; sanity?: (result: NonNullable<ReturnType<typeof run>>) => boolean }> = [
    {
      id: 'long-real-candidate',
      input: { ...base, series: 'sampleDaily', seed: 7, candidate: engineCandidate(series.sampleDaily, { entry: 14, exit: 9 }, { exec: { direction: 'long', sizingPct: 1, fillMode: 'nextOpen' }, cost }) },
      sanity: (r) => new Set(r.netReturns).size > 30,
    },
    {
      id: 'short-falling-market-quarter-size',
      input: { ...base, series: 'falling', seed: 8, sizePct: 25, candidate: engineCandidate(series.falling, { entry: 11, exit: 7 }, { exec: { direction: 'short', sizingPct: 0.25, fillMode: 'close' }, cost }) },
      sanity: (r) => r.netReturns.every((value) => value > 0),
    },
    {
      id: 'both-sides-always-in-market',
      input: { ...base, series: 'sampleDaily', seed: 9, candidate: engineCandidate(series.sampleDaily, { entry: 23, exit: 17 }, { exec: { direction: 'both', sizingPct: 1, fillMode: 'close' }, cost }) },
    },
    {
      id: 'both-sides-with-idle-time-subrange',
      input: { ...base, series: 'sampleDaily', seed: 10, startEquity: 2_500, from: 30, to: 140, candidate: { trades: held(['LONG', 6], ['SHORT', 11], ['SHORT', 3], ['LONG', 40]), netReturn: 0.01 } },
      sanity: (r) => r.candidatePercentile > 0 && r.candidatePercentile < 100,
    },
    {
      id: 'trade-opened-on-the-last-bar',
      input: { ...base, series: 'sampleDaily', seed: 12, from: 0, to: 20, candidate: { trades: held(['LONG', 12], ['SHORT', 8], ['LONG', 0]), netReturn: 0 } },
    },
    {
      id: 'nobody-wins-when-every-order-earns-the-same',
      input: { ...base, series: 'sampleDaily', seed: 13, runs: null, candidate: engineCandidate(series.sampleDaily.map((close) => close), { entry: 3, exit: 1_000 }, { exec: { direction: 'long', sizingPct: 1, fillMode: 'close' }, cost, from: 2 }), from: 2 },
      sanity: (r) => r.runs === 200 && r.candidatePercentile === 0,
    },
    {
      id: 'size-zero-means-all-and-negative-costs-mean-none',
      input: { ...base, series: 'falling', seed: 0, runs: 1, sizePct: 0, costs: { feePct: -1, slipPct: 0 }, candidate: { trades: held(['LONG', 5]), netReturn: 0.5 } },
      sanity: (r) => r.candidatePercentile === 100,
    },
    {
      id: 'price-of-zero-buys-nothing',
      input: { ...base, series: 'zeroPrice', seed: 2, costs: { feePct: 0, slipPct: 0 }, candidate: { trades: held(['LONG', 1]), netReturn: 0 } },
      sanity: (r) => r.netReturns.includes(-1) && r.netReturns.includes(0),
    },
    {
      id: 'largest-seed-and-most-runs',
      input: { ...base, series: 'falling', seed: Number.MAX_SAFE_INTEGER, runs: MAX_RANDOM_ENTRY_RUNS, candidate: { trades: held(['SHORT', 4], ['LONG', 9]), netReturn: 0 } },
    },
  ];
  const benchmarkCases = inputs.map(({ id, input, sanity }) => {
    const expected = run(series, input);
    if (expected === null) throw new Error(`${id}: the candidate must have trades`);
    requireThat(id, [...expected.netReturns, expected.candidateNetReturn].every(Number.isFinite), 'values must be finite');
    requireThat(id, sanity?.(expected) ?? true, 'the case no longer shows what its name says');
    return { id, input, expected };
  });

  const noTrades: CaseInput = { ...base, series: 'falling', seed: 1, candidate: { trades: [], netReturn: 0 } };
  requireThat('no-trades', run(series, noTrades) === null, 'there is no evidence without trades');

  const errorBase: CaseInput = { ...base, series: 'falling', seed: 1, candidate: { trades: held(['LONG', 2]), netReturn: 0 } };
  const errorCases = (
    [
      ['zero-runs', 'runs must be an integer', { runs: 0 }],
      ['too-many-runs', 'runs must be an integer', { runs: MAX_RANDOM_ENTRY_RUNS + 1 }],
      ['negative-seed', 'seed must be a non-negative safe integer', { seed: -1 }],
      ['unsafe-seed', 'seed must be a non-negative safe integer', { seed: Number.MAX_SAFE_INTEGER + 1 }],
      ['empty-segment', 'non-empty [from, to] segment', { from: 5, to: 2 }],
      ['empty-segment-without-trades', 'non-empty [from, to] segment', { from: 5, to: 2, candidate: { trades: [], netReturn: 0 } }],
      ['trades-of-another-segment', 'do not fit', { from: 0, to: 4, candidate: { trades: held(['LONG', 2], ['SHORT', 4]), netReturn: 0 } }],
      ['fee-above-everything', 'cost.feePct', { costs: { feePct: 101, slipPct: 0 } }],
    ] as Array<[string, string, Partial<CaseInput>]>
  ).map(([id, expectedErrorIncludes, over]) => {
    const input = { ...errorBase, ...over };
    let message: string | null = null;
    try {
      run(series, input);
    } catch (error) {
      message = (error as Error).message;
    }
    requireThat(id, message?.includes(expectedErrorIncludes) ?? false, `expected an error with "${expectedErrorIncludes}", got ${message}`);
    return { id, input, expectedErrorIncludes };
  });

  const equity = Array.from({ length: 100 }, () => 10_000);
  const benchmarkReturns = DETERMINISTIC_BENCHMARK_IDS.map((id, index) => ({ id, netReturn: index === 0 ? 0.1 : -0.1 }));
  const verdict = evaluateGate({
    candidateResult: {
      trades: [],
      equity: equity.map((value, time) => ({ time, equity: value })),
      metrics: { netReturn: 0, tradeCount: 0, avgTradeReturn: 0, maxDrawdown: 0 } as Metrics,
    },
    benchmarks: benchmarkReturns.map(({ id, netReturn }) => ({ id, strat: null, result: { trades: [], equity: [], metrics: { netReturn } } }) as unknown as BenchmarkRun),
    randomEntry: null,
  });

  return {
    schemaVersion: PARITY_FIXTURE_SCHEMA_VERSION,
    fixtureVersion: RANDOM_ENTRY_V2_PARITY_FIXTURE_VERSION,
    contracts: {
      execution: EXECUTION_CONTRACT_VERSION,
      prng: PRNG_CONTRACT_VERSION,
      randomEntry: RANDOM_ENTRY_V2_CONTRACT_VERSION,
      gate: GATE_V2_CONTRACT_VERSION,
    },
    generator: {
      command: 'npm run fixtures:random-entry-v2',
      referenceRuntime: 'typescript',
      sourceHashEncoding: FIXTURE_SOURCE_HASH_ENCODING,
      sourceHashes,
    },
    tolerance: { default: { absolute: 1e-12, relative: 1e-10 } },
    series,
    placementCases,
    benchmarkCases,
    noTrades,
    errorCases,
    gateWithoutTrades: { input: { equity, benchmarks: benchmarkReturns }, expected: { pass: verdict.pass, criteria: verdict.criteria } },
  };
}

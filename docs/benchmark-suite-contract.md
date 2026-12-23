# Benchmark Suite Contract (BENCH-001)

Status: adopted Phase B foundation, 2026-07-18.

## Purpose

`alpha-factor-forge/src/services/benchmarks.ts` produces the deterministic baseline results every candidate strategy must eventually beat on the same candles × segment (`STRATEGY_DISCOVERY.md` §6). It is pure TypeScript with no UI, IO, persistence, ranking, or Gate behavior — this slice only produces per-benchmark metrics; how they are judged belongs to the Gate slice.

## V1 decisions

- Four deterministic benchmarks run in a fixed order: `buyHold`, `smaCross`, `rsiReversion`, `bollingerReversion`.
- Benchmarks inherit the candidate's fee and slippage (legacy percent units) so the comparison is cost-fair, but always run long-only, 100% sizing, `close` fill, and no SL/TP — a benchmark is a baseline, not a tuned strategy.
- `buyHold` enters at the first tested bar's close via hand-built signals and holds until the engine's normal EOD settlement at the segment end.
- `smaCross` is the doc's standard 50/200 MA cross; timeframe-adapted periods are deferred. On segments too short for SMA200 warm-up it simply produces 0 trades; the Gate slice owns how that is judged.
- `rsiReversion` is the textbook RSI 14 with 30/70 thresholds (`rsiOversold` entry, `rsiOverbought` exit).
- `bollingerReversion` buys the lower-band touch and exits on the upper-band touch (period 20, mult 2).
- Segment restriction uses the same inclusive `from`/`to` contract as the engine and the validation split; indicators see the full series for warm-up (the same causal pattern as Holdout/VAL-002).
- An empty candle series fails closed (`RangeError`).

## Random Entry Monte Carlo (BENCH-002)

`alpha-factor-forge/src/services/randomEntry.ts` implements §6's key alpha test: the candidate must beat random entries with the same exposure and holding time, or its return is just beta / time-in-market. Conventions approved 2026-07-19:

- Each simulated run places the candidate's closed-trade COUNT at random non-overlapping positions in the same `[from, to]` segment; holding periods are sampled with replacement from the candidate's own closed-trade `bars` (clamped to >= 1 — a same-bar exit cannot be reproduced by close-fill signals).
- Execution mirrors the deterministic benchmarks: long-only, 100% sizing, `close` fill, no SL/TP, candidate-inherited fee/slippage, real engine runs.
- Deterministic: one `mulberry32(seed)` stream with a fixed consumption order (per run: k durations, then k + 1 gap weights that spread the free bars between trades). The seed is a required explicit input; same input, same output.
- A trade that no longer fits the segment is clipped at the segment end (the engine's EOD settlement closes it); trades with no room left drop. Runs default to 200, explicit and capped at 1000.
- Output is the per-run `netReturn` distribution plus the candidate's percentile — the fraction of runs it STRICTLY beats, 0..100. No pass/fail verdict is rendered here; the ">= 95th percentile" threshold belongs to the Gate slice.
- Fail closed (`RangeError`): empty series or segment, a candidate with zero closed trades, invalid `runs`, or an invalid seed.

## Random entry, version 2 (`random-entry-v2`, 2026-12-23)

Version 1 compares a strategy with random LONG trades that use all the money, and drops the trades that do not fit. A short strategy without any skill therefore "beats" it 95% of the time in a falling market, and a strategy that is nearly always in the market almost never does. `src/services/randomEntryV2.ts` changes only what is compared; the measurements and the reasons are in the [design](plans/gate-v2-v1.md). Version 1 stays for runs that pinned it.

- Each simulated run places the candidate's OWN trades at other times: every trade once, with its side and its holding time (at least 1 bar). Position size, fee and slippage are the candidate's. Fills are at the close, without stop or target.
- Placement: a Fisher-Yates shuffle (k − 1 draws, from the last trade down), then k sorted start offsets `floor(rand × (free + 1))`, where `free` is the segment length in steps minus the held bars. A trade may start on the bar where the one before it ends. The last trade is cut at `to`; that can only cost one bar, when the candidate opened a trade on the last bar.
- The return of a run comes from `settlePlannedTrades`, which uses the engine's own fill and accounting functions but not its signal loop: signals cannot express long and short trades with idle time in between.
- The percentile counts the runs that the candidate beats by more than `1e-12 × max(1, |return|)`. Trades that fill the whole segment earn the same in every order, and rounding must not decide who wins.
- A candidate without closed trades gives NO evidence (`null`), not an error. `gate-v2` rejects it.
- Fail closed (`RangeError`): as version 1, and trades that cannot fit the segment.
- A test on this code checks the purpose: 500 candidates that ignore the price, in each of six situations, must pass the 95th percentile about 5% of the time (2.5% to 8.5%).

## Non-goals

- Gate comparison rules ("must beat all benchmarks", the 95th-percentile threshold), Score, ranking, persistence, UI.
- Rust/discovery-runner integration.

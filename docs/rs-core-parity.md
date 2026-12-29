# RS-CORE cross-language parity

Status: RS-CORE-001 through RS-CORE-005 plus RUNNER-CONFIG-001 implemented.
TypeScript remains the reference implementation; Rust remains a pure
computation library.

P08 adds opt-in `etf-semantics-v1` / `etf-metrics-v1` (2026-09-20), checked
against 55 independently authored cases in `fixtures/rs-core/etf-semantics-v1.json`.
See [ETF semantics](etf-semantics-v1.md). Legacy fixtures and metric contracts
are unchanged; `etf_parity_tests.rs` and `etfSemanticsFixture.test.ts` consume
the same matrix, including invalid inputs and financial conservation examples.

P18 adds `execution-kernel-v1` (2026-12-23), which exists only in Rust. An
independent Python script authors its expected results; see
[Execution kernel](execution-kernel-v1.md).

## Contract and ownership

- `alpha-factor-forge/src/core/indicators/index.ts` is the indicator semantic
  source of truth for `indicator-v1`.
- `alpha-factor-forge/src/parity/indicatorFixture.ts` builds the deterministic
  reference envelope. `npm run fixtures:indicators` is the only supported way
  to rewrite `fixtures/rs-core/indicators-v1.json`.
- The committed fixture contains its schema and contract versions, candle
  inputs, indicator parameters, expected aligned series, source SHA-256 hashes,
  and tolerance policy. Source text is hashed as canonical UTF-8 with LF line
  endings (`utf8-lf-v1`), so Windows CRLF checkout policy cannot alter fixture
  metadata. `null` represents an exact warm-up `NaN` position; an infinite
  expected value is rejected during generation.
- Exact fields include versions, identifiers, parameters, timestamps, array
  lengths, and warm-up positions. Finite numeric leaves pass when
  `absolute error <= 1e-12` or `relative error <= 1e-10`.
- JSON objects compare structurally. Array order remains significant.

The fixture candles are deterministic synthetic test input only. They are not
discovery evaluation data, and the sample-candle generator is deliberately not
ported into Rust runtime code.

## Rust boundary

`alpha-factor-forge/src-tauri/src/discovery_core/` owns the Rust candle contract
and indicator implementation. The library has no Tauri, SQLite, thread-pool,
event, or UI dependency. Its fixture test reads the same committed JSON and
checks SMA, EMA, WMA, RSI, MACD, true range, ATR, Bollinger Bands, standard
deviation, rolling extrema, and ROC.

`indicator-v1` preserves the current TypeScript details, including aligned
`NaN` warm-up output, SMA-seeded EMA, population standard deviation, and ATR
using that EMA implementation. A semantic or tolerance change requires a
reviewed contract-version bump and regenerated fixture diff.

Parity inputs use finite OHLCV values and positive integer periods. Invalid
zero periods return unusable aligned `NaN` output in Rust; strict candidate and
config rejection is owned by the later configuration slice.

Malformed OHLC arrays fail closed at the Rust boundary instead of allowing
out-of-bounds or implicit missing values. Candidate/config validation remains a
later runner slice.

## Review and extension workflow

1. Change the TypeScript reference and its direct tests intentionally.
2. Bump the affected contract version when semantics change.
3. Run the affected `npm run fixtures:*` generator and review the entire
   generated diff.
4. Update the pure Rust implementation.
5. Run `npm test`, `npm run typecheck`, `npm run build`, `cargo check --locked`,
   and `cargo test --locked`.

## RS-CORE-002: backtest engine and metrics

`src/parity/backtestFixture.ts` + `npm run fixtures:backtest` own the committed
`backtest-parity-v1` envelope (`fixtures/rs-core/backtest-v1.json`): 20
behaviour cases plus 3 fail-closed config error cases. The case set covers the
`docs/engine-parity-report.md` semantics — long/short/both across close and
nextOpen fills, same-bar exit+entry, `both` simultaneous-signal entry-wins,
gap-aware SL/TP with SL-first ambiguity, fee-budgeted 100% sizing, EOD
settlement, from/to boundaries including the empty boundaries (an empty candle
series and an inverted from/to range that evaluates no bar), zero-trade
metrics, METRIC-001 `+Infinity` Sortino/Calmar/profit-factor statuses, and two
180-day sample cases spanning multiple UTC calendar months with risk exits.
Expected outputs come from the real TypeScript engine; generation-time sanity
invariants fail the build if a scenario stops exercising its target branch.
The error cases are also HELD by the TypeScript reference: generation and the
vitest freshness test both run them against the TS engine and require a
`RangeError` carrying the recorded fragment, and both sides lock the exact
20-case inventory by id.

`discovery_core/backtest.rs` (`backtest-execution-v1`) and
`discovery_core/metrics.rs` (`metrics-v2`) are the pure Rust ports. Their
parity test compares trades (timestamps/side/bars exact; prices and PnL within
the declared tolerance), full equity curves, every metric leaf including exact
non-finite statuses and monthly-return keys, and the exact fail-closed error
fragments. Engine semantics changes require a contract-version bump, a
regenerated reviewed fixture diff, and a matching Rust update.

## RS-CORE-003: params signals, validation split, embargo derivation

`src/parity/signalsSplitFixture.ts` + `npm run fixtures:signals-split` own the
committed `signals-split-parity-v1` envelope
(`fixtures/rs-core/signals-split-v1.json`). Per the Resolution D2, only the
params-mode paths are ported; blocks/code signal building and their lookback
derivation stay TypeScript-only, and the expression interpreter is never
ported.

- 7 signal cases (a hand-verified exact MA-cross index plus one sample case
  per family: MA/EMA cross, price-vs-slow, RSI thresholds, MACD cross,
  Bollinger touch) lock the exact entry/exit boolean arrays, including bar-0
  never signalling and warm-up `NaN` comparing false.
- 9 split cases lock exact integer plans for all five usable-bar residues,
  zero and non-zero embargo, and the JavaScript safe-integer extreme.
- 8 embargo cases lock the derivation breakdowns (per-family lookbacks, the
  holding allowance, usage-awareness of unused periods, and a success case
  landing embargoBars exactly on `MAX_SAFE_INTEGER`).
- 11 error cases (1 signal + 4 split + 6 embargo: unsupported `stoch*`, split
  input/insufficient-bar failures, invalid used period, negative allowance,
  and the safe-integer boundary rejections) are HELD by the TypeScript
  reference — generation and the vitest freshness test execute the real TS
  functions and require the recorded fragment — and Rust rejects the same
  inputs with the same fragments. Derived-lookback additions use PRE-checked
  arithmetic (`safeAdd`, overflow tested before the add) because IEEE-754
  rounding can be cancelled by later subtraction; the TS-only blocks/code
  `macdSignal`/`macdHist` composite is regression-locked in the embargo unit
  tests.
- Every EXPECTED OUTPUT leaf compares EXACTLY (signal booleans; split and
  embargo integers). Inputs still contain floats (OHLCV, RSI thresholds,
  `bbMult`) — exactness is a property of the outputs. Derived embargo
  arithmetic is bounded to the JavaScript safe-integer range on BOTH sides
  (checked in TS via `safeLookback`, in Rust via bounded conversion +
  checked adds), with boundary cases locking a raw period past
  `MAX_SAFE_INTEGER`, a legal period whose derived lookback overflows, an
  allowance sum that overflows, and a success case landing exactly on
  `MAX_SAFE_INTEGER`. Both languages assert the exact success AND error case
  inventories by id.

`discovery_core/signals.rs` (`params-signals-v1`), `split.rs`
(`validation-split-v1`), and `embargo.rs` (`embargo-derivation-v1`) are the
pure Rust ports, all Tauri/SQLite/thread/event/UI-free.

## RS-CORE-004: benchmarks, mulberry32, and Random Entry

`src/parity/benchmarkFixture.ts` + `npm run fixtures:benchmarks` own the
committed `benchmark-parity-v1` envelope
(`fixtures/rs-core/benchmark-v1.json`). Its source provenance covers the
benchmark and Random Entry services, the backtest/signal/indicator stack, the
sample input generator, and the shared non-finite metrics encoder. The fixture
records all affected contract versions and the same numeric tolerance policy
as the backtest fixture.

- 5 PRNG cases compare every raw mulberry32 `u32` exactly, including seed
  truncation above `2^32`.
- 4 deterministic-suite cases compare the fixed benchmark order, exact params
  strategy objects, trades, full equity curves, and every metric leaf. A
  designed 260-bar path positively exercises the SMA 50/200 crossover rather
  than accepting an all-zero-trade implementation.
- 2 planner cases lock exact Random Entry indexes, clipping, and dropped
  trades. 6 integration cases compare seeded net-return distributions and
  percentiles, including real candidate holding periods, the `bars: 0 -> 1`
  clamp, an inclusive subrange, default 200 runs, strict tie handling, and
  both accepted seed/run endpoints.
- 10 fail-closed cases are held by the TypeScript reference before Rust checks
  the same message fragments: an unknown interval in both benchmarks (a
  prototype key in the suite), one empty deterministic suite plus invalid run
  counts, negative/above-safe seeds, empty candles/segments, and an empty
  candidate holding pool.

`discovery_core/benchmarks.rs` (`benchmark-suite-v1`), `prng.rs`
(`mulberry32-v1`), and `random_entry.rs` (`random-entry-v1`) are the pure Rust
ports. Shared parity helpers keep trade/equity/metric comparison and
METRIC-001 status handling identical between the backtest and benchmark test
suites. Runner orchestration, SQLite, threads, events, UI, and hidden Test
execution remain excluded.

### `random-entry-v2` and `gate-v2`

`src/parity/randomEntryV2Fixture.ts` + `npm run fixtures:random-entry-v2` own
`fixtures/rs-core/random-entry-v2.json`. A series is stored as closing prices
and a candidate as the side and holding time of its trades, because nothing
else can influence this benchmark.

- 5 placement cases compare the planned bars exactly.
- 9 distribution cases cover long, short at a quarter of the money, both sides
  with and without idle time, a trade opened on the last bar, ties, a price of
  zero, and the ends of the seed and run ranges. Returns use the shared
  tolerance; percentiles compare exactly.
- 8 errors, a candidate without trades (no evidence), and the complete
  `gate-v2` verdict for it.
- Both languages also check that placed trades earn exactly what their own
  engine pays for the same trades.

## RS-CORE-005: Gate and Score

`src/parity/gateScoreFixture.ts` + `npm run fixtures:gate-score` own the
committed `gate-score-parity-v1` envelope
(`fixtures/rs-core/gate-score-v1.json`). Gate and Score remain independent
computations: Score does not execute or enforce Gate, and the future runner
owns the required Gate-before-Score ordering.

- 6 params-only complexity cases cover all 12 currently supported signal ids.
  Blocks/code complexity and the expression interpreter remain
  TypeScript-only per the Resolution's discovery-v1 boundary.
- 22 Gate cases compare complete JSON-safe encoded verdicts in the fixed
  criterion order, including default/full/partial configuration, every
  isolated failure, UTC and invalid-Date concentration, insufficient and
  non-finite evidence with precise audit details, JavaScript safe-integer and
  fractional limits, and extreme finite contribution arithmetic. 16
  structural/config errors are held by the TypeScript reference.
- 4 Score cases compare complete `score-v1` breakdowns in the fixed component
  and penalty order, including partial configuration, all non-finite statuses,
  negative-zero normalization, MAX_SAFE tested-combination evidence, and
  scale-normalized population sigma over extreme finite inputs. 11 errors are
  held by the TypeScript reference, including finite weights whose aggregate
  contributions overflow.
- Inputs use explicit `positive_infinity`, `negative_infinity`, `nan`, and
  `negative_zero` tags. Expected outputs are finite-or-null and canonicalize
  tolerant finite non-integer leaves to 15 significant decimal digits for
  cross-Node/OS fixture stability. Object structure, arrays, strings,
  booleans, nulls, statuses, and integer leaves (including MAX_SAFE) compare
  exactly; only finite non-integer leaves use the reviewed numeric tolerance.

`discovery_core/gate.rs` (`gate-v1`) and `score.rs` (`score-v1`) are the pure
Rust ports. The Gate port exposes raw and JSON-safe encoded verdicts; the Score
port accepts a params-only projection by construction. Their shared fixture
consumer executes all success and TypeScript-held error cases without Tauri,
SQLite, runner, thread, event, UI, or hidden Test-segment dependencies.

## RUNNER-CONFIG-001: config admission, enumeration, and seeds

`src/parity/runnerConfigFixture.ts` + `npm run fixtures:runner-config` own the
committed `runner-config-parity-v1` envelope
(`fixtures/rs-core/runner-config-v1.json`). The full conventions live in
`docs/discovery-config-contract.md`; this section records only the parity
policy.

- `expectedNumericPolicy` is **`exact-v1`** — unlike the engine fixtures, this
  slice declares NO tolerance. It produces identifiers, counters, indexes, and
  axis values that both languages derive with identical IEEE-754 operations, so
  every expected leaf compares exactly. One axis case deliberately locks
  accumulated `min + i*step` drift (`0.30000000000000004`, not `0.3`) so a Rust
  port that "tidies" the arithmetic fails instead of silently enumerating a
  different hypothesis set.
- 5 seed cases lock the exact `seed-v1` preimage BYTES (as hex) plus the
  derived `u32`, including both `rootSeed` endpoints and one-field-changed
  variants. 10 seed errors are TypeScript-held, including the four malformed
  digests (empty, truncated, uppercase, non-hex) that a prefix-only check would
  have accepted.
- 6 axis cases and 1 axis error lock inclusive value generation, the integer
  axis restriction, exact float drift, and the 64-value cap boundary. 5
  concurrency cases and 4 errors lock the `max(1, cores - 1)` default and the
  `1..=logicalCores` override bound.
- 8 `discovery-enumeration-v3` axis cases lock the rounded decimals, a maximum
  on the grid, unchanged integers, and exact ties at the 15th digit in both
  signs, where JavaScript and Rust formatting differ (NUMERIC-SWEEP-001).
- 2 config cases compare the COMPLETE resolved envelope structurally; 56
  TypeScript-held rejections cover envelope/version pinning, dataset identity
  including digest shape, non-params candidate modes, unsupported signals,
  every parameter domain (with the percent bound that keeps admission aligned
  with the engine's normalized-fraction limit), axis validity, base identity,
  benchmark-cost agreement, every numeric bound, concurrency, and the
  gate/score validators' own messages. One case carries two unknown non-ASCII
  keys whose UTF-16 and UTF-8 orders disagree, locking which key each language
  names first.
- 7 enumeration cases (6 `discovery-enumeration-v1`, 1 `-v3`) compare complete plans —
  counters, hash order, stable indexes, applied axes, full candidate
  strategies, and derived seeds — including cross-field pruning, cross-base
  deduplication, and a base-order-reversed twin proving declaration order
  changes nothing. 2 enumeration errors lock the raw-product cap and the
  all-pruned case.
- 73 held rejections in total. Both languages assert the admission group's
  exact ordered ID inventory plus the 73 total, so a deleted case fails a test
  rather than being masked by a replacement that keeps the count.

`discovery_core/config.rs` (`discovery-config-v1`), `enumerate.rs`
(`discovery-enumeration-v1`), `seed.rs` (`seed-v1`), and `identity.rs`
(`strategy-v2`) are the pure Rust ports. `config.rs` walks raw JSON by hand
rather than deriving `Deserialize`, because the reference's path-qualified
messages and rejection ORDER are part of the contract; it reads its expected
contract versions from the owning modules and delegates Gate threshold
validation to `gate::resolve_gate_config`. No runner, SQLite, thread, event,
UI, or hidden Test-segment dependency was added.

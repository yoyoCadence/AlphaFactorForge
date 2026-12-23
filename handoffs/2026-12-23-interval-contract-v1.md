# Handoff: unknown intervals are refused (INTERVAL-CONTRACT-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2e7245f`
Status: delivered by #323

## Why

`barsPerYear` counted the bars of an unknown interval as days. A 2h dataset then showed a CAGR and Sharpe that were
wrong by a wide margin, and nothing said so. The maintainer chose to refuse such intervals and to keep counting bars
([decision 3](2026-12-22-open-decisions-v1.md)).

## What changed

- `barsPerYear` (TypeScript) and `bars_per_year` (Rust) accept 1m, 3m, 5m, 15m, 1h, 4h and 1d, and refuse every other
  name with a message that lists them.
- Discovery and `evaluation.run` refuse such a dataset before a run exists, in `load_verified_dataset`.
- In the app such a dataset can still be opened. Run is off, and the bar says why. A sweep ends with the error.
- The results explorer shows stored results of such a dataset as before. Its note says that the time they cover is
  unknown.
- METRIC-ANNUALIZATION-001 closes with it: missing bars still shorten the time, and the app warns about them.

Imports by hand and by agents already refuse other labels. Only a dataset from an older version can have one.

## Versions

The set of intervals is `market-interval-v1`, which market data already used. The benchmark fixture now records it, and
a test in each language compares the two tables. `metrics-v2`, `benchmark-suite-v1` and `random-entry-v1` keep their
versions: results for the seven intervals are the same, and a new metrics version would stop paused runs from resuming.

In the fixture, the case that held the daily fallback now uses `1d`, with the same expected values. Two new cases hold
the refusal.

## Verification

- 1,685 unit tests, 161 browser tests, the type check, 312 Rust tests of the library and 997 of the program pass.
- Three deliberate faults were caught: accepting inherited names such as `toString`, leaving out the check in the
  results explorer, and leaving out the check before a run.

## Risks

- A dataset with another interval, if one exists, has to be imported again before it can be backtested.
- The comment on `INTERVAL_MS` in `discovery_core/market_foundation.rs` still describes the old fallback. Tests compare
  that file by hash for P13c, so it was not edited.

## Resolution

Delivered by [#323](https://github.com/yoyoCadence/AlphaFactorForge/pull/323): head `d777345235749bbfe42cf6794e897e325522e8a8`, merge `735123ba9a7e7283f2a7458c05a2cc8dcb1d9680`, workflow 51256305438.
All jobs passed on that head; the Codex review had no findings.

# Handoff: design for Gate v2 (DECISION-ZERO-TRADE-001, BENCH-RANDOM-CONTRACT-001, TRADE-REASON-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `7930973`
Status: delivered by #329

## Why

The maintainer accepted decisions 2, 4 and 9 of the [decision list](2026-12-22-open-decisions-v1.md) and asked for one
design note before the contract versions change.

## What changed

Documentation only: the [design](../docs/plans/gate-v2-v1.md) and the board.

## What was found

- The board said that the random benchmark is uneven for strategies that are nearly always in the market. A simulation
  shows more. A candidate that enters at random should pass about 5.5% of the time. It passes:
  - 94.7% of the time when it goes short in a falling market, and 20.6% in a flat one;
  - 30.3% when it trades both sides;
  - 79.9% when it goes long with a quarter of its money in a falling market;
  - 0.0% when it is in the market 99% of the time.
- The cause is one rule: random trades are always long and use all the money, whatever the candidate does.

## Decisions

- **Version 2 places the candidate's own trades at other times.** Holding time, side, position size and number of trades
  stay. Every case above then passes 5% to 6.4% of the time.
- **This is wider than the accepted item**, which spoke only of high exposure. With that fix alone the new version would
  keep the 95% hole and need another version later.
- **Zero-trade candidates are stored as rejected** and the run goes on.
- **Exit reasons** use the engine's five words and need no new version.
- **New runs use version 2.** Version 1 stays, so that paused runs resume and old runs can be repeated bit for bit.

## Verification

- The simulation used 5,000 candidates per case and 200 random runs each; the method is in §5.1 of the design. The
  script is not committed. The implementation gets a calibration test on the real code.

## Risks

- **P13c refuses runs with the new versions** until its owner adds them: `gate-v2`, `random-entry-v2`, `bench-record-v2`
  and `validation-record-v3` in `original_lineage/semantics.rs`. This starts with slice S3, not with this design.
- Short, two-sided and small-size strategies that passed the Gate so far should be run again after S3.

## Resolution

Delivered by [#329](https://github.com/yoyoCadence/AlphaFactorForge/pull/329): head `9ea7f1a06861e105875e4c2f31440628eac2aff0`, merge `213cf7941107f3c27f3223bf13c433a105985f97`, workflow 51371665112.
All jobs passed on that head; Codex did not review it: over its usage limit.

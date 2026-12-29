# Handoff: every trade keeps why it ended (TRADE-REASON-001, Gate v2 slice S1)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `213cf79`
Status: delivered by #330

## Why

The engine knew why it closed each trade and dropped it. The database column, the agent results and the column 「原因」
were always empty. The maintainer accepted to keep it ([decision 9](2026-12-22-open-decisions-v1.md)); the
[design](../docs/plans/gate-v2-v1.md) calls it slice S1.

## What changed

- Both engines return `reason` with each trade: `signal`, `stop-loss`, `take-profit`, `reverse` or `eod`.
- It is stored with the trade by a saved backtest, a discovery run and an agent evaluation.
- It shows in the trade list of a run and in 歷史結果, and is in the exported CSV and JSON.

## Decisions

- **No contract version changes.** Fills, profit and metrics are the same; only the fixtures got the new field.
- **A reversal is always `reverse`.** With fills at the next open the engine had called it `signal`, which nobody saw.
- **Old trades stay without a reason.** It can only be known by running the backtest again.

## Verification

- 1,694 unit tests, 12 browser tests (the two trade lists and the export), 312 library tests, 1,001 program tests and
  the type check pass. Four deliberate faults were caught.
- The regenerated fixtures differ only in the new field and in the source hashes.

## Risks

- The exported trades CSV has a new last column, `reason`. A script that reads columns by position still works.
- Not seen in the packaged desktop app.

## Resolution

Delivered by [#330](https://github.com/yoyoCadence/AlphaFactorForge/pull/330): head `fcc1e91633f009bfe38ceb456d8852321554bb40`, merge `13f77b34cd9a9d32e2f3d307825bf23010ac7695`, workflow 51374549110.
All jobs passed on that head; Codex did not review it: over its usage limit.

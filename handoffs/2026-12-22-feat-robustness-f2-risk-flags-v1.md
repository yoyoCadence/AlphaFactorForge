# Handoff: overfit risk flags (FEAT-ROBUSTNESS-001, F2)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `c5bb8b2`
Status: delivered by #308

## What changed

- After a backtest, five lines above the metric tiles say what speaks against trusting it: few trades,
  out-of-sample decay, lucky parameters, exposure, and luck of the trades. Each is 紅燈, 黃燈, 沒有發現 or
  無法判斷, with what was measured and the rule behind a 「?」.
- The rules are those of [the plan](../docs/plans/overfit-risk-flags-v1.md). The maintainer accepted D1 to
  D4 as recommended on 2026-12-22.
- The stress test now runs after every backtest, in the worker, because one flag needs it. Its section
  still opens and closes as before.

## Where things are

- `src/services/overfitRisk.ts`: every threshold, the help text made from them, and
  `assessOverfitRisk`. Change a rule only here.
- `src/components/RiskFlags.tsx`: shows them.
- The last finished sweep and its trade minimum moved from `SweepSection` to `BacktestPanel`, because the
  parameter flag reads both.

## Decisions beyond the plan

- The parameter flag uses the sweep's own validity check (`sameSweepContext`), so a sweep of other costs,
  another dataset or another Holdout setting cannot vouch for a result.
- It also says 無法判斷 when a neighbour failed or has fewer trades than the sweep's own minimum, like the
  stability line of the sweep.
- An in-sample average of exactly zero counts as no gain, so nothing can be compared with it.

## Remaining

- The flags are not saved or exported, and the pop-out metrics windows do not show them.
- FEAT-ROBUSTNESS-001 is complete with this.

## Verification

- 42 new unit tests with one case on each side of every threshold, 2 new E2E tests. 20 deliberate faults,
  all caught.
- 1,666 unit and 145 E2E tests pass. Looked at in all ten skins and in a 380-pixel window.

## Resolution (added when acted on)

Delivered by [#308](https://github.com/yoyoCadence/AlphaFactorForge/pull/308): head `57ab8cb00bd182ed577f4badcb8ba3bb12cb7f51`, merge `96396ced708a48148b6f5db1edf921f99683190a`, workflow 51106310419.
All jobs passed on that head; the Codex review had no findings.

# Handoff: equity curve and drawdown (FEAT-RESULT-VIZ-001 S1)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `f87144b` (#292)
Spec: [`docs/creative-feature-roadmap.md`](../docs/creative-feature-roadmap.md) F1
Status: delivered by [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293)

## What changed

A finished manual backtest now shows a chart above its metrics table:

- the strategy's return since the start, against buy-and-hold over the same bars with the same fee
  and slippage;
- the fall from the last equity peak, below it on its own axis;
- a dashed line where out-of-sample begins, when the run had a Holdout.

Pointer or arrow keys read any bar. The chart goes with the rest of the result when an input changes.

| File | Role |
|---|---|
| `src/charts/equityCurve.ts` | all numbers, geometry and line colours; pure |
| `src/charts/EquityChart.tsx` | the SVG and its pointer and keyboard reading |
| `src/services/buyHoldCurve.ts` | the buy-and-hold run |
| `src/services/runArtifact.ts` | `baseline` on the completed run: starting equity and the buy-and-hold curve |

## Decisions

- **The curve is the full-period run.** The 樣本外 column restarts from the split with fresh money,
  so its return is not the curve's rise after the dashed line. The help text says so.
- **Buy-and-hold is display only.** It is not saved, exported or part of the run context.
- **`benchmarks.ts` is untouched.** Parity fixtures pin its source hash, so exporting its helper
  would mean regenerating them. A test requires `runBuyHold` to equal the suite's result instead.
- **Lines use the skin's text inks, not its accent.** In four skins the accent and the grey are too
  close to tell apart, and in two the accent is the drawdown red. A test covers all ten skins.
- **Long runs draw each pixel group's lowest and highest bar**, so a one-bar crash stays visible.

## Not covered

- The metrics pop-outs still show the table only.
- Not run in the packaged desktop app.
- Remaining slices of the task: KPI tiles, trade table, monthly-return heatmap.

## Verification

- On a real run the chart's last value equals `netReturn` and its lowest drawdown equals
  `maxDrawdown`, exactly, for both fill modes.
- 19 deliberate faults in the pure code are all caught.
- Four E2E tests: agreement with the table and removal when stale, pointer and keyboard reading,
  the Holdout line, and three window widths.
- Checked by eye in all ten skins.

## Resolution (added when acted on)

- 2026-12-22: merged as [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293) (head `84dde33`, merge `59cbffc`, workflow
  50987704728, seven exact-head jobs all successful). Codex reviewed `2fb4211` without findings;
  `84dde33` only adds the step that `native-metrics-smoke.mjs` needed.

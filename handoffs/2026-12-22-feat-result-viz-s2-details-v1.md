# Handoff: monthly returns and trade list (FEAT-RESULT-VIZ-001 S2)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `f87144b` (#292)
Previous slice: [S1 equity chart](2026-12-22-feat-result-viz-s1-equity-v1.md)
Status: delivered by [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293)

## What changed

A finished manual backtest now shows, below its metrics table:

- **Monthly returns**, one row per year with the year's compounded total. Shown only when the run
  touches two or more UTC months, because a single month repeats the net return.
- **Trades**, closed at first, then as the user left it; 200 rows at a time. The CSV export still holds all of them.

Both read the completed run. Nothing new is computed by the engine, saved or exported.

| File | Role |
|---|---|
| `src/services/monthlyGrid.ts` | months to year rows; pure |
| `src/components/RunDetails.tsx` | both tables |

## Decisions

- Months without a bar stay empty, so they do not read as a 0% month.
- Shading reuses the sweep heatmap's ramp and its ink choice, toward the skin's up or down colour.
  It is relative to the run's own strongest month. The signed number is always printed.
- The list has no exit reason: the engine does not record one (`ClosedTrade`).

## Not covered

- The metrics pop-outs still show the table only.
- Not run in the packaged desktop app.
- Remaining slice of the task: KPI tiles instead of the long metrics table.

## Verification

- The months of a run compound to its net return.
- Seven unit and component tests, three E2E tests, and a check by eye in all ten skins.

## Resolution (added when acted on)

- 2026-12-22: merged as [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293) (head `84dde33`, merge `59cbffc`, workflow
  50987704728, seven exact-head jobs all successful). Codex reviewed `2fb4211` without findings;
  `84dde33` only adds the step that `native-metrics-smoke.mjs` needed.

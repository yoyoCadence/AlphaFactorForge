# Handoff: chart axes, holding periods and a break-even heatmap (FEAT-CHART-AXES-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `e79b375` (#294)
Status: delivered

## What changed

**Time axis and crosshair.** The candle chart had no dates at all. It now has UTC time labels that
follow the zoom level and move with their bars when panning. Under the pointer, one label gives the
bar's time and another gives the price, volume or RSI at that height.

**Holding periods and out-of-sample.** With 買賣 on, the bars each position was open are tinted in
the colour of the marker that opened it. A dashed line marks the first out-of-sample bar.

**Sweep heatmap.** Net return, Sharpe, Calmar and Profit Factor now shade away from break-even in
two directions. Before, the best cell always got the strongest colour, even when every combination
lost money. Win rate and drawdown keep the old worst-to-best scale.

## Where things are

- `src/charts/chartLayout.ts`: every position on the chart, computed once. The canvas painter and the
  crosshair both read it.
- `src/charts/timeAxis.ts`: which bars get a label, and its text.
- `src/charts/Crosshair.tsx`: an SVG over the canvas, so moving the pointer no longer repaints the
  bars.
- `src/services/sweepHeat.ts`: which metrics have a break-even point.
- `ChartWindowSnapshot.splitIndex` carries the line to the native chart window.

## Decisions

- The out-of-sample line follows the live Holdout setting, not the last run, because a sweep uses it
  before any run exists. After a run the two are always equal: changing the setting clears the result.
- During replay the line appears only when the cursor reaches it, and a tint stops at the cursor
  whatever the length of the position.
- A combination that never traded is shaded as break-even. Its Profit Factor is stored as 0, which
  would otherwise look like the worst loss.
- A Profit Factor or Calmar of 99 stands for infinity and does not stretch the scale.
- The chart keeps its height. The time labels take 12 px from the price pane.

## Verification

- Unit tests for the axis, layout, tint and shading. They include labels never overlapping or being
  cut off across nine bar intervals, four zoom levels, three widths and missing candles. 19 deliberate
  faults are all caught.
- `e2e/chart-axes.spec.ts` (4) and one new heatmap test in `e2e/sweep.spec.ts`. They record what is
  drawn on the canvas.
- Checked by eye in all ten skins, before and after a run.
- The native chart window was checked in Chromium against a stand-in for the Tauri window and event
  bridge: axis, tint, line and crosshair appear there and follow the main window. It has not been
  opened in the built desktop app, and CI's `native-smoke` does not cover it.

## Not done

- The canvas still cannot be read by keyboard (A11Y-SEMANTICS-001).

## Resolution (added when acted on)

Delivered by [#295](https://github.com/yoyoCadence/AlphaFactorForge/pull/295) (head `f23c32e`/merge `5bdcf82`, workflow 50994889276, seven exact-head jobs all successful). The Codex review found one defect, fixed before the merge: an infinite Profit Factor
or Calmar looked neutral when no other cell was away from break-even. Keyboard access to the chart
followed in A11Y-SEMANTICS-001 (`2026-12-22-a11y-semantics-v1.md`).

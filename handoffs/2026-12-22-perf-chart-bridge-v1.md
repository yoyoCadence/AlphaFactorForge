# Handoff: chart window transfer (PERF-CHART-BRIDGE-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `96396ce`
Status: delivered by #309

## What changed

- The desktop's chart window gets the candles only when they are new to it. Every other change
  (strategy, overlays, Holdout, trades) sends a view without them. For the 600-bar sample a view is under
  a quarter of a full snapshot; for longer datasets the candles are nearly all of it.
- **Fixed on the way:** after another dataset was selected or imported in the main window, an open chart
  window stayed on 「主視窗尚未載入資料集」. The main window announces a dataset before its candles are
  loaded, and the chart window then kept the empty list, because the dataset was still the same.

## Where things are

- `src/tauri-client/windowBridge.ts`: `ChartWindowView`, the event `aff:chart-view`, `applyChartView`,
  `mergeChartSnapshot`.
- `src/components/ChartSection.tsx`: `publishNativeChart` decides what to send.
- `src/components/ChartPopoutWindow.tsx`: a view of a dataset whose candles the window lacks makes it ask
  for everything again, with the same ready event as at its start.

## Decisions

- The candle array is kept when a full snapshot repeats the same dataset with the same number of bars.
  Otherwise the chart would reset its zoom. Datasets never change after import.
- No new permission: the events stay addressed to one window.

## Remaining

- A view still carries all trades of the backtest.

## Verification

- `e2e/window-sync.spec.ts` runs both windows side by side with a small copy of Tauri's event commands: 4
  tests. The dataset test fails on the old code. 3 new unit tests.
- 9 deliberate faults: 8 caught. The ninth was a condition that made no difference, and is gone.
- The native smoke (CI, Windows) now opens the chart window too: `scripts/native-chart-smoke.mjs`. It was
  tried here against the mock, where it passes, and fails on the old code.
- 1,669 unit and 149 E2E tests pass.

## Resolution (added when acted on)

Delivered by [#309](https://github.com/yoyoCadence/AlphaFactorForge/pull/309): head `126651ba791874fd918bfad0b84da48165ddf22d`, merge `b439da502c348b2a63adb773aa85fd0d91942cdd`, workflow 51109288590.
All jobs passed on that head; the Codex review had no findings.

# Handoff: headline tiles (FEAT-RESULT-VIZ-001 S3)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `f87144b` (#292)
Previous slice: [S2 monthly returns and trades](2026-12-22-feat-result-viz-s2-details-v1.md)
Status: delivered by [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293)

## What changed

A finished manual backtest now leads with six tiles: 淨報酬, 最大回撤, Sharpe, Profit Factor, 勝率,
交易數. With a Holdout each tile also carries the 樣本內 and 樣本外 values, and the return tile always
carries buy-and-hold's. The 12-row table moved under 「全部指標」: closed at first, then as the user
left it.

`src/components/KpiTiles.tsx` takes its formats and columns from `MetricsTable.tsx`, so a tile and
the table cannot disagree. The metrics pop-outs are unchanged and still show the whole table. The
short-sample warning stays visible outside the folded part, because Sharpe is annualized.

## Decisions

- Trade count is a headline number, so that a good ratio is read next to how little it may rest on.
- Tiles are outlined, not filled. On a filled tile the small grey text falls below 4.5:1 in four
  skins, and one skin's fill is bright yellow.
- No warning colours or thresholds. Those belong to FEAT-ROBUSTNESS-001 and need the maintainer.

## E2E tests changed

`holdout.spec.ts` and `annualization-samples.spec.ts` open 「全部指標」 before looking for the table's
columns. Their assertions are otherwise the same, with one added for the tiles.

`scripts/native-metrics-smoke.mjs` needed the same step and was missed at first, so the PR's first
`native-smoke` run failed on the hidden 樣本外 column. The desktop app was behaving as designed. When
a change moves or folds something, search `scripts/native-*.mjs` as well as `e2e/`.

## Verification

- Three component tests, one new E2E test, and a check by eye in all ten skins and at 380 px.
- The corrected native script passes from start to end in Chromium against a stand-in for the Tauri
  window and event bridge; the old one fails there exactly as in CI. The stand-in was not committed.
- The built desktop app is exercised only by CI's `native-smoke` job, which covers the metrics table
  and its window. The chart, monthly returns and trade list have not been looked at there.

With this slice every part of FEAT-RESULT-VIZ-001 is done.

## Resolution (added when acted on)

- 2026-12-22: merged as [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293) (head `84dde33`, merge `59cbffc`, workflow
  50987704728, seven exact-head jobs all successful). Codex reviewed `2fb4211` without findings;
  `84dde33` only adds the step that `native-metrics-smoke.mjs` needed.

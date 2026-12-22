# Handoff: deleting a dataset (FEAT-DATA-ENTRY-001 S2)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `0e73b23` (#296), after S1 (`2026-12-22-feat-data-entry-v1.md`)
Status: delivered

## What changed

- 資料集 has a 刪除 button. It asks once in place, with the focus on 保留.
- Only a dataset that nothing depends on is deleted, together with its candles. Otherwise nothing
  changes and the page names what depends on it, such as 「回測摘要 1 筆」.
- New Tauri command `delete_dataset`, which returns the dependent rows per table. An empty list means
  the dataset is gone.

## Where things are

- `src-tauri/src/db/dataset_delete.rs`: the check and the delete, in one write transaction. It is not
  in `repositories.rs` because `fixtures/research/original-input-pinning-v1.json` pins that file.
- `src/components/DeleteDataset.tsx`, `src/services/datasetText.ts`, and `deleteDataset` in
  `BacktestPanel.tsx`.

## Decisions

- The schema would delete saved backtests and discovery jobs with their dataset. Results cannot be
  recovered, so they block the delete instead. The app has no way to delete those results, so a
  dataset that has any stays.
- The tables to check come from SQLite's own foreign keys, so a table added later is covered. A
  discovery run also counts when only its configuration names the dataset.
- Deleting data does not reset trial counts: those live in the trial registry under the dataset's
  content hash, and any registered research attempt blocks the delete.
- Agents get no delete command.
- The file does not shrink; SQLite reuses the space.

## Verification

- Rust: 4 tests in `dataset_delete.rs`. `e2e/delete-dataset.spec.ts`: 2 tests, against the mock.
- The real command and its argument name are exercised by a new step in the CI `native-smoke` job.
- The question was looked at in all ten skins.
- `e2e/result-context.spec.ts` line 140 failed once while the CPU was busy. Unmodified `main` failed
  there in 3 of 6 runs under the same load: the test had 250 ms to see the loading state. It now has
  1.5 s and passed 6 of 6 under that load.

## Resolution (added when acted on)

Delivered by [#297](https://github.com/yoyoCadence/AlphaFactorForge/pull/297) (head `01989a1`/merge `75d06bb`, workflow 51002119853, seven exact-head jobs all successful; no Codex review, its usage limit was reached).

# Handoff: importing candles from files (FEAT-DATA-ENTRY-001, IMPORT-UX-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `0e73b23` (#296)
Status: delivered. Deleting a dataset is S2, in
`2026-12-22-feat-data-entry-s2-delete-v1.md`.

## Why

Import took only pasted JSON objects and trusted the interval written in them. Without one it
assumed `1h`, and `barsPerYear` treats any interval it does not know (such as `30m`) as daily. Both
gave wrong CAGR, Sharpe, Sortino and Calmar without a message.

## What changed

- **Formats.** JSON objects, exchange arrays (`[open time, open, high, low, close, volume, …]`) and
  CSV, pasted or opened as a file. CSV may have a header, a few title lines above it, quotes, and
  `,` `;` tab or `|` as separator.
- **Columns.** Known names are matched. Others are asked for, never guessed from their position. A
  file without any header is read in the exchange order and the choice is shown.
- **Time.** Epoch seconds, milliseconds, microseconds or nanoseconds, or date text. Text without a
  time zone is UTC.
- **Interval.** It comes from the timestamps. A label that contradicts them, an interval the
  annualisation does not support, or fewer than two bars is refused.
- **Before importing**, the page shows format, bar count, interval, period and missing bars. After a
  refusal it names the line or bar.
- **Dataset details.** The selected dataset shows its period and source, and whether bars are missing
  or its interval label is wrong. Datasets stored before this change are checked too.

## Where things are

- `src/services/candleImport.ts`: text to table to candles. `src/services/candleSpacing.ts`: interval
  and gaps. Both are pure.
- `src/components/ImportPanel.tsx`, `src/components/SpacingWarnings.tsx`, and `DatasetHealth` in
  `src/components/DatasetSection.tsx`.

## Decisions

- Nothing is repaired: a bad or duplicate bar refuses the whole file. Rows out of order are sorted.
- Gaps are reported, not refused. Exchanges have outages, and markets that close have gaps every day.
- The content identity still comes from `prepareDatasetImport`, and Rust checks it again as before.
- Files over 200 MB are refused in the window. The agent command `dataset.import` is unchanged and
  still trusts the interval it is given.
- A dataset stored with a wrong label is only marked. Relabelling it would change its identity hash;
  import it again instead.

## Verification

- Unit tests for both services and `e2e/import.spec.ts` (3 tests): a CSV with gaps through to a
  backtest, unknown column names, and a wrong or absent interval label.
- 21 deliberate faults in the two services: 18 were caught at first. The other three were in checks
  that repeated another one. Two of those checks were removed, after which the existing tests catch
  the third. A missing test for a 60th second was added.
- A 525,600-row, 37 MB CSV was read and checked in about 1.4 s in Node.
- The form was looked at in all ten skins.
- Not run in the packaged desktop app beyond the CI `native-smoke` job, which pastes JSON.

## Resolution (added when acted on)

Delivered by [#297](https://github.com/yoyoCadence/AlphaFactorForge/pull/297) (head `01989a1`/merge `75d06bb`, workflow 51002119853, seven exact-head jobs all successful; no Codex review, its usage limit was reached).

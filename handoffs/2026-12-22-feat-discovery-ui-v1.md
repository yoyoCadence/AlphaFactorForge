# Handoff: discovery over several parameters (FEAT-DISCOVERY-UI-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `b49055d`
Status: delivered by #306

## What changed

- The discovery panel takes several parameter axes (「＋ 參數軸」, 「移除」). A new axis starts with one
  value, the strategy's own, so adding it changes nothing until its range is set.
- The number of candidates is what the run will test: unreasonable combinations, such as a fast MA that
  is not shorter than the slow one, are left out and counted apart. Before, the panel counted them.
- More than 256 combinations are refused in the panel, before anything is sent.
- A progress bar. Failed and skipped candidates fill it in another colour.
- A result row opens its validation record in 歷史結果, by mouse or keyboard.

## Where things are

- `src/services/discoveryRunConfig.ts`: `countCandidates`. It is not in `candidateEnumeration.ts`,
  whose hash the runner's parity fixture pins; a test compares the two for five sweeps.
- `src/components/ResultsExplorer.tsx`: the `request` property. A request opens the explorer, reads the
  list again only if the record is not in it yet, then selects the record and moves to it.
- The result event carries the id of its record, so nothing is matched by guess.

## Decisions

- The filters of the explorer are not changed by a request. If they hide the record, the explorer
  already says so and shows it below the list.
- The cap of 256 stays. The contract allows 4096, but each candidate adds to the data-mining penalty and
  to the run time, and nobody asked for more.
- The mock's record has an old version on purpose: no backtest ran in the browser that a current record
  could hold. The explorer shows such records without their snapshot.

## Remaining

- The axes are not remembered over a restart.

## Verification

- 3 new unit tests, 3 new E2E tests. 18 deliberate faults, all caught.
- The preview count is compared with the real enumeration for five sweeps.
- Looked at in all ten skins.
- Not checked against the real runner on a desktop: the mock stands in for it. The runner already
  took several axes, and its parity fixtures cover them.

## Resolution (added when acted on)

Delivered by [#306](https://github.com/yoyoCadence/AlphaFactorForge/pull/306): head `f4a755b1f6ea34ab445f596d63a4ea81965780c4`, merge `dedffc6aa47ddba9cc24b859fe9ff851a1412c1e`, workflow 51073267836.
All jobs passed on that head; the Codex review had no findings.

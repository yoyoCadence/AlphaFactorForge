# Handoff: sweep neighbourhood stability (FEAT-ROBUSTNESS-001 S1, roadmap F5)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `75d06bb` (#297)
Status: delivered by #298. The session log is S2, in
`2026-12-22-feat-robustness-s2-session-log-v1.md`.

## What changed

After a sweep, a row under the buttons says how the best combination's worst neighbour did, and
offers 「套用最穩」: the combination whose worst neighbour is best (◆ in the heatmap). A checkbox makes
the heatmap show the worst nearby value instead of each cell's own.

## Rules

- The neighbourhood is a combination and the ones one step away (8 in a 2-D sweep, 2 in a 1-D sweep).
- Its value is the worst one in it. An average would let one lucky neighbour hide a bad one.
- A combination at the edge of the swept range has no value, because the outside was not tested. The
  page says so when the best combination is at the edge.
- Every cell of the neighbourhood needs at least 10 trades (editable). With few trades one lucky trade
  can carry the result.
- The step decides what "near" means. A smaller step makes neighbours look alike without making the
  strategy more robust; the help text says so.

## Where things are

`src/services/sweepStability.ts` (pure), `SweepStability` in `src/components/SweepSection.tsx`. The
sweep itself, its worker and its result are unchanged.

## Verification

- 8 unit tests, 2 E2E tests. 13 deliberate faults in the calculation were all caught.
- Looked at in all ten skins.
- The Codex review found that a two-parameter sweep with a single value of the second one was treated
  as a one-parameter sweep and got a "most stable" combination. Such a sweep is now all edge.

## Remaining

- 10 trades is a default for this row only. The thresholds of the risk flags (F2) need the
  maintainer's sign-off and are not implemented.

## Resolution (added when acted on)

Delivered by [#298](https://github.com/yoyoCadence/AlphaFactorForge/pull/298): head `f7b86e47304c6563b1f017138e7f95fecd3251a2`, merge `2b0349ee215a07ffbfbb7e6fa2ebf8f1c78fdc0e`, workflow 51043249670. All seven
jobs passed on that head. The Codex review's one finding (S1) was fixed before the merge.

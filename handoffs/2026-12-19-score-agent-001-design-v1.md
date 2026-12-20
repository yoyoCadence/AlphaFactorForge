# Handoff: search cost of repeated agent evaluations (SCORE-AGENT-001 design)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/score-agent-001-v1.md`](../docs/plans/score-agent-001-v1.md)
Status: design (Mode A, docs only); the delivery PR records CI and merge

## Why now

The agent evaluation contract recorded residual risk R1. An agent that evaluates one
strategy at a time gets `testedCombinations` N = 1 every time, so score-v1's data-mining
penalty `clamp01(log10(N)/4)` is always 0. Fifty attempts are counted in the trial ledger
and reported as `datasetTrialCount`, but the score the agent ranks by does not reflect
them.

## Ownership

Earlier today this session and the other account's agent each built 4b-3b independently,
from the same start. This session's version was withdrawn in favour of #269, and its
commits were reverted on this branch, so the branch nets to `main`. The maintainer then
assigned SCORE-AGENT-001 to this session. The P13c line stays with the other agent. The
board's Next entry records this so the two never build the same slice again.

## Decision summary

- **Option A rejected: score-v2 with N = max(N, K).** It makes the score depend on
  registry state instead of the inputs. That breaks B8 (`outcomeDigest`), TS/Rust parity,
  and comparability with every score-v1 result.
- **Option C kept out of this design: statistical correction at Train/Validation.** The
  multiple-testing correction already exists in confirmation (P13), where
  `precision_plan_from_count` uses `prior_trials` = the family's earlier effective trials.
  Agent evaluations on a dataset with a unique snapshot count toward that family.
- **Option B adopted.** A non-authoritative `search` block (`agent-search-cost-v1`) on
  `evaluation.run`, and a new read-only `evaluation.searchCost {validationRecordId}`:
  - `scoreAtSearch = score − (searchPenalty − runPenalty)`, with
    `searchPenalty = w·clamp01(log10(max(N, K))/cap)`;
  - w and cap come from the record's own score breakdown `config`, since `ScoreBreakdown`
    stores the complete configuration that scored it. `runPenalty` must equal the
    breakdown's dataMining contribution bit for bit, or the read is refused;
  - it is computed at read time with the current K, kept out of the record and the
    digest, and is `null` when the gate fails.

  A first draft took w and cap from the run's resolved config. That was corrected before
  merge: the breakdown already carries the config, so records without a run are covered
  too.

## Verification

Docs only. Each cited fact was checked against the sources named in the design §1 at
`main` @ `b3bf3d4`: the score contract's dataMining row, `precision_plan_from_count`,
`register_lineage`/`unique_snapshot`, the B8 record definition, and `check_agent_profile`.
No runtime, schema, fixture or script changes.

## Next

Implement the design: the `search` block, `evaluation.searchCost`, the catalog and doc
regeneration, and the §4 acceptance tests and mutants. That is one PR after this design
merges.

## Resolution (added when acted on)

- **Design delivered** by [#270](https://github.com/yoyoCadence/AlphaFactorForge/pull/270): head
  `61cd280`, merge `c171fee`. Workflow 50455973292 ran seven exact-head jobs, all successful. The
  automated Codex review of the first head (`95a219f`) had no findings; `61cd280` only corrected
  where w and cap come from.
- **Implementation** followed in the next PR. See
  [`2026-12-19-score-agent-001-search-cost-v1.md`](2026-12-19-score-agent-001-search-cost-v1.md).
  It made one amendment to the design, recorded in its §3.1: `scoreAtSearch` is recomputed in
  score-v1's own summation order instead of subtracted, so it is bit-identical to score-v1 at
  N = max(N, K).

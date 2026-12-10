# Handoff: agent evaluation contract (AGENT-API-5-design)

Date: 2026-12-09
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Contract: [`docs/plans/agent-api-evaluation-v1.md`](../docs/plans/agent-api-evaluation-v1.md)
Status: resolved: delivered by #252 (merge `b6fe487`) on 2026-12-09

## Summary

This freezes the `evaluation.run` contract before any code, as the plan requires for this
high-risk slice. An agent evaluates one library params strategy on one workspace dataset
and gets back:

- Train/Validation evidence, gate and score;
- the trial-ledger count for that dataset;
- an `agent-evaluation-record-v1` reproducibility record that anyone can re-run to
  compare `outcomeDigest`s.

It never returns Test or `full` results.

## Facts the contract rests on (verified in code, cited in §1)

- **E1.** A single-candidate `discovery.start` is already a full evaluation through the
  per-candidate pipeline. `evaluation.run` therefore adds no new runner and no new
  execution path: the command line builds a frozen-default config and dispatches
  `discovery.start`.
- **E2.** Every run registers a `Variant` trial batch before execution, so accounting
  (B4) comes by construction. Agent-imported datasets belong to the unknown family:
  recorded, never admitted.
- **E3.** The runner's candidate identity (a bare definition) differs from the library
  identity (with markers). The record carries both.
- **E4/E7.** Results link through `discovery_jobs` to `validation_records`. The runner's
  record keys are fixed: `testedCombinations` is the data-mining N, and `splitPlan.test`
  is a bar range only. B7 is therefore a fail-closed key allowlist, not a substring match
  on "test"; my first draft had the substring rule, which would have refused every
  legitimate record.
- **E5.** The server-side config mirrors the desktop's `buildDiscoveryConfig` field by
  field.
- **E6.** The score's data-mining penalty is per run.

## Amendment before merge (`9d002ed`)

While preparing AGENT-API-5, a second verification pass found that the first draft read
the outcome as "the latest validation record for (candidate strategy, dataset)". A
replay, or a later evaluation of the same candidate with a different seed, would then read
another run's result.

The contract now uses the run's own research attempt: `research_attempts.discovery_run_id`,
whose `outcome.recordId` names exactly the record that run wrote. That attempt also links
an immutable candidate-result artifact. A replay-after-reevaluation acceptance criterion
was added. Backtest summaries are overwritten projections and are explicitly not used.

## Decisions for the maintainer to know (contract §5)

- **R1.** Cross-run agent iterations are counted and reported (`datasetTrialCount`), but
  the score v1 penalty does not include them. Folding ledger counts into the score is a
  score-contract change (high risk, under parity) and is proposed as a separate
  `SCORE-AGENT-001` design, not part of this contract. Until then, reviewers read
  `datasetTrialCount` next to the score.
- **R2 and R3.** These are accepted as described in the contract.

## Verification

Docs only. Every cited fact was checked against the code paths named in §1. There is no
runtime, schema or fixture change.

## Next

AGENT-API-5 implements the contract, with the acceptance criteria in §6.

## Resolution (added when acted on)

Delivered by [#252](https://github.com/yoyoCadence/AlphaFactorForge/pull/252):

- head `a147031`, normal merge `b6fe487` on 2026-12-09, at the expected head SHA;
- workflow 48252199718 ran all seven exact-head jobs successfully.

The automated Codex review could not run because the reviewer's usage limit was reached,
so the PR had no review findings. The amendment made before merge (`9d002ed`), which takes
the outcome from the run's own research attempt rather than the latest record, is part of
the delivered contract. AGENT-API-5 implements it
([handoff](2026-12-10-agent-api-5-evaluation-v1.md)) and records this receipt on the board.

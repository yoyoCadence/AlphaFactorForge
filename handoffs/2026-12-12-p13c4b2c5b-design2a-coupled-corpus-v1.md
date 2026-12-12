# Handoff: coupled original market+trial corpus (P13c-4b-2c-5b-design-2a)

Date: 2026-12-12
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-design2a-coupled-corpus
Board item: P13c-4b-2c-5b-design-2 (child design-2a)
Status: corpus frozen locally; delivery pending. Design-2b and the producer controls stay open.

## Summary

This slice freezes the links that a whole trial consumer must find between the sealed workspace
graph and a captured registry. The corpus has three positive coupled cases (BTCUSDT, SPY, and
BTCUSDT with retained unrelated history). It also has twelve coherent refusals covering all ten
link checks. A stdlib Python author and an independent Node verifier produce and check it:
244344 LF bytes, SHA-256 `523650ba…ff64`.
[Contract](../docs/plans/research-original-coupled-trial-corpus-v1.md).

## Decision recorded here

**The frozen market families cannot start a campaign run unchanged.** Their configs declare
`walkForward` `{20, 8, 3}`, while their campaigns declare `samplePolicy` `{1, 1, 2}`. Candidates 1
and 3 would get an `Ok` report whose plan differs from the policy, so `bind_campaign` refuses
before registration.

The coupled configs change only `walkForward` to the policy. Every candidate then takes the
`candidate_lookback` error path. Hypothesis, strategy, seeds and engine hashes are unchanged.
Split hashes are recomputed at the verified counts (4 bars for crypto and 2 for ETF, not the
projections' counterfactual 600). The market corpora are not rewritten.

Dynamic originals are carried only as labelled example values: workspace and registry IDs, chain
values, timestamps, receipt counts and admission status/report. Producer controls substitute the
actual IDs and recompute everything else exactly.

## Verification

- `python3 alpha-factor-forge/scripts/generate-original-coupled-trial-corpus-v1.py` reproduces
  the same bytes on a rerun.
- `node alpha-factor-forge/scripts/verify-original-coupled-trial-corpus-v1.cjs` passes:
  - 3 positives and 12 refusals are re-authored from their recipes;
  - 12 source pins at `31b366e` and 6 immutable packages match;
  - all 9 invalid-artifact controls are caught.
- No runtime, schema or existing fixture change. Local Rust and TS suites were not run for this
  documentation/data slice; CI runs them on the PR.

## Next

1. Deliver this PR (CI and review).
2. Producer controls: run each recipe through the unchanged original campaign start, ledger,
   export/import and conflict recording. Confirm that the NOT_ELIGIBLE admission row exists.
   Substitute the actual IDs and assert the rows exactly. If a producer refuses a recipe step,
   report it; do not construct rows instead.
3. Design-2b: the joint P/P+E/W/C/A/Q/O work contract. It must refuse every case here, with full
   global validation and no subset or filter.

## Resolution (added when acted on)

2026-12-12: delivered by #259 (merge `f6ce913`). Producer controls found that the original campaign start refuses the v1 positives at the walk-forward preflight, so v1 is superseded for producer work by [coupled corpus v2](../docs/plans/research-original-coupled-trial-corpus-v2.md) ([handoff](2026-12-12-p13c4b2c5b-coupled-producer-controls-v2.md)).

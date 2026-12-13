# Handoff: bounded trial consumer and its boundaries (P13c-4b-2c-5b-design-2b implementation)

Date: 2026-12-13
Repo: yoyoCadence/AlphaFactorForge
Board item: P13c-4b-2c-5b-design-2 (child design-2b, implementation)
Status: delivered by [#262](https://github.com/yoyoCadence/AlphaFactorForge/pull/262) and
[#263](https://github.com/yoyoCadence/AlphaFactorForge/pull/263).

## Summary

The bounded trial consumer runs as one composed operation with the lineage, warmup and market
consumers, as the [contract](../docs/plans/research-original-trial-consumer-v1.md) requires.
It measures the whole registry capture and the target, joins the joint preparation gate and the
whole-stage reservation, and only after warmup and market verification runs the chain check
over every event and batch, then the corpus link order on the admission's batch. It has one
static diagnostic; refusal reasons are a cfg(test) tap.

- #262: consumer (`original_lineage/trial.rs`, `trial/split.rs`), the guard test that counts the
  trial path's actual work, 4 positives and 12 coherent refusals on the unchanged original
  producers' workspaces and registries, the smallest copy-overrun mutation control and 13
  source mutants.
- #263: contract §6 exact/+1 boundary runs. Market side (`market_trial_boundaries.rs`): hash,
  copy, analysis, output and clone ceilings plus trial P and P+E, each observed at its exact
  ceiling and refused at the joint gate one unit over. Coupled side
  (`trial_consumer/boundaries.rs`): the lever points k = 1..4 match the frozen levers, and copy
  and analysis observe their nearest reachable point and refuse one unit over.

## Decisions recorded here

- **Split identity reserved at its widest form** (Yoyo, 2026-12-13, option 1). Its exact size
  needs the embargo that only warmup derives after the gate, so the reservation uses an upper
  bound. The contract, generator and verifier freeze `reservedTrialWork` next to the exact
  `trialWork`; registry capacity moves from about 4656 to 4652 events.
- **Contract §6.1 amendment** (#263). Three premises of §6 did not hold and the section now
  records what was built instead: market recipes have no campaign start or registry, so the
  runs attach one registry with a single lever batch; on the coupled positive base the copy and
  analysis remainders cannot reach the ceiling exactly (copy steps are multiples of 4, analysis
  steps are even), so those runs use the nearest point under and exactly one over; no clone
  recipe existed, so one was added.
- `research/mod.rs` stays unchanged (three market projection tests pin its bytes); the test
  bridge goes through `research/trial_ledger.rs`.

## Verification

- #262: head `b072b39`, merge `5b8fc61`, workflow 49070137341 ran seven exact-head jobs, all
  successful. Codex's P2 finding (intermediate split-identity allocations not counted) was fixed
  in the PR: each identity node is now constructed once and the guard charges it. Local full
  service suite: 892 passed.
- #263: head `ab41243`, merge `1708c56`, workflow 49104815662 ran seven exact-head jobs, all
  successful; Codex had no findings. Local full service suite: 905 passed.
- Fixture `original-trial-consumer-v1.json`: 37239 LF bytes, SHA-256 `0b9a3a45`;
  `node alpha-factor-forge/scripts/verify-original-trial-consumer-v1.cjs` passes (4 positives,
  12 refusals, 4 levers, 10 controls, 49 checks) and the generator reproduces the same bytes.

## Next

Design-2 is complete. Contract §7 keeps file, candle and availability (4b-3), supported action
and cost originals, and the actual-owner and registry final fence (4d) mandatory before any
`RegisteredSource`. The next slice is a Mode A scope note for 4b-3 immutable input pinning.

## Resolution (added when acted on)

<pending>

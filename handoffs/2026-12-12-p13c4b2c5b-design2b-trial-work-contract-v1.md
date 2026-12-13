# Handoff: trial consumer joint work contract (P13c-4b-2c-5b-design-2b)

Date: 2026-12-12
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-design2b-trial-work-contract
Board item: P13c-4b-2c-5b-design-2 (child design-2b)
Status: verified locally; delivery pending. Docs and unconsumed data only.

## Summary

The contract freezes how the bounded trial consumer measures, reserves and spends its work
over the sealed registry capture and the sealed workspace graph: one fixed 14-stage order,
every trial refusal after the single reservation with one static diagnostic, the exact trial
quantities (Pt, Wt, Ct, At, Qt, Ot) and how they compose with the warmup and market work
under the unchanged ceilings. [Contract](../docs/plans/research-original-trial-consumer-v1.md).

## Decisions recorded here

- **Trial coefficients.** The trial pass scales with the whole registry, so it uses audited
  coefficients (4 copy and 16 analysis units per text byte, 64 per node, 256 per row, plus an
  explicit sort term) instead of the market's (32, 128, 4096, 8192). With the trial
  coefficients a registry holds about 4656 events before the copy ceiling; with the market's,
  about 296. The implementation must audit its actual copy, clone and construction sites
  against these bounds. Yoyo chose these coefficients on 2026-12-12 ("1，加測試"), with a guard
  test.
- **Guard test.** The implementation must count the trial path's actual hash, copy, analysis,
  construction and output work at each site, assert it never exceeds the reservation for every
  case, lever and recipe (exactly equal for W, P and O), freeze the counts as a snapshot so any
  drift fails, and show the guard bites with a sized mutation. It runs in CI's
  `cargo test --locked`. It lands with the consumer code, which does not exist yet.
- **No second payload.** Target reconstruction compares fields of the already parsed payload;
  the global `event_id_for` check plus the attempt link authenticate every byte.
- **Boundaries.** Trial levers (unrelated batches with long `requestId`s) reach only the copy
  and analysis ceilings before the copy ceiling binds. W, P, Q and O keep the existing market
  exact recipes, each shortened by the measured trial work of its own genuine capture. Literal
  lever settings are frozen in the implementation's fixture from the actual measured base.

## Verification

- `python3 alpha-factor-forge/scripts/generate-original-trial-consumer-v1.py` reproduces the
  same bytes: 27417 LF bytes, SHA-256 `f008c71c…e68f`.
- `node alpha-factor-forge/scripts/verify-original-trial-consumer-v1.cjs` passes: 4 positives,
  12 refusals, 4 levers checked at five lengths each, 7 source pins at `49cb3d0`, 2 fixture
  pins and 9 wrong-model controls caught.
- The coupled corpus v2 verifier still passes.

## Next

1. Deliver this PR (CI and review).
2. Implementation: the bounded trial consumer and its controls (contract §7).

## Resolution (added when acted on)

Delivered by [#261](https://github.com/yoyoCadence/AlphaFactorForge/pull/261) (head `85d1f57`/merge `a9b9be5`, workflow 48986465551, seven exact-head jobs all successful; Codex had no findings). Implemented by #262 and #263 on 2026-12-13; see [the implementation handoff](2026-12-13-p13c4b2c5b-trial-consumer-v1.md).

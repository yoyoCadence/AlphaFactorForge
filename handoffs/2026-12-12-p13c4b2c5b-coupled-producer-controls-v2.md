# Handoff: coupled corpus v2 and producer controls (P13c-4b-2c-5b-design-2a)

Date: 2026-12-12
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-coupled-producer-controls
Board item: P13c-4b-2c-5b-design-2 (child design-2a, producer controls)
Status: verified locally; delivery pending. Design-2b stays open.

## Summary

The v1 coupled positives could not be produced: the original campaign start refuses them at the
walk-forward preflight before any write, because 4 and 2 bars are far below every candidate's
lookback. v2 appends longer market data through the original producers (300 BTCUSDT hours and 259
SPY sessions), gives configs and campaigns one walk-forward policy `{34, 4, 2}`, and sets the
holding allowance to 0. Every candidate is then `ELIGIBLE`, and the original start writes a real
admission, attempts and batch. [Contract](../docs/plans/research-original-coupled-trial-corpus-v2.md).

The cfg(test) producer controls start both coupled configs through `start_campaign_for_request`
and run all twelve refusal recipes through the original ledger, export/import and conflict
recording. All 3 positives and 12 refusals match the corpus exactly after ID substitution.

## Decisions recorded here

- **Holding allowance 0.** With 7, candidate 2 needs 279 bars; the SPY listing window has 259.
- **A new BTCUSDT revision with a listing date.** `bind_campaign` requires the binding's
  `listedAtMs` to equal the instrument's; the frozen revision has none.
- **Two rows the producers add.** Importing the source's genuine export adds its receipt, and the
  divergence recipe's third-registry batch stays in the registry with its own origin. v2 lists both.

## Verification

- `python3 alpha-factor-forge/scripts/generate-original-coupled-trial-corpus-v2.py` reproduces the
  same bytes: 314403 LF bytes, SHA-256 `64740a8d…6b19`.
- `node alpha-factor-forge/scripts/verify-original-coupled-trial-corpus-v2.cjs` passes, with 17
  source pins at `f6ce913`, 9 immutable packages and all 15 invalid-artifact controls caught.
- `cargo test --locked --no-default-features --bin alpha-factor-forge-service coupled_corpus`
  passes locally (2 tests; run with the service bin's `test` flag switched on locally only).
  CI runs the same module in the desktop bin's `cargo test --locked` on Windows.

## Next

1. Deliver this PR (CI and review).
2. Design-2b: the joint P/P+E/W/C/A/Q/O work contract over this corpus.

## Resolution (added when acted on)

<pending>

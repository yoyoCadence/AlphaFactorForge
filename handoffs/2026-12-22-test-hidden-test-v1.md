# Handoff: the TypeScript reference never reads hidden Test bars (TEST-HIDDEN-TEST-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `e7e8bed` (#291)
Status: delivered by [#292](https://github.com/yoyoCadence/AlphaFactorForge/pull/292)

## What changed

`alpha-factor-forge/src/services/validationRun.ts` now passes only the bars up to the end of
Validation to signals and backtests. Before, it computed signals over the whole array and limited
only the backtest range. The Rust runner already cut its candles at the same bar.

No result changes, because no signal reads a later bar (TEST-NO-LOOKAHEAD-001). The rule is
stricter than that: hidden Test values must not be read at all. Only the mock client and tests use
this module, so no real run was affected.

## Verification

For params, blocks and code strategies, a test replaces every bar after Validation with one that
throws when read, and expects the same result. All three cases fail on the old code. The
TypeScript suite and typecheck pass.

## Resolution (added when acted on)

- 2026-12-22: merged as [#292](https://github.com/yoyoCadence/AlphaFactorForge/pull/292) (head `6d49ddd`, merge `f87144b`, workflow
  50968007425, seven exact-head jobs all successful). Codex reviewed `6d49ddd` without findings.

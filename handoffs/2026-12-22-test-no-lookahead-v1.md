# Handoff: no signal reads a future bar (TEST-NO-LOOKAHEAD-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `7ac02fd` (#288)
Status: delivered by [#289](https://github.com/yoyoCadence/AlphaFactorForge/pull/289)

## What changed

Tests only; no product code changed.

- `alpha-factor-forge/src/services/noLookahead.test.ts` (73 tests)
- `alpha-factor-forge/src-tauri/src/discovery_core/no_lookahead_tests.rs` (4 tests)

## The rule

For every bar count `k`, the first `k` results computed from all bars must equal both:

1. the results computed from only the first `k` bars, and
2. the first `k` results after every later bar is replaced by very different prices.

The parity fixtures compare the two languages with each other, so a look-ahead mistake present
in both would pass them. This rule would not let it pass.

## Coverage

| | TypeScript | Rust |
| --- | --- | --- |
| Indicators | all | all |
| Params signals | all | all |
| DSL v1 and v2 | every indicator and operator | every indicator and operator |
| Blocks | every operand and rule | not implemented in Rust |
| Code | legacy and three-valued logic | not implemented in Rust |

Each signal test also requires the signal to fire, so the check is never empty. A control in each
language proves that the check finds a one-bar leak and a whole-series rescale.

**Not covered:** order timing in the backtest engine. By default a signal at bar `i` fills at the
close of the same bar, the price that completed the signal; `nextOpen` fills at the open of
`i + 1`. The backtest tests and parity fixtures pin both modes, but they do not say that the
default is realistic. That is the open decision EXECUTION-TIMING-DECISION-001.

## Result

No look-ahead was found. All 28 mutants that make an evaluator or indicator read a later bar are
caught (11 TypeScript, 17 Rust). Shifted conditions (`SHIFT` over a boolean) had no coverage in
the first draft and were added to both languages.

## Next

TEST-E2E-TYPECHECK-001.

## Resolution (added when acted on)

- 2026-12-22: merged as [#289](https://github.com/yoyoCadence/AlphaFactorForge/pull/289) (head `b15e7a3`, merge `51503eb`, workflow
  50957068655, seven exact-head jobs all successful). Codex reviewed `674cdbd` without findings;
  `b15e7a3` only corrects the fill-timing note.

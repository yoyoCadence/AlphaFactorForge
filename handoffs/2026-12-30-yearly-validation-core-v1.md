# Handoff: yearly validation core and its acceptance (ETF-VALIDATION-001, V1)

Date: 2026-12-30
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `ffc4bb2`
PR: #353, a draft
Status: accepted on simulated data. Waits for the independent review; not to be merged before it.

## Summary

- The first slice of the [rules for validating Taiwan ETF strategies](../docs/plans/tw-etf-validation-v1.md): yearly folds, choosing a
  rule again every year, independent entry events and the daily timing return with its test. The
  [contract page](../docs/yearly-validation-core-v1.md) describes them.
- The test was accepted on 12 to 15 years of simulated returns. All 24 kinds of strategies without skill pass less often than the
  frozen limit allows, at each of the three remaining shares. The worst upper bound is 0.90 times its share; the limit is 1.2.
- Nothing calls the new functions. No existing Gate, ledger or statistics code changed, and no market data was read.

## Decisions

- **Conditions first.** `bb4f06a` froze lengths, scenarios, seed, numbers of simulations and limits before the official run. Nothing in
  the code or the conditions changed afterwards.
- **Eight cells were added to the settled sixteen**, also before the run: rules that buy after falls, in a market where falls bring
  wilder days. They count in the same way and turned out to be the hardest.
- **A rule sees only the rows before the session it decides about, and not which fund it trades.** Looking ahead is impossible by the
  signature, not by a check.
- **An open position stays with the rule that opened it**, also when the yearly choice changes.

## Where things are

- `src-tauri/src/discovery_core/yearly_validation.rs` and `yearly_acceptance.rs`, each with its tests.
- `src-tauri/examples/yearly_acceptance.rs`: the runner. The commands are in §6 of the contract page.
- `fixtures/research/yearly-acceptance-v1.json`: the frozen conditions. `yearly-acceptance-v1-output.json`: the report.
- `scripts/author-yearly-validation-fixture.py`: independent reference of the functions in exact fractions.
- `handoffs/research/tw-etf-validation-v1/compare.py`: second implementation of three cells.

## Verification

- 21 new library tests pass. One recomputes every verdict of the committed report from its counts. Another repeats the first simulation
  of every cell, so the report cannot silently stop belonging to the code.
- The official run took 5.3 hours on 4 processors. It was stopped twice by a time limit of the environment and went on with the next
  unfinished cell. A cell interrupted halfway was run again from its start. Every simulation has its own seed, so this changes nothing.
- The binary was built again from this branch and is identical to the one of the official run. Both controls were run again with the
  documented command; the output is the same.
- The second implementation agrees on all nine rates it covers. It was needed: an earlier pilot had given much lower numbers for one
  cell. The reason was a different definition of a fall, not an error.

## Risks

- **The result holds for these models.** They have waves of volatility, fat tails and falls that bring wilder days. They have no crisis
  that lasts for years and no change of regime.
- **The rate depends on the entry rule.** The frozen cells cover one definition of a fall for a single rule and five for the yearly choice,
  0.33 to 0.92 standard deviations of 20 sessions. Looser ones were tried afterwards with
  `compare.py`: the margin shrinks with the time in the market, to 1.10 times the share for a rule that holds 86% of all sessions.
- **The test is strict.** Most rules without skill pass far below the share, and rules with skill pay for that with power.
- A formal test uses 19,999 resamples, the acceptance 3,199. Two pilots gave the same rates with both.

## Required Action / Decision

1. The reviewer verifies #353 independently.
2. After that, the maintainer decides about the merge. V2 to V5 wait for a hypothesis.

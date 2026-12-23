# Handoff: new strategies fill at the next bar's open (EXECUTION-TIMING-DECISION-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2efe760`
Status: delivered by #321

## Why

A new strategy was filled at the close of the bar that gave the signal. That price is known only when the bar is over,
so nobody can trade it exactly, and the result is optimistic. The maintainer accepted the change on 2026-12-23
([decision 1](2026-12-22-open-decisions-v1.md)).

## What changed

- `newStrategy()` in `src/services/strategy.ts` is what a new draft, 「預設策略」 and the discovery preview start from. It
  fills at the next open.
- `defaultStrategy()` stays as it was, with the fill at the close. It completes old stored definitions and is the base
  of the benchmarks' settings and the parity fixtures. Do not use it for something new.
- The help text of the execution settings says what the two choices mean.
- Four parity fixtures were regenerated with their scripts. Only the hash of `strategy.ts` in them changed.

## What does not change

Saved strategies, the draft that an existing installation has stored, benchmarks, contracts, hashes and the agent
commands, which always name the fill mode themselves.

## Verification

- 1,682 unit tests, 159 browser tests and the type check pass. Two deliberate faults were caught.
- On the built-in sample both modes give 11 trades and 14.48%; the drawdown is 8.28% instead of 8.35%, and the first
  trade starts one bar later.
- The Rust code did not change; its fixtures did, and CI runs its parity tests.

## Risks

- Someone who never changed the default still has a stored draft with the close. It keeps it until they choose
  「預設策略」 or change the field.
- For ETFs, which gap overnight, the size of the effect is not measured yet.

## Resolution

Delivered by [#321](https://github.com/yoyoCadence/AlphaFactorForge/pull/321): head `24cfa183362a97955c475411bac9afa414eb8093`, merge `f1492da09a41b0f43b03385696b7850be8fad539`, workflow 51225394800.
All jobs passed on that head; the Codex review had no findings.

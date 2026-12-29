# Handoff: numbers, costs and ledger of the execution kernel (P18 S1)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `274b293`
Status: delivered by #334

## Why

First slice of the [design](../docs/plans/execution-kernel-v1.md): books that match to the last unit, for paper accounts
and later for historical runs.

## What changed

- `discovery_core/execution_kernel/`: exact amounts with eight decimals, the terms of a venue and a broker, and buying,
  selling and valuing for one long-only cash account.
- [`docs/execution-kernel-v1.md`](../docs/execution-kernel-v1.md): the contract.
- `scripts/author-execution-kernel-fixture.py` and its fixture: the expected results, from code that shares nothing with
  the kernel.

Nothing uses the module. No run, record, command or screen changes.

## Decisions made here

- **A purchase shrinks to what the cash can pay, costs included.** The minimum commission makes the last lot depend on
  the total, so the kernel searches for the largest number of lots instead of dividing.
- **The venue's minimum also applies to sales**, as on a real venue. A smaller remainder stays in the account.
- **A sale whose costs exceed its proceeds uses the cash**, and is refused if there is not enough. Nothing is borrowed.
- **A number has one text.** `"0.10"` is refused, so equal records have equal bytes. Checkpoints in S2 need that.

## Verification

- 6 new Rust tests. They reproduce 389 steps in 39 cases exactly, 24 of the cases random. All 323 library tests pass.
- After every step: cash equals opening cash plus all bookings, and equity equals opening cash plus realized plus
  unrealized. No tolerance.
- 18 deliberate faults were all caught in the end. Two attempts first went unnoticed: one showed a case in the code that
  was not needed, now removed; the other a missing test for negative numbers, now added.
- The headless service builds without warnings.

## Risks

- An account is one instrument in one currency. Several instruments need a layer above it.
- Prices and quantities with more than eight decimals are refused, not rounded.

## Next

S2: orders, time rules, stops, repeated events and checkpoints.

## Resolution

Delivered by [#334](https://github.com/yoyoCadence/AlphaFactorForge/pull/334): head `4297aaa4955e5c8a4aa745b36424b267afad1be5`, merge `cb4acd88698857d6e81e54ccc0db82c9ded144e0`, workflow 51480910351.
All jobs passed on that head; Codex did not review it: over its usage limit.

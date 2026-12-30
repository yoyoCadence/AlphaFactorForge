# Handoff: design for backup and restore, and the open decisions

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `e3839cb`
Status: delivered by #340

## Summary

The accepted [decision list](2026-12-22-open-decisions-v1.md) is used up. The next useful work without a new decision is
the first half of P14: backup and restore of a workspace. This is its [design](../docs/plans/workspace-backup-v1.md).

The plan puts P14 after P13. This half does not need P13, and starting it early is a proposal of the agent, not a
decision of the maintainer. Only the order changes.

## What was found

All of it was tested on the built headless service with made-up data.

- **A copy made while the app is open can be empty.** The database file alone had 0 of 28 tables, and SQLite still called
  it intact.
- **A workspace without the trial ledger cannot be opened, not even to read.** That happens on a new computer, or when
  a cleanup tool deletes the ledger's folder. Refusing is deliberate, but the way out in the contract, importing an
  export, cannot be reached: no command or button calls the functions.
- **Putting an old workspace back is safe.** The trial count continues and never falls.

## Required Action / Decision

"As recommended" with the numbers is enough of an answer.

1. **Backup before a database upgrade (D1 of the design).**
   - Recommended: yes, inside the workspace, keeping the last two.
2. **A lost ledger without a backup (D2 of the design).** Today the workspace stays closed for good.
   - Recommended: open it for research, as the ledger contract §7.3 says, and mark its trial count as incomplete for
     good, so that it can never confirm a strategy.
3. **[#326](https://github.com/yoyoCadence/AlphaFactorForge/pull/326), the cost catalogue of P13c: R1 or R2?** P13 waits
   for it, and paper trading (P19) waits for P13.
   - That pull request recommends R1: the profile names the kinds of cost, and the run brings its own numbers. I agree,
     because R2 needs numbers that nobody has confirmed yet.
4. **P13c and Gate v2.** P13c refuses every run made since #332 until it knows `gate-v2`, `random-entry-v2`,
   `bench-record-v2` and `validation-record-v3`.
   - Recommended: its owner adds them next, after #326.
5. **The rest of AGENT-API-3b.** Campaigns need a cost profile and a listing date for BTC and ETH, and for Taiwan ETFs a
   settings file like `alpha-factor-forge/config/tw-etf-2025.example.json`, with values that a person has checked.
   - Until then agents can evaluate strategies, but not run campaigns on real data.
6. **Reviews.** Codex has been over its usage limit since #327, so every pull request since then was merged without a second
   reader.
   - Recommended: when it works again, let it read Gate v2 (#331, #332) and the split guard (#338) first. Those
     change which results count.

## Verification

- The experiments are listed in §1 of the design. The scripts are not committed.
- A throwaway Rust test showed that an empty ledger with an imported export is accepted by the old workspace.

## Resolution

Delivered by [#340](https://github.com/yoyoCadence/AlphaFactorForge/pull/340): head `eca25ce09560d081c5db50e12af8f49d1b11a222`, merge `926834e71348620288ea11fcd47c11f13e6bf1db`, workflow 51573522265.
All jobs passed on that head; Codex did not review it: over its usage limit.

2026-12-29:

- Item 1 (D1): the maintainer accepted it. Done in S4, see [the handoff](2026-12-29-copy-before-upgrade-v1.md).
- Items 3 and 5: another session recorded answers of the maintainer from 2026-12-27 in
  [#326](https://github.com/yoyoCadence/AlphaFactorForge/pull/326) (R1) and
  [#345](https://github.com/yoyoCadence/AlphaFactorForge/pull/345) (costs and listing dates, merged 2026-12-30).
- Item 6: Codex works again (seen first on #345, 2026-12-27). It has not read #327 to #344; #331, #332 and #338 matter most.
- Items 2 and 4 are open.

# Handoff: a panic in the discovery coordinator ends the run (RUNNER-FAILSAFE-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `ab5a18f`
Status: delivered by #319

## Why

One thread, the coordinator, hands out a run's candidates and stores their results. If it panicked, the run stayed
`running`, no new run could start, and a pause that was waiting never got its answer. Only a restart of the app
helped.

## What changed

- `src-tauri/src/discovery_runner/mod.rs`: the coordinator's panic is caught. The run becomes `failed` with
  "discovery coordinator panic: …", like after any other failure. A waiting pause is answered, and the next run can
  start. Candidates that were already stored stay.
- A panic also locks the database for the rest of the process. That lock is now released, but only if no
  transaction is open.

## A correction

The board said that this file is pinned by hash and therefore needs the maintainer. That was wrong, and it was my
note. The fixtures of the P13c research pin their sources at the commit they were made from, so later changes
are fine; the file had already changed twice since. Only these are compared with the current text, by
`market/*_projection_controls.rs`: `market/{registry,provenance,snapshot}.rs`, `market/sources/binance.rs`,
`discovery_core/market_foundation.rs`, `research/{mod,artifacts}.rs`, `identity.rs` and the migration `0008`. The
TypeScript hashes in `fixtures/rs-core/` have scripts that write them anew (`npm run fixtures:…`). The board
entries that repeated the mistake are corrected.

## Remaining

- If the failure itself cannot be stored, for example because the disk is full, the run still shows `running` until
  the next start repairs it. That is the same for every failure.

## Verification

- 996 Rust tests pass, four of them new; the headless build has no warnings. The TypeScript code did not change
- 5 deliberate faults, each caught.
- The panics are caused by the event receiver in the tests. No real panic of the coordinator is known.

## Resolution (added when acted on)

Delivered by [#319](https://github.com/yoyoCadence/AlphaFactorForge/pull/319): head `4f267d22898762601bffa5aaa199f6fc9257440e`, merge `0a23a910165e58824a436793b2f0fc4103434bf9`, workflow 51179441019.
All jobs passed on that head; the Codex review had no findings.

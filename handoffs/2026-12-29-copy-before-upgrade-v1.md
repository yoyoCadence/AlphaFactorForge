# Handoff: a copy of the database before an upgrade (P14, S4)

Date: 2026-12-29
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `00c8647`
Status: delivered by #346

## Summary

- A new build upgrades the database when it first opens a workspace, and the older build then refuses it. Until now, that
  was final. Now the program first stores a checked copy in `backups/` of the workspace.
- Without the copy there is no upgrade: the database stays as it is, and the message gives the reason and the space needed.
- The last two copies are kept. The README has the steps back to the older build.
- This is what §5.2 of the [runtime contract](../docs/research-runtime-contract.md) has asked for since P00.

## Decisions

- **The maintainer accepted D1 on 2026-12-29.** The rules are in §9 of the [design](../docs/plans/workspace-backup-v1.md).
- **Only the database is copied.** Migrations change nothing else. A full backup would also need the space of all stored
  documents, and a missing document would stop the upgrade.
- **A second copy of the same version replaces the first; the other one kept is of another version.** Keeping simply the
  last two would let an upgrade that fails halfway, and is tried again, push out the only copy the older build can open.
- **A damaged database is not upgraded.** The older build can still open it as far as it could before.
- **Going back is a manual step, not a command.** The older build does not know such a command, and the newer one would
  upgrade the database again.

## Where things are

- `src-tauri/src/db/copies.rs` (new) and its tests: the copy, what is kept, and the helpers that the backup shares.
- `src-tauri/src/db/mod.rs`: `open_at` calls it. Every host opens the workspace through this function.
- `src-tauri/src/desktop/startup_error.rs`: the messages. `AppError::NoCopyBeforeUpgrade` is new.
- `src-tauri/src/runtime/backup.rs`: a backup does not list these copies as left out, but it does list other files there.

## Verification

- 1,044 backend, 346 library and 7 real-program tests pass, the headless build has no warnings, and the format check passes.
- 16 of 16 deliberate faults in the new code are caught.
- With the real programs, the build from before migration 0011 and this one: the old one creates a workspace, the new one
  upgrades it, the old one refuses it, and after the steps of the README the old one opens it with its data.
- On a full disk: no upgrade, database intact, no half copy left. After making room, the upgrade works.
- Codex found that the new name of the copy was not written to the disk before the upgrade began. Fixed. A trace of the
  system calls shows the order: copy, rename, folder entries, and only then the upgrade. The 35 tests of these modules ran
  again after that.
- 2 million candles (215 MB): the first start takes about 4 seconds longer, once.
- The pull request also updates `zbus` from 5.18.0 to 5.19.1: an advisory of 2026-12-26 failed the audit job of every pull
  request. Linux desktop only, see [the audit](../docs/security-audit-cargo.md).

## Risks

- `backups/` can hold two extra copies of the database for good. Deleting them by hand is safe.
- A copy is no backup: it lies on the same disk. The README says so.
- The check of the copy finds damaged structure and missing values. The bundled SQLite 3.55.0 does not report broken
  `CHECK` rules, which other versions do; this also holds for `verify-backup`. Normal use cannot break such a rule.
- On Windows the folder entry cannot be forced to the disk, so a power cut within the first moments of an upgrade could in
  theory still lose the name of the copy.
- Not tried on Windows or in the packaged app. The first start after an update shows no progress while it copies.

## Required Action / Decision

- None for this slice. Decision D2 of the design (a lost trial ledger without a backup) is still open.

## Resolution

Delivered by [#346](https://github.com/yoyoCadence/AlphaFactorForge/pull/346): head `288f5c05c5b963acef0c06441d8a88d3d73df066`, merge `0d5fe2c03b9fe80056be025df8c916e4a9ee6c29`, workflow 52471096602.
All jobs passed on that head; Codex reviewed the first head and found one problem, fixed in the second commit.

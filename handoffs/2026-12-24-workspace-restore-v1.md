# Handoff: restore a workspace from a backup (P14, S2)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `95d93ce`
Status: delivered by #342

## Summary

`restore --from <folder>` turns a backup of S1 into a workspace. With it, three situations that locked a user out for good
have a way back, as long as there is a backup:

- the trial ledger was deleted, for example by a cleanup tool;
- the workspace moves to another computer;
- the ledger was put back from an older copy, for example by a system restore.

The error for a missing ledger now names this command.

## Rules

- The backup is checked in full before the first file is written.
- The folder must be new or empty. Nothing is ever overwritten. Without `--data-dir` it is the default workspace folder.
- The trials of the backup are merged into this user's ledger, never put in its place, so the count cannot fall.
- The folder is locked before the first file is written, and cleared after a failure only under that lock, so a program
  that takes the folder first keeps its files.
- The database is put in place last. If a step fails, what was written is removed. Trials that were already merged stay;
  they can only make the count too high.

## Where things are

- `alpha-factor-forge/src-tauri/src/runtime/backup.rs`: `restore` and `restore_into`.
- `tests/service_smoke.rs`: the first two situations with the real program. The set-up of the evaluation test became two shared
  functions; its assertions are unchanged.
- [Ledger contract](../docs/trial-ledger-v1.md) §24.

## Verification

- 1,031 backend tests passed. The lock rule and one more test came after that run; all 18 tests of this module pass with
  them. 346 library
  tests and 7 tests with the real program pass. Headless build without warnings; format check passes.
- 14 deliberate faults in the new code: every one fails at least one test.
- Real program: a workspace with one evaluated strategy, its ledger deleted, restored to a folder with no ledger. Its
  data was there, and the same strategy counted as the second trial.

## Risks

- If the program is killed during a restore, the folder holds pieces but no database. Starting the app there would make a
  new, empty workspace. Delete the folder and restore again.
- Two copies of one workspace can be used on two computers and merged later. Only if someone uses the same request ID by
  hand for different runs on both would the ledgers contradict; that family is then blocked for good, as the contract says.
- A damaged ledger file is not replaced. The error names its folder; move that folder away, keep it, and restore again.
- Without a backup, a lost ledger still locks the workspace. That is decision D2 of the
  [design](../docs/plans/workspace-backup-v1.md).

## Required Action / Decision

- None for this slice. The next slice, S3, brings both to the desktop.

## Resolution

Delivered by [#342](https://github.com/yoyoCadence/AlphaFactorForge/pull/342): head `5e3ce94f2cc25ae9427c5461d76b85cbd2ff593f`, merge `243ca93a4e8ee4aa44aad3c1848699200fb09c04`, workflow 51578563790.
All jobs passed on that head; Codex did not review it: over its usage limit.

# Handoff: back up a workspace and check a backup (P14, S1)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `926834e`
Status: delivered by #341

## Summary

Two new commands of the headless program, as designed in the
[backup design](../docs/plans/workspace-backup-v1.md) §3 to §5:

- `backup --out <new folder>` copies the database, the documents it names and the trial ledger. It needs no ownership,
  so it works while the desktop or a service has the workspace open.
- `verify-backup --from <folder>` proves that a backup is complete, unchanged and readable by this build.

Nothing that existed before behaves differently. There is no restore command yet; that is S2.

## Where things are

- `alpha-factor-forge/src-tauri/src/runtime/backup.rs`: all of it. `create` runs `verify` on its own result before the
  folder gets its final name, so a faulty backup is never reported as a good one.
- `REFERENCES` in that file lists every table that names a stored document. **A new table of that kind must be added
  there**, or its documents are only listed as left out.
- `db::require_known` is the check for a database of a newer build, which stood in `db/mod.rs` twice before.
- `TrialLedger::check_witnessed_json_lines` runs the checks of an import without a ledger.

## Behaviour worth knowing

- The backup contains the trial ledger of **all** workspaces of this user, because they share one.
- It fails, and leaves nothing, when a named document is missing or changed, or when the trial ledger is missing or
  older than the workspace.
- Files that it does not know are listed as left out. The access token, the lock and the log are left out silently.
- An additional file in a backup folder makes the check fail, because SQLite would read a journal next to the database.

## Verification

- 1,029 backend tests, 346 library tests and 6 tests with the real program pass; headless build without warnings; format
  check passes.
- 25 deliberate faults in the new file: every one fails at least one test.
- Real program with 1,051,200 made-up bars (97 MB): closed workspace, running service, and after the service was killed.
  All three backups were complete and passed the check. A debug build took 7 to 8 seconds.

## Risks

- Tried on Linux here; Windows runs in CI. A Windows virus scanner can block the final rename for a moment, so the
  program tries for five seconds. That case is not tested.
- The trial ledger's export has a limit of 256 MB, and the backup stops above it.

## Required Action / Decision

- None for this slice. The two open decisions of the design (D1, D2) concern later slices.

## Resolution

Delivered by [#341](https://github.com/yoyoCadence/AlphaFactorForge/pull/341): head `58ee8e9fc1b8f4686e0aa7187f921b30a9fa1ba6`, merge `95d93ce8e7d90dc5bd16f1c2f785804f02a882b5`, workflow 51576279521.
All jobs passed on that head; Codex did not review it: over its usage limit.

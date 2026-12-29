# Handoff: backup in the desktop, and a way out when the ledger is lost (P14, S3)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `243ca93`
Status: delivered by #343

## Summary

- The data card has 「備份整個工作區」. It stores the same backup as the command of S1 in a new folder under the
  downloads, checks it, and shows the path, the size and what was left out. The page stays usable meanwhile.
- If the workspace cannot be opened because its trial ledger is missing, older or another one, the startup message now
  says so in plain words and names `restore`. Before, it said only 「無法使用這個工作區」 with a code.

## Decisions

- **Downloads folder, no folder dialog.** Reports go there too, and a dialog would need a new dependency.
- **No restore button.** Restoring needs a workspace that is not open, and the case that matters most is the one in which
  the desktop does not start.
- **The message names `restore` only where it was tested to help**: `registry_missing`, `registry_rolled_back`,
  `registry_evidence_rolled_back`, `registry_replaced`. For `registry_diverged` and `registry_chain_broken` it does not:
  the ledger contract (§7.3) offers no way back for a ledger that contradicts the workspace.

## Where things are

- `src-tauri/src/commands/file_commands.rs`: `backup_workspace`.
- `src-tauri/src/desktop/startup_error.rs`: the messages.
- `src-tauri/src/runtime/backup_tests.rs`: the test behind the message for an outdated ledger, extended by a ledger that
  lost only a raised test count.
- `src/components/BackupPanel.tsx`, `src/services/workspaceBackup.ts`, `e2e/backup.spec.ts`.

## Verification

- 1,034 backend, 346 library, 7 real-program, 1,741 Vitest and 167 browser tests pass. After the browser run, the left-out
  files got a line of their own; the backup, download and import tests ran again with it.
- Type check, build, headless build without warnings, and format check pass.
- The panel was looked at in two skins.

## Risks

- Not tried in a packaged app: the button with the real downloads folder, and whether the installer puts
  `alpha-factor-forge-service` beside the program, as the background mode already assumes.
- The backup lies on the same disk until the user copies it. The panel says so.

## Required Action / Decision

- None for this slice. S4, a snapshot before a database upgrade, waits for decision D1 of the
  [design](../docs/plans/workspace-backup-v1.md).

## Resolution

Delivered by [#343](https://github.com/yoyoCadence/AlphaFactorForge/pull/343): head `ae7dc0513cb398b698ea066eb15146052c0ca500`, merge `a9187607f5f7cbb6788f2e29b010a0b700e3d8e1`, workflow 51580403516.
All jobs passed on that head; Codex did not review it: over its usage limit.

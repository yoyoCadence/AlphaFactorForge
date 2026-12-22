# Handoff: test directories that leave nothing behind (TEST-WINDOWS-TEMP-ISOLATION-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `05ef734`
Status: delivered by #313

## What changed

- `src/test_dir.rs`, compiled for tests only: `TestDir` is empty at the start and removed at the end. A
  directory that cannot be removed fails the test. It also removes the trial registry that belongs to the
  directory, because that one lies outside it.
- These tests use it, as the last field of their fixture: campaign runs, campaign admission, alpha records,
  the desktop and service hosts, the workspace, ownership, and the agent commands.

## Why

There were two causes, and both let a later run with the same process id read old data:

- Three groups removed their directory while its database was open. Windows refuses that, and the error was
  ignored.
- Most tests that open a workspace never removed its trial registry, on any system. One full run left 46
  of them in the temporary directory.

## Verification

- Reproduced on Linux: a small library refused to remove files that the process had open, and both runs got
  the same process id. The old code then fails the three campaign and admission tests named on the board.
  The new code passes.
- The two alpha failures did not appear this way. They do when an earlier run leaves its files behind for
  another reason, and the new code passes then too.
- The whole suite, 973 tests, passes twice with the same process id, once of it with that library. Nothing
  is left in the temporary directory.

## Remaining

- `coupled_corpus_controls.rs` still cleans up with its own code, which would not report a failure. It left
  nothing here. It belongs to the open P13c work and was not touched.

## Resolution (added when acted on)

Delivered by [#313](https://github.com/yoyoCadence/AlphaFactorForge/pull/313): head `5e44ee37c95ce99c8f39de5eec9d7054aa6e7cb7`, merge `2b3e3f3b0dc47653fa4bfcde700e046cc0006131`, workflow 51119440237.
All jobs passed on that head; the Codex review had no findings.

# Handoff: a shorter task board (DOC-TASKS-ARCHIVE-001)

Date: 2026-12-30
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `886ea11`
Status: delivered by #350

## Summary

- `tasks.md` went from 592 KB to 110 KB. An agent that reads the board at the start of a task saves about four fifths of it.
- "Current Snapshot" says what is true now. README and AGENTS.md call it the only source for the project's state, but its
  newest entry was of 2026-12-20, and it was 162 KB long.
- The maintainer accepted this on 2026-12-23 (item 11 of the [decisions](2026-12-22-open-decisions-v1.md)).

## Where things are

- `docs/history/tasks-done-until-2026-12-30.md`: the old "Done" section.
- `docs/history/tasks-snapshots-until-2026-12-20.md`: the old entries of "Current Snapshot".
- `tasks.md`: "Next", "In Progress", "Backlog" and the feature map of the old prototype are as they were, apart from the
  lines of this task and the status of P16, which was done but still said Backlog.

## For whoever writes in the board next

- Do not add an entry per pull request to "Current Snapshot". Replace what is no longer true.
- A finished task stays where it was planned, ticked, with the link to its handoff.
- Findings of a review enter the Backlog in the same pull request.

## Verification

- The moved text is unchanged apart from the link targets: putting it back gives the old file, byte for byte.
- All relative links in the three files lead to a file that exists.
- The moved text has no unticked task, and no task number in it is open but missing from the board.

## Risks

- A branch that adds to the old sections gets a merge conflict. None of the open pull requests does.
- Old notes that say "see Done" mean the file in `docs/history/` now. The "Done" section of the board links to it.

## Required Action / Decision

None.

## Next Suggested Step

The decisions under "Waits for the maintainer" in the board.

## Resolution (added when acted on)

Delivered by [#350](https://github.com/yoyoCadence/AlphaFactorForge/pull/350): head `8c0c5a8ec8dd3e49bbe7567cad96f69bed76327b`, merge `7e7799fa6b5ed96ac711c74637a1ea3d61eda42a`, workflow 52654397204.
All jobs passed on that head; the Codex review had no findings.

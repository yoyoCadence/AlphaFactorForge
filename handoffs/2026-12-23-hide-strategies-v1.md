# Handoff: hide strategies from the library list (PARITY-003, DB-CANDLE-INDEX-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `8d85308`
Status: delivered by #328

## Why

The library list only grew, and results, runs and the research history refer to its strategies. The maintainer chose to
hide strategies instead of deleting them ([decision 8](2026-12-22-open-decisions-v1.md)).

## What changed

- Migration `0011_strategy_hidden` adds `strategy_def.hidden` and drops `idx_candles_dataset_ts`, which repeated the
  index of the unique key.
- The strategy card has 「隱藏」 for the selected strategy. As soon as something is hidden, a checkbox shows the hidden
  ones in the list, where they can be brought back.
- `get_strategies` still returns every strategy, now with `hidden`, so past results keep their names.
- Agents have the command `strategy.setHidden`, and `strategy.list` returns `hidden`.

## Decisions

- **Hiding changes one mark.** Name, definition, lifecycle, dates and the order of the list stay.
- **Saving a hidden strategy again lists it again**, because the person wants it. A discovery run or an agent save that
  meets the same strategy leaves it hidden.
- **Agents cannot hide what a person saved** (`source` `manual`), in line with rule B6: they never relabel such a row.
- There is no confirmation, because it can be undone in the same place.

## Verification

- 1,691 unit tests, 164 browser tests, 1,000 program tests and the type check pass. Two deliberate faults were caught.
- Tests cover: only the mark changes; a person's save brings the strategy back and discovery does not; the upgrade of an
  old database; the candle query uses the remaining index; the agent command and its refusal.
- On a database with a million candles the migration took 0.04 seconds and freed 17 MB of 74 for later use. The file
  itself does not shrink.

## Risks

- An older version of the app refuses the database after the migration, as after every migration.
- Not seen in the packaged desktop app.
- Strategies are hidden one at a time. A discovery run can add hundreds; hiding them together would be a new item.

## Resolution

Delivered by [#328](https://github.com/yoyoCadence/AlphaFactorForge/pull/328): head `7c8f26e65a7338f27232a5354693edc3ffb1ee37`, merge `7930973f43c76edc382b2fadafebb322e5301bc0`, workflow 51369016413.
All jobs passed on that head; Codex did not review it: over its usage limit.

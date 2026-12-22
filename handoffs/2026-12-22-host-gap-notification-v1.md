# Handoff: distinct causes in the gap test (CI-HOST-GAP-NOTIFICATION-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `386ff26`
Status: delivered by #312

## What changed

`a_missing_terminal_ledger_row_makes_the_window_re_read_once` (`discovery_runner/tests/host.rs`) allowed at
most two notifications in total. It now requires each notification to have its own cause. The check that the
gap is announced exactly once is unchanged, and so is the product code.

## Why

The runtime contract asks for one notification per fact. The state can move without a ledger row before the
gap appears; that is a third fact and a valid third notification. It happened in a CI run of #239.

## Verification

- With such a state change added to the test, the window got three notifications (state versions 1, 2 and
  9): the old limit fails and the new check passes. The addition was only for this trial.

## Resolution (added when acted on)

Delivered by [#312](https://github.com/yoyoCadence/AlphaFactorForge/pull/312): head `575865fe42bd44ba2e536b50852b68cdb61a112b`, merge `05ef7343631e662940f4b04a38330f8e4abf963f`, workflow 51116978117.
All jobs passed on that head; the Codex review had no findings.

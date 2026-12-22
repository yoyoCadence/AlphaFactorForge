# Handoff: decimal axis values (NUMERIC-SWEEP-001 implementation)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `ac707ad` (#286)
Design: [`docs/plans/numeric-sweep-001-v1.md`](../docs/plans/numeric-sweep-001-v1.md) (corrections in §9)
Contract: [`docs/discovery-config-contract.md`](../docs/discovery-config-contract.md) §3.1
Status: delivered by [#288](https://github.com/yoyoCadence/AlphaFactorForge/pull/288)

## What changed

- **`discovery-enumeration-v3`** in TypeScript (`services/discoveryConfig.ts`) and Rust
  (`discovery_core/config.rs`). Each axis value is rounded to at most 15 significant digits
  before the `<= max` check. `axisGrid` / `axis_grid` pick the grid from the run's pinned
  version; `axisValues` / `axis_values` still give the v1 and v2 grid.
- **When it is pinned.** `enumerationVersionForAxes` pins v3 only when it changes a grid, so
  integer sweeps, runs without axes, campaigns and agent evaluations are byte-identical.
- **The panel's candidate count** and the mock client use the same grid as the run.
- **The storage guard's message** now also suggests v3 to a caller that pins v1 or v2.

## Effect

`slPct 0.5..2 step 0.1` and `1..2 step 0.05` could not start. They now start, survive a pause,
a restart and a resume, and complete. `0..1.9 step 0.1` now tests 1.9; it stopped at 1.8.

## Behaviour to know about

- The same fractional sweep run again gets new candidate identities where a value changed
  (`0.3` instead of `0.30000000000000004`), so it does not deduplicate against older results.
  Older runs keep their pinned version and are unchanged.
- A sweep whose skipped maximum was its 65th value, such as `0.1..25.7 step 0.4`, used to run
  64 values. It is now refused by the 64-value limit.
- A bound typed with more than 15 significant digits keeps the old version.

## For the P13c owner

P13c accepts only the v1 and v2 enumeration pins, so it refuses v3 runs. When you add v3,
please check the pin before `scratch_preflight` (`source_rows/selection.rs`): that estimate
uses `axis_values`, the old grid, which can be one value short per axis. Your files were not
changed.

## Verification

- 1276 Rust tests pass (1 ignored); 1268 TypeScript tests pass; typecheck and build pass.
- `e2e/discovery-runner.spec.ts` passes locally (7). The other E2E files are left to CI.
- 21 mutants (12 TypeScript, 9 Rust) are caught. Five were missed at first; the missing
  direct tests were added and one fixture case that was equal under both versions replaced.
- Every existing case of the shared parity fixture is unchanged; only new cases were added.
- Clippy reports nothing in the changed files; the headless service builds.

## Next

TEST-NO-LOOKAHEAD-001: a property test that no signal reads a future bar, in both languages.

## Resolution (added when acted on)

- 2026-12-22: merged as [#288](https://github.com/yoyoCadence/AlphaFactorForge/pull/288) (head `f485516`, merge `7ac02fd`, workflow
  50953665520, seven exact-head jobs all successful, no Codex findings).
  NUMERIC-SWEEP-001 is complete in this session's scope; P13c support for v3 stays with its owner.

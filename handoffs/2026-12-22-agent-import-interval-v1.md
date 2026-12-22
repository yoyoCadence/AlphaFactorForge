# Handoff: agents cannot mislabel a dataset's interval (AGENT-IMPORT-INTERVAL-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2bef9f5`
Status: delivered by #300

## What changed

`dataset.import` refuses, as `Validation` and before any write:

- an `interval` other than 1m, 3m, 5m, 15m, 1h, 4h or 1d;
- one that is not the most common distance between the bars. Gaps are allowed.

The message names the real distance, so the agent can correct the call. The catalog, `docs/agent-api.md`
and the MCP tool list the allowed values.

## Why

The interval sets how CAGR, Sharpe, Sortino and Calmar are annualised, and an unknown one counts as days.
An agent that filed daily bars under `1h` got wrong evidence without a warning. The desktop import has
the same check since #297. The repository's own agent tests imported daily bars as `1h`.

## Where things are

`check_interval` in `src-tauri/src/runtime/agent_cli.rs`. It applies the rule of
`src/services/candleSpacing.ts` with the interval table of `discovery_core/market_foundation.rs`.

## Decisions

- The agent states the interval and is refused when it is wrong. Correcting it silently would hide that
  the agent misunderstood its data.
- A single bar passes, because nothing contradicts its label. It cannot be evaluated anyway.
- `command-catalog-v1` keeps its version: no field changed, only accepted values.

## Remaining

- Datasets imported earlier with a wrong label stay as they are, and evaluations on them are not
  refused, because replaying a request must return its first outcome. The desktop warns about such a
  dataset when it is selected.

## Verification

- All Rust tests pass (1,285), with one new unit test and four new refusal cases through the real call
  host. The headless service builds.

## Resolution (added when acted on)

Delivered by [#300](https://github.com/yoyoCadence/AlphaFactorForge/pull/300): head `df4ad140397fb131a1c868d13e8172ae1a8743be`, merge `4c3754e7998ec84189238fd73704ea20c8aff786`, workflow 51051267578.
All seven jobs passed on that head; the Codex review had no findings.

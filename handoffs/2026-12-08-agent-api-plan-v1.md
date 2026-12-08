# Handoff: Agent API plan (AGENT-API-0)

Date: 2026-12-08
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
PR: none yet (docs-only plan; a PR is opened only when the maintainer asks)
Status: awaiting maintainer decisions Q1–Q6 before any implementation

## Summary

The maintainer asked for every research function to become callable through an API,
so that later agents can read the repository and call functions directly instead of
driving the UI or reading the whole codebase. This handoff records the planning result
(Mode A, AGENTS.md §1): [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md).
It extends the existing P16 (VS Code MCP adapter) phase rather than creating a parallel
architecture.

## Required Action / Decision

The maintainer answers the six questions in plan §6:

1. Q1: may AGENT-API-1/2 go ahead of the in-progress P13c-4b-2c-5b work? (AGENTS.md §8 forbids silent reordering.)
2. Q2: hide the `full` segment and Test-range candles from agents (boundary rules B1/B2)?
3. Q3: may agents write (save strategies, import data, start evaluations/discovery), subject to B5/B6?
4. Q4: does every agent evaluation count as a trial in the data-mining evidence (B4)?
5. Q5: CLI adapter first, MCP second?
6. Q6: keep the control endpoint service-only (no endpoint from desktop-embedded mode)?

After the answers, AGENT-API-1 (command catalog + `call` CLI + generated `docs/agent-api.md`)
is the first implementation slice.

## Review Notes

Facts the plan relies on, verified against `main` @ `b446a8b`:

- The service dispatcher whitelists exactly 10 commands (`runtime/commands.rs`
  `Command::*`): discovery start/pause/resume/cancel/progress/active, `events.read`,
  `ownership.read`, `campaign.freeze`, `campaign.start`.
- The other ~25 backend capabilities are Tauri-only commands (`main.rs`
  `generate_handler!`), and the interactive backtest, sweep, benchmarks, gate, score
  and validation-bundle assembly run only in the frontend TS worker.
- The Rust `discovery_core` already has parity-tested backtest, signals, DSL validation,
  split, embargo, gate, score, benchmarks and random entry, and the runner's
  per-candidate pipeline (`discovery_runner/execution.rs`) builds a full validation
  record whose plan has no Test entry. An agent evaluation can therefore reuse Rust
  without a second engine.
- Test hiding is a frontend filter (`src/services/resultsExplorer.ts`
  `hideTestSegments`). Rust `get_backtest_results` returns every segment, and the
  `full` segment that the UI keeps visible spans the final 20% Test range.
- TS validation records hold only the Test range definition (`splitPlan.test`) and no
  Test metrics (`src/services/validationRecord.ts` record checks).
- `planValidationSplit` gives Test a count that never decreases as usable bars grow,
  so with embargo 0 the Test range starts earliest. That makes embargo 0 the
  conservative cut for B2 (to be re-checked against Rust `split.rs` with exact/+1
  tests in AGENT-API-2).
- Only the service publishes a control endpoint. While desktop-embedded mode holds
  the lease, an agent cannot connect.
- The service binary does not use `tauri`, but building the package on Linux still
  needs webkit2gtk system libraries (F6).

## Verification

Docs-only change: no build or test suite was run, because no code, schema or fixture
changed. Files changed: `docs/plans/agent-api-plan-v1.md` (new), this handoff (new),
and `tasks.md` (AGENT-API-0 added to In Progress, AGENT-API-1..6 added to Backlog,
a P16 row note).

## Resolution (added when acted on)

<pending>

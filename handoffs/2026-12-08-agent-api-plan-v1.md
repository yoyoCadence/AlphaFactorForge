# Handoff: Agent API plan (AGENT-API-0)

Date: 2026-12-08
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
PR: none yet (docs-only plan; a PR is opened only when the maintainer asks)
Status: resolved 2026-12-08: all decisions recorded (plan r3); AGENT-API-0 Done; implementation AGENT-API-1..7 queued in Next behind P13c-4b-2c-5b-1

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

## Update 2026-12-08: maintainer decisions and plan r2

Decisions (plan §6.1):

| # | Decision |
| --- | --- |
| Q1 | No queue jump. AGENT-API-1..7 are queued in `tasks.md` Next behind P13c-4b-2c-5b-1 and do not preempt In Progress P13c work. |
| Q2 | Delegated to the executor, with "relatively precise and reliable results" as the goal. Decision: hide the `full` segment and Test-range candles (B1/B2), keep agent output at Train/Validation evidence, and leave the one-time Test reveal to P13 (B9). Reason: only a holdout that the search never saw gives an unbiased out-of-sample estimate. |
| Q3 | Agents may write, within B5/B6. |
| Q4 | Every agent evaluation counts as a trial (B4). |
| Q5 | CLI first. |
| Q6 | No control endpoint from desktop-embedded mode. |

The maintainer also said there is no long-running service: agents must take the repository
into their own environment and produce results there. Plan r2 therefore:

- runs the CLI **in-process** against a `--data-dir` workspace, holding the lease only for one
  command, as the existing `fetch` subcommand already does;
- adds a reproducibility record (B8), because agent workspaces are ephemeral (F8);
- makes the GUI-free build a blocking prerequisite (F6), now slice AGENT-API-1.

Spike evidence (scratch copy under the session scratchpad, nothing committed): with `tauri`,
`tauri-build` and `tauri-plugin-single-instance` optional behind a default `desktop` feature,
a `#[cfg(feature = "desktop")]` guard in `build.rs` and `required-features` on the desktop bin,
`cargo build --locked --no-default-features --bin alpha-factor-forge-service` succeeded in 46 s
(cold cache) on this Linux container without webkit2gtk. It compiled 72 crates, none from
`tauri`/`wry`/webkit/gtk, with zero warnings and no `Cargo.lock` change. The resulting binary ran
`run` → `status` → `stop` on a fresh `--data-dir`: it created and migrated the workspace at
epoch 1 and drained cleanly. The default-feature dependency tree still resolves the three Tauri
crates; a full desktop build needs webkit and is left to AGENT-API-1 CI.

Network evidence: this container's proxy refuses `data.binance.vision`, `api.binance.com`,
`www.twse.com.tw` and `api.finmindtrade.com` (CONNECT 403). The repository holds only four days
of Binance hourly bars (P07 fixtures), so agent research data needs decision N1.

New open decisions (plan §6.2): N1, where agent research data comes from (recommended: allow
the market hosts in the agent environment and use `market.fetch`, with dataset-hash pinning).
N2, where agent results are kept (recommended: commit the small B8 reproducibility records and
never the SQLite file).

## Resolution (added when acted on)

2026-12-08, maintainer answers:

- Q1 clarified: AGENT-API waits only for P13c-4b-2c-5b-1. P13c children added later queue
  behind AGENT-API-1..7.
- N1 = (a): allow the market hosts in the agent environment. Required: `data.binance.vision`,
  `api.finmindtrade.com` and `www.twse.com.tw` (TW ETF ingest stops without a dataset when the
  TWSE month quotes cannot be retrieved or reconciled, `market/tw_etf_ingest.rs`). Optional:
  `api.binance.com` (REST for days not yet archived). The network change is proposed only when
  AGENT-API-3 starts, and the maintainer approves it then.
- N2 = (a): agents commit the B8 reproducibility records (never the SQLite file or raw candles)
  to one fixed repository directory and open a PR. The directory, file naming and JSON shape
  are frozen in AGENT-API-5-design.

Facts found while recording N1, now in the plan:

- F9: the Tiingo token reader is Windows-only (`market/tiingo_credentials.rs` returns
  `credential_platform_unsupported` elsewhere), so US ETF data is out of scope for Linux agent
  environments in v1.
- Existing download flows need operator confirmations, for example the TW ETF settings flag
  `corporate_actions_confirmed` and registering a crypto instrument before `fetch`. Agents must
  not make these confirmations themselves; the maintainer provides and commits those settings.
  AGENT-API-3 fixes where they come from and how they are checked.

Board: AGENT-API-0 moved to Done in `tasks.md`; AGENT-API-1..7 sit in Next behind
P13c-4b-2c-5b-1. Next step: AGENT-API-1 (GUI-free build) once P13c-4b-2c-5b-1 is delivered.

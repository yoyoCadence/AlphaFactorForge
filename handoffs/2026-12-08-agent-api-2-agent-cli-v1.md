# Handoff: in-process agent command line (AGENT-API-2)

Date: 2026-12-08
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §2, §4 (AGENT-API-2)
Status: resolved: delivered by #249 (merge `17218eb`) on 2026-12-09

## Summary

Agents can now call research commands without the UI, without a long-running service,
and without reading the source. They build the service binary without GUI packages
(AGENT-API-1) and then:

- `alpha-factor-forge-service commands [--json]` prints the machine-readable catalog
  (`command-catalog-v1`).
- `alpha-factor-forge-service call <command> --data-dir <ws> [--payload <json> | --payload-file <f>] [--request-id <id>]`
  runs one command in-process.

[`docs/agent-api.md`](../docs/agent-api.md) is generated from the catalog, and a test
fails if the two drift apart.

## Scope

New:

- `src-tauri/src/runtime/agent_cli.rs`: the catalog, the B5 agent profile, the
  `call` host and the doc renderer.
- `src-tauri/src/discovery_runner/tests/agent_cli.rs`: in-process end-to-end tests.
- `docs/agent-api.md`: generated.

Changed:

- `runtime/mod.rs`: one module declaration.
- `runtime/service.rs`: the `commands`/`call` parsing, usage text and `run_call`.
- `discovery_runner/tests.rs`: one module declaration.
- `tests/service_smoke.rs`: one real-binary test.

Unchanged: the dispatcher whitelist and all ten existing command behaviours, the
loopback API, the desktop, the frontend and its TypeScript command mirror, schema and
dependencies.

## Decisions taken inside the plan's bounds

- **Catalog.** The 12 entries are the 10 existing `research-command-v1` commands plus
  `commands.list` (needs no workspace) and `system.info`, both handled by the command
  line itself. The dispatcher whitelist stays unchanged, so the loopback API, the
  desktop and the TypeScript mirror are untouched. A test pins that every dispatcher
  command appears exactly once and that its kind matches the dispatcher's ledger rule.
- **Schemas are contract documentation.** The dispatcher already enforces payloads
  (`deny_unknown_fields`, typed run ids), so there is no client-side JSON Schema
  validator and no new dependency. Inputs are closed objects, except the
  discovery/campaign declarations, which name their contract documents.
- **Execution.** `call` owns the workspace exactly as `run` does
  (`open_workspace_with`, host kind `service`), dispatches one envelope through the
  shared `Dispatcher`, then releases.
- **Long-running commands.** `discovery.start`, `discovery.resume` and `campaign.start`
  wait in the foreground. The wait ends only when the status is paused, completed,
  failed or cancelled **and** the run's coordinator has exited
  (`active_coordinator_run_ids`, the same condition the service drain uses). Progress
  goes to stderr, and the final snapshot is returned as `finalRun`.
- **Request ids.** Mutating commands get a random request id unless `--request-id` is
  given. The id is echoed in the output, so a retry replays the first outcome (P03b).
- **B5 agent profile.** A `discovery.start` or `campaign.start` config must resolve, via
  the runner's own `parse_discovery_config`, to exactly `DEFAULT_GATE_CONFIG` and
  `DEFAULT_SCORE_CONFIG`. Only the command line enforces this; the desktop and loopback
  paths keep their behaviour.
- **Exit codes.** 0 ok; 1 refused; 2 workspace owned elsewhere (`NotOwner`, retryable);
  3 schema newer than this build; 64 usage. Stdout is exactly one JSON document on
  every exit, including 2/3/64.
- **Registry location.** The trial registry is the per-user local registry
  `<local data dir>/com.alphafactorforge.trial-ledger`. In release builds,
  `AFF_REGISTRY_DIR` does not redirect workspace binding, so the doc does not promise it.

## Bugs found by the tests before delivery

- **Released before the coordinator exited.** The first version of the foreground wait
  returned on a terminal status alone. The coordinator's final checkpoint and registry
  work were still in flight, and the next call's open failed with "database is locked".
  The fix is the coordinator-exit condition above.
- **B5 bypass through `maxConcurrency`.** The first B5 check parsed with
  `logical_cores = 1.0`, so a config with `maxConcurrency > 1` failed that parse and
  slipped past the check. It now parses with a cores ceiling no machine reaches, since
  `maxConcurrency` is the only cores-dependent rule. A test covers the case, for
  `campaign.start` as well.

## Verification (local, Linux container, rustc 1.97.0)

Test counts:

- **Unit tests (5).** Catalog completeness and kinds, closed schemas, the doc drift
  check, argument parsing and profile pass-through.
- **In-process tests (3).**
  - A real discovery run started through `call` completes in the foreground, and the
    same request id replays the same run.
  - The read commands work, and each call re-owns the workspace (epoch at least 7).
  - Refusals are structured: an unknown command, a non-object payload, a missing run
    (`NotFound` with its request id), and B5 gate/score/`maxConcurrency`-bypass for both
    start commands. None of them creates a run or an event.
  - `commands.list` creates no workspace.
  - A desktop-owned workspace returns `NotOwner` before any dispatch.
- **Real-binary smoke (1).** `commands --json` parses. `call system.info`,
  `ownership.read`, `discovery.cancel` (exit 1 `NotFound`, with the request id echoed)
  and an invalid JSON payload (exit 64) each print one JSON document. With a running
  service the result is exit 2 `NotOwner`, retryable. This passes both with and without
  the `desktop` feature.

Suite results:

- **Default features.** `cargo test --locked` passes **1192, with 1 ignored**: 297 lib,
  892 bin (884 plus the 8 new tests) and 3 service smoke (2 plus the 1 new test).
- **Clippy.** `cargo clippy --locked --all-targets` reports only the same five
  pre-existing warnings.
- **Headless build.** `cargo build --locked --no-default-features --bin alpha-factor-forge-service`
  succeeds, and `cargo test --locked --no-default-features --test service_smoke` passes
  3 of 3.
- **Lockfile and formatting.** `Cargo.lock` is unchanged, and the two new Rust files are
  rustfmt-clean.

## Next

AGENT-API-3 lets data in: `dataset.import`/`list`/`candles`/`splitPlan`, the market read
commands and `market.fetch` for crypto and TW ETF, with boundary rule B2 and the
maintainer-supplied operator settings (N1).

## Resolution (added when acted on)

Delivered by [#249](https://github.com/yoyoCadence/AlphaFactorForge/pull/249):

- head `0c33e71`, base `e37fa15`, normal merge `17218eb` on 2026-12-09, at the expected
  head SHA;
- workflow 48068574249 ran all seven exact-head jobs successfully.

The automated Codex review of the first head (`167cb68`) found two real contract gaps,
both fixed in `0c33e71` with failing-then-passing real-binary smoke coverage, and both
threads were resolved:

- argument-parsing errors printed no JSON on stdout;
- `call commands.list` resolved and created a workspace directory.

The board receipt was recorded by AGENT-API-3a.

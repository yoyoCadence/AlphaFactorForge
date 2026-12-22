# Handoff: agent API examples that run, and a way to find the API (AGENT-API-8)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `8fec136`
Status: delivered by #316

## Why

The purpose of AGENT-API was that an agent reads the repository and can use the functions. Following
`docs/agent-api.md` as a new agent showed that it could not:

- README did not mention the API, and AGENTS.md only a build command.
- The example of `strategy.save` was `"...": "the 25 params-strategy keys"`, and nothing in the document
  listed those keys or said what `rsiOversold` means. The same held for `discovery.start`, `campaign.freeze` and
  three more commands. The only way on was to read the source.

## What changed

- Every example in the catalog is a complete payload. Values that only the caller's workspace knows are marked
  `<…>` and name the command that gives them.
- The strategy, the discovery config and the campaign declaration have full schemas, with the meaning of every
  signal, percent field and fill mode. Each shape is described once; other commands refer to it.
- README and AGENTS.md lead to `docs/agent-api.md`, and that document says how to get candles.

## Where things are

- `src-tauri/src/runtime/agent_examples.rs`: the examples and the schemas.
- `params_strategy_schema` in `discovery_core/config.rs`: made from the validator's own tables.
- `discovery_runner/tests/agent_examples.rs`: runs all 33 examples in one workspace.
  `tests/campaign.rs` runs the campaign ones on a real snapshot.

## Decisions

- The example strategy fills at the next bar's open, and the schema calls `close` optimistic. This does not
  change a default; EXECUTION-TIMING-DECISION-001 is still open.
- Schemas describe and the engine decides. The strategy schema admits exactly what the engine admits. The
  config schema may only be looser, for example about version pins.

## Remaining

- AGENT-API-3b still waits for the maintainer: market data as agent commands. Until then agents use the
  `fetch` subcommand, where the network allows it.
- Test data for a DSL candidate is in `docs/strategy-dsl-contract.md`, not in the catalog.

## Verification

- 988 Rust, 1,681 unit and 157 E2E tests pass
- With the real program and only its `commands --json`: import, save, evaluate and a four-candidate discovery
  worked at the first try. The MCP tool list is 28 KB.
- 13 deliberate faults, each caught.

## Resolution (added when acted on)

Delivered by [#316](https://github.com/yoyoCadence/AlphaFactorForge/pull/316): head `74b69042b9c8321eeb24e4bbd1c934621f483c71`, merge `e2638cd8ee9e7e88471296f15fad94dd0649d15f`, workflow 51169028747.
All jobs passed on that head; the Codex review had no findings.

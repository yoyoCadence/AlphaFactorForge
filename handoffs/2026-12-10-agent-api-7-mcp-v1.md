# Handoff: MCP stdio adapter over the agent catalog (AGENT-API-7, = P16)

Date: 2026-12-10
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/agent-api-mcp-v1.md`](../docs/plans/agent-api-mcp-v1.md) (decisions M1–M13, in this PR)
Status: resolved: delivered by #256 (merge `f0815f9`) on 2026-12-10

## Summary

`alpha-factor-forge-service mcp [--data-dir <ws>]` serves the agent catalog as MCP tools
over stdio: JSON-RPC 2.0, one message per line, with stdout reserved for protocol
messages.

- **No second implementation (M2).** Each tool is one catalog command, and each
  `tools/call` is exactly one `agent_cli::call`: it owns the workspace, dispatches through
  the shared dispatcher and releases the workspace. The boundary rules B1–B8 therefore
  hold unchanged. A desktop can open the workspace between calls, and a held workspace
  gives `NotOwner` (retryable).
- **Tools (M3, M4, M10).** All 32 catalog commands are exposed.
  - Names replace `.` with `_`, because Claude API tool names cannot contain dots.
  - `requestId` commands take an optional `requestId` argument, mirroring
    `--request-id`. It is added even to the named-contract schema of
    `discovery_start`. The first test run caught that the adapter had not added it
    there.
  - `annotations`: `readOnlyHint`, `idempotentHint`, `destructiveHint: false`,
    `openWorldHint: false`.
- **Number tokens survive JSON-RPC (M5).** `params.arguments` is read as `RawValue`, and
  the payload text is reassembled from each member's original JSON text, so AGENT-API-4's
  rounding fix also holds through MCP. Tests and a mutant pin this.
- **Results (M6).**
  - The text content is the same JSON document `call` prints.
  - A refused command is `isError: true` with that document.
  - `structuredContent` carries the document under protocol `2025-06-18`.
  - No `outputSchema` is declared.
- **Protocol (M7, M8).**
  - Methods: `initialize` (negotiates `2025-06-18`, `2025-03-26`, `2024-11-05`, else
    the newest), `notifications/initialized` (no reply), `ping`, `tools/list` and
    `tools/call`.
  - JSON-RPC errors are used only at the protocol level: `-32700`, `-32600` (including
    batches and `jsonrpc` ≠ 2.0), `-32601`, and `-32602` (unknown tool or malformed
    params).
  - `serverInfo.name` is `alpha-factor-forge`; the suggested client name is
    `alphafactorforge`, never `memory`.
- **No file paths (M11).** `evaluation_run` returns its record, and the agent writes it.
  Progress goes to stderr (M12). No `.mcp.json` is committed (M13);
  `docs/agent-api.md` has a new MCP section with a configuration example.

## Verification (local, Linux container, rustc 1.97.0)

### Unit tests (`runtime/mcp.rs`, 3)

- One valid, unique tool per catalog command:
  - names match `^[a-zA-Z0-9_-]{1,64}$` and map back to their commands;
  - annotations match each command;
  - `requestId` is present exactly for `requestId` commands, and no catalog input uses
    that key.
- Arguments keep every member's token, the request id is lifted, and malformed
  arguments are refused.
- JSON-RPC behaviour:
  - version negotiation, including an unknown version;
  - no reply to notifications, and `ping`;
  - the eight protocol error cases;
  - `tools/list` length;
  - a catalog tool works with no workspace;
  - `structuredContent` is present under `2025-06-18` and absent under `2024-11-05`.

### In-process flow (`discovery_runner/tests/agent_mcp.rs`)

Over a real workspace, the test calls `system_info`, `dataset_import`, `strategy_save`,
`evaluation_run`, `research_attempt_list` and `report_build`, and checks:

- `strategy_save` with `0.0036944444444444438` gives the desktop identity of the
  caller's own text;
- repeating `evaluation_run` with the same `requestId` replays the same run;
- refusals (a B5 key, a B1 segment) come back as `isError` results;
- while another owner holds the workspace, calls get `NotOwner` (retryable), and they
  work again after release.

### Other checks

- **Real-binary smoke.** `mcp --data-dir` gets six stdin lines: one response per request
  and none for the notification. Every stdout line is JSON-RPC and no tool name contains
  a dot. The cases cover a tool result, an `isError` result and `-32601`. Closing stdin
  exits the server with 0, and the workspace is free afterwards. Headless, 5/5.
- **Argument parsing.** `mcp`, `mcp --data-dir ws`, `--data-dir=ws`, and three refusals.
- **Mutants: 6 of 6 caught**, each compiled, and the file was restored. They:
  - re-serialized the arguments, losing the tokens;
  - kept dots in tool names;
  - did not lift `requestId`;
  - always set `isError` to false;
  - answered notifications;
  - skipped version negotiation.
- **Suite results.**
  - `cargo test` passes **1218, with 1 ignored** (297 lib, 916 bin, 5 smoke).
  - Clippy shows only the five pre-existing warnings.
  - The headless `--locked --no-default-features` build passes.
  - The new and changed agent files print no rustfmt diff. `service.rs` was already not
    rustfmt-formatted on `main`, and its additions follow the file's existing style.
  - `Cargo.toml`, `Cargo.lock` and the frozen sources are unchanged.

## Review finding fixed before merge (automated Codex review of `b3aaf1d`)

The first version marked every `requestId` tool `idempotentHint: true`. MCP defines that
hint as "repeating identical arguments has no further effect". `requestId` is optional,
so identical arguments without it start another run and register another trial. A client
that auto-retries on the hint would therefore inflate the per-dataset trial count (B4).

The fix, in `aad8d85`:

- only read commands and content-idempotent writes (`dataset_import`, `strategy_save`)
  claim the hint; `requestId` commands do not;
- a unit assertion pins the rule, and the previous expression fails it;
- design M10 is amended.

## Residual risks

- **Not yet tried with a live MCP client.** Acceptance in the plan is "Claude Code/Codex
  complete the §5 flow over MCP". The protocol is covered by the in-process flow and the
  real-binary smoke, but a session with an actual client has not been run from this
  container. The first maintainer session that adds the `.mcp.json` example is that
  check.
- **Silent long calls.** No `notifications/progress` is sent (M12), so a long
  `evaluation_run` looks silent to a client that does not show stderr.
- **Market data is still missing.** AGENT-API-3b (market reads and fetch) remains
  blocked on the maintainer's N1 inputs, so MCP agents can only use imported datasets
  for now.

## Next

The AGENT-API plan's slices are complete except AGENT-API-3b, which is blocked. Per Q1
the next board item is P13c-4b-2c-5b-design-2, which was queued behind AGENT-API.

## Resolution (added when acted on)

Delivered by [#256](https://github.com/yoyoCadence/AlphaFactorForge/pull/256):

- head `6872bcf`, normal merge `f0815f9` on 2026-12-10, at the expected head SHA;
- workflow 48529265720 ran all seven exact-head jobs successfully.

The automated Codex review of the opening head `b3aaf1d` had one finding
(`idempotentHint` on `requestId` tools). It was fixed in `aad8d85` with a pinned unit
assertion, as described above, and the thread was resolved. Codex did not re-review the
later head.

**Still open:** the plan's acceptance criterion ("Claude Code/Codex complete the §5 flow
over MCP") needs one live client session. That is the maintainer's first use of the
documented `.mcp.json`.

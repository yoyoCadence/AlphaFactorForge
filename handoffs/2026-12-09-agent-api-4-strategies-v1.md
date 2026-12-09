# Handoff: agent strategy commands with the B6 boundary (AGENT-API-4)

Date: 2026-12-09
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §2.4 (B6), §3, §4 (AGENT-API-4)
Status: locally verified; delivery PR records CI and merge

## Summary

Agents can check strategies with the engine's own rules and keep their candidates in the
strategy library, without being able to create anything a person must review differently
or to touch a person's rows:

- **`strategy.validate`** accepts a params strategy or a DSL candidate envelope and returns
  `{valid, mode, errors, strategyHash}`. A failed check is still a normal result, so an
  agent can iterate. For params it also returns the identity the library would assign.
- **`strategy.save`** stores a params strategy only (B6).
  - The row is saved with `source` `ai`, `lifecycle` `candidate` and no parent.
  - The definition document is the desktop's own `manual-strategy-definition-v1` with the
    `json-f64-roundtrip-v1` markers, and its strategy-v2 hash comes from the existing
    identity function. `insert_verified_strategy` still re-verifies it.
  - The command is idempotent by content: an identical existing strategy is returned with
    `created: false` and is **never renamed or relabelled**.
- **`strategy.list` / `strategy.get`** return the library rows; `get` includes the
  verified definition.

## Scope decisions inside the plan's bounds

- **One set of admission rules.** Validation reuses the discovery parser's rules through
  two additive public wrappers in `discovery_core/config.rs`
  (`validate_params_strategy`, `validate_dsl_strategy`). The engine that later runs a
  strategy is the one that admits it; nothing is re-implemented.
- **Identity without touching `identity.rs`.** The first draft removed the `#[cfg(test)]`
  from `identity::strategy_hash_from_definition_json`. The full suite then failed two
  existing controls (`frozen_provenance_source_and_registry_pins`,
  `frozen_snapshot_source_and_registry_pins`). `src/identity.rs` is one of eight original
  source files whose LF SHA-256 the market conformance fixtures freeze, and those fixtures
  are immutable. The change was reverted, and `identity.rs` is byte-identical to `main`.
  The agent path now composes the same identity from `identity`'s public pieces: the
  definition parser, `canonical_bytes` and `STRATEGY_HASH_VERSION`. The versioned digest
  `sha256(version ‖ 0x00 ‖ encoded)` is mirrored in a few lines. Three things keep it safe:
  - a parity test compares it with the frozen original over numeric edge values;
  - `insert_verified_strategy` re-verifies every save with the original, so a divergence
    could only refuse a save, never store a wrong identity;
  - the source pins pass.
- **Never relabel an existing row.** The repository's `insert_strategy` upsert overwrites
  `name` and `source` on a hash conflict. If an agent went through it, it would rename and
  relabel a person's identical strategy as `ai`. The agent path therefore looks up the hash
  first and returns the existing row unchanged. A test and a behavioural mutant pin this.
- **No DSL library saves.** The desktop has no library-save path for DSL strategies yet;
  DSL candidates are used inline in discovery v2 configs. Creating that path would be a new
  design, so `strategy.save` refuses DSL (B6). `strategy.validate` still checks DSL
  envelopes for use in configs.

## Verification (local, Linux container, rustc 1.97.0)

- **New tests.**
  - In-process, two tests:
    - validation of params, DSL, an invalid parameter and the refused `code` mode;
    - save, then re-save under another name, which returns the same id with the name
      unchanged;
    - `get` and `list`;
    - five B6/validation refusals with no writes, and `NotFound`;
    - a person's identical `manual` strategy stays unchanged when an agent saves the same
      content.
  - Catalog unit test: B6 tags and `strategy.save` content idempotency.
- **Parity unit test.** The mirrored strategy identity equals the frozen original for four
  fee/slippage edge cases, and a missing `slipPct` is refused.
- **Mutant.** Dropping the existing-row guard fails both strategy tests. The file was
  restored byte-for-byte.
- **Suite results**, from a fresh run after the revert, on base #250 `c83b367`:
  - **Default features.** `cargo test --locked` passes **1199, with 1 ignored**: 297 lib,
    899 bin and 3 smoke. Both source-pin controls are included.
  - **Clippy.** Only the five pre-existing warnings.
  - **Headless.** The build and smoke pass 3 of 3.
  - **Untouched files.** `Cargo.lock` and `identity.rs` are unchanged, and the new code is
    rustfmt-clean.

## Next

AGENT-API-5-design freezes the `evaluation.run` contract: trial accounting unit,
single-candidate runner reuse, and the B8 reproducibility record with its N2 directory.
This is a contract only, with no code. AGENT-API-3b stays blocked on the maintainer's N1
inputs.

## Resolution (added when acted on)

<pending>

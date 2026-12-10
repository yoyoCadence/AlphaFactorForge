# Handoff: agent `report.build` and correctly rounded stored-document reads (AGENT-API-6b)

Date: 2026-12-10
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §3 (`report.build`: report JSON/CSV text without writing files, B1, B8), §4 (AGENT-API-6)
Status: resolved: delivered by #255 (merge `ef323f5`) on 2026-12-10

## Summary

`report.build {attemptId, segment, format?}` returns one segment's report of a completed
attempt as text. The command line writes no file; the catalog now has 32 commands.

- **Source.** The attempt's immutable result artifact, checked with the 6a allowlists
  (B1/B7). Summaries in `backtest_summary` are not used, because they are a "latest"
  projection that a later run overwrites, so a report built from them would not be
  reproducible.
- **`segment`** is `train` or `validation`. `test` and `full` are refused with a B1
  message.
- **`format: "json"`** (the default) returns `agent-report-v1`. It mirrors the desktop
  report (`src/services/reportExport.ts`, schema 2):
  - `metrics` and `metricsNonFinite` come from the segment's encoded metrics in the
    embedded validation record;
  - `tradeCount` and `trades` are camelCase, the same fields as `result.get`;
  - the strategy `hash` and `definition`;
  - the dataset `hash`, `exchange`, `symbol` and `interval`;
  - `range`: start and end in milliseconds and ISO form;
  - `assessment`: the candidate's `gatePassed` and `score`.
- **`format: "csv"`** uses the desktop trades CSV columns without `bars`, plus `reason`.
  The reason for each change:
  - The stored trades (`TradeRow`) carry no `bars`, so the column is dropped rather
    than invented.
  - The exit reason is useful evidence, so it is added.

  The ISO columns equal `Date.prototype.toISOString`, and cells are quoted exactly like
  the desktop's `csvCell`. Numbers use their JSON form.
- **B8.** There is no export time, id, run id or path, so the same evaluation gives
  byte-identical report text in any workspace. Both formats use LF line endings and end
  with a newline.

## Correctly rounded reads of stored documents

The first report test compared the report's trades with `result.get`, which reads
SQLite `REAL`s exactly, and failed in the last digit of several floats. The root cause
is the issue the AGENT-API-4 review found: `serde_json`'s default float parse is not
always correctly rounded. The agent command line had been reading:

- result artifacts;
- the `validation_records.record_json` document, which feeds `validation.get` and the
  `evaluation.run` outcome.

with that parser, so a returned number could be an ulp away from the stored one.

**The fix:**

- A new additive public wrapper, `identity::manual_definition::parse_json_rounded`, exposes
  the repository's existing correctly rounded reader (the reader the
  `json-f64-roundtrip-v1` policy uses, without the definition markers). It is a read
  path only; no stored IO changes. That file is not one of the hash-pinned sources.
- `agent_cli::parse_stored_json` routes every stored-document read through it.
- serde_json's `float_roundtrip` feature was rejected. It would change the legacy
  `serde-json-default-v1` definition reading, whose identities are pinned.

**Consequences:**

- The AGENT-API-5 residual risk on digest numbers is closed. `evaluation.run` outcome
  values now equal the stored values exactly, so `outcomeDigest` is defined over exact
  numbers.
- No record had been committed under `research-runs/agent/` yet, so no committed digest
  changes meaning.
- A premise test pins the reason: the default parse of `0.0036944444444444438` is an ulp
  off.

## Verification (local, Linux container, rustc 1.97.0, base #254 `f78b240`)

- **In-process test.** `reports_are_train_or_validation_text_identical_across_workspaces`
  covers:
  - two workspaces with different serials give byte-identical JSON and CSV for both
    segments, and the output is deterministic;
  - the JSON report's metrics equal the evaluation outcome, its trades equal
    `result.get`, and its range and ISO fields match;
  - the report has no `id`/`datasetId`/`strategyId`/`runId`/`attemptKey`/`exportedAt`,
    `test` or `full` keys;
  - the CSV has the fixed header, one row per trade, and checked cells;
  - six refusals: `test` and `full` (B1 message), a missing segment, an unknown format,
    an unknown key such as `path`, and `NotFound`;
  - `json` is the default format.
- **Extended allowlist test.** `report.build` refuses the attempt whose artifact carries
  a `test` segment (B1), an attempt with no result document, and an attempt whose
  outcome carries `testMetrics`.
- **Unit tests.**
  - The rounded reader, with the asserted premise; integers stay integers and duplicate
    keys are refused.
  - ISO and CSV cells match the desktop formatters, including the epoch, milliseconds,
  a negative value and a leap day.
  - The catalog pins B1, B7 and B8 tag lists.
- **Real-binary smoke.** A validation CSV with the fixed header comes through the binary,
  and `segment: "test"` exits 1 with `Validation`.
  - The `--record-out` check now compares the file through the same reader and checks the
    byte format (pretty JSON, LF, trailing newline). Before, it re-serialized a
    default-parsed value, which can move an ulp.
- **Mutants: 6 of 6 caught.** Each compiled, and the file was restored. They:
  - accepted any segment;
  - added an export time;
  - took trades always from validation;
  - used the default float parse;
  - skipped the artifact allowlist;
  - skipped the outcome allowlist.
- **Suite results.**
  - `cargo test` passes **1213, with 1 ignored** (297 lib, 912 bin, 4 smoke).
  - Clippy shows only the five pre-existing warnings.
  - The headless `--locked --no-default-features` build passes.
  - The changed Rust files print no rustfmt diff (checked by counting `Diff in` lines,
    not by the exit code).
  - `Cargo.toml`, `Cargo.lock`, `identity.rs`, `research/mod.rs`,
    `research/artifacts.rs`, the migrations and `market/` are unchanged.

## Residual risks

- **Number tokens versus the desktop.** The report CSV writes numbers in serde_json/ryu
  form (`100.0`, `1e-7`), which is not JavaScript's `String(number)` (`100`, `1e-7`). It
  is deterministic and exact, but not byte-identical to a desktop CSV of the same trades.
  The agent report is its own format (`agent-report-v1`), so that was never a
  requirement.
- **Payload numbers outside strategies** (integers such as ids, limits and seeds) still
  use the default parser. Integers parse exactly, so this is safe.

## Next

AGENT-API-7 (= P16): an MCP stdio adapter generated from the catalog. AGENT-API-3b
stays blocked on the maintainer's N1 inputs.

## Resolution (added when acted on)

Delivered by [#255](https://github.com/yoyoCadence/AlphaFactorForge/pull/255):

- head `653697a`, normal merge `ef323f5` on 2026-12-10, at the expected head SHA;
- workflow 48486965404 ran all seven exact-head jobs successfully.

The automated Codex review could not run because the reviewer's usage limit was reached,
so the PR had **no automated review**. That is not the same as a clean review. Its
verification rests on the local evidence above: the suite, the six mutants, and the
regression test with its asserted premise. AGENT-API-7 records this receipt on the
board ([handoff](2026-12-10-agent-api-7-mcp-v1.md)).

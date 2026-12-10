# Handoff: agent research-history, result-detail and campaign reads (AGENT-API-6a)

Date: 2026-12-10
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §3 (slice-6 rows plus slice 5's `result.get`), §4 (AGENT-API-6)
Status: resolved: delivered by #254 (merge `f78b240`) on 2026-12-10

## Summary

AGENT-API-6 is split. **6a** (this slice) is the read-only commands. **6b** is
`report.build`, whose output shape is a separate decision. The catalog now has 31
commands. Seven read commands are added, all in the `host` scope:

- **`research.attempt.list`** takes `{discoveryRunId?, strategyId?, datasetId?,
  hypothesisId?, limit ≤ 500}`. It returns attempt rows (one per candidate a run
  evaluated), newest first, with their outcome summary.
- **`research.attempt.get`** takes `{attemptId}`. It returns the attempt, its hypothesis
  and the immutable result document (`candidate-result-v1/v2`), which holds the
  Train/Validation summaries, trades, the embedded validation-record row and any
  walk-forward evidence.
  - A missing or altered artifact file is reported in `resultError`, as the desktop does.
  - A document outside the allowlist is refused.
- **`research.hypothesis.list`** takes `{limit ≤ 500}`.
- **`result.get`** takes `{summaryId}`. It returns one summary, projected exactly like
  `result.list`, with its trades. A `test` or `full` summary is refused with a B1
  message. This row is in the plan's slice-5 catalog, but the frozen evaluation contract
  did not include it, so it is delivered here.
- **`campaign.list`**, **`campaign.preview {declaration}`** and
  **`campaign.admission {runId}`**. The preview is the desktop's logic, built from the
  same shared pieces (`freeze_campaign`, then `resolve_campaign_instrument` per declared
  instrument), because `commands/campaign_commands.rs` is desktop-only. It stores
  nothing. `campaign.admission` returns `null` for a run that is not campaign-bound.

## B1/B7: fail-closed allowlists (refuse whole, never filter)

These are the facts that make the reads safe. Each was checked against the writer:

- **Attempt outcomes.** Only `history.rs` and `db/discovery.rs` write `outcome_json`, and
  they use only `recordId`, `trainSummaryId`, `validationSummaryId`, `gatePassed`,
  `score` (completed), `error` (failed) and `reason` (skipped). Any other key refuses
  `research.attempt.list`/`get` and names the attempt.
- **Result artifacts.**
  - `store_candidate_artifact` writes exactly eleven top-level keys.
  - `train` and `validation` hold only `summary` and `trades`.
  - The runner never builds a Test backtest.
  - Walk-forward folds stay inside the outer Train range
    ([walk-forward contract](../docs/research-walk-forward-v1.md)).
  - Anything else refuses the read.
- **The embedded record** is the stored `validation_records` row: snake_case columns, with
  the document as `record_json` text. Its nine columns are closed, and the parsed
  document must pass the E7 allowlist (B7).
  - The first test run caught a wrong assumption of mine: I had expected the bare
    document there. The fail-closed check refused the real artifact and named
    `created_at`.
  - The row's `id` is `null` inside the artifact, because the artifact is written before
    the record row exists. The B7 message therefore names the attempt.

## Verification (local, Linux container, rustc 1.97.0, base #253 `4b948d4`)

### New in-process tests (`discovery_runner/tests/agent_research.rs`, 3)

- **History and result detail of an agent evaluation.**
  - One attempt per run; each filter is checked.
  - `get` returns the hypothesis and a `candidate-result-v1` whose embedded
    `record_json` equals `validation.get`'s record.
  - `result.get` for both segments: the trade count equals `metrics.tradeCount` and the
    trades the artifact holds; `result.get` agrees with every `result.list` row.
  - Test and full summaries inserted with SQL are refused (B1).
  - `NotFound`, plus six malformed payloads.
- **Rows outside the allowlist are refused whole.**
  - The real document passes, while five injected keys fail: top level, inside a
    segment, and inside the embedded row. An inner `record_json` carrying `testMetrics`
    fails too (B7).
  - End to end, two rows are inserted: a stored artifact carrying a `test` segment (written
    through the real `ArtifactStore`), and an attempt whose outcome carries
    `testMetrics`. Both are refused by `get`, and the unfiltered `list` is refused.
  - The filtered list still works, and the reads changed nothing.
- **Campaign reads.**
  - The fixture preview gives the frozen id, and every instrument is unresolved with a
    snapshot error; it stores nothing.
  - Invalid declarations are refused.
  - After `campaign.freeze` the campaign is listed as valid with no runs.
  - Admission is `null` for an agent evaluation run and for an unknown run.

### Other checks

- **Catalog unit test.** It now pins the B1 and B7 tag lists, and that every `research.*`
  and `result.*` command is read-only.
- **Real-binary smoke** (`the_agent_command_line_evaluates_a_strategy_and_writes_its_record`):
  after the evaluation, `research.attempt.list` and `research.attempt.get` run through the
  binary and return the `candidate-result-v1` document with no `resultError`. Headless,
  4/4.
- **Mutants: 6 of 6 caught**, and the file was restored. They removed:
  - the `result.get` segment check;
  - the attempt outcome check;
  - the artifact top-level check;
  - the segment-key check;
  - the embedded `record_json` check;
  - the artifact read (made to always fail).

  A first, non-compiling form of the last mutant was rewritten so that it compiles before
  it was counted.
- **Suite results.**
  - `cargo test` passes **1210, with 1 ignored** (297 lib, 909 bin, 4 smoke).
  - Clippy shows only the five pre-existing warnings.
  - The headless `--locked --no-default-features` build passes.
  - `Cargo.lock`, `identity.rs`, `research/mod.rs`, `research/artifacts.rs`, the
    migrations and `market/` are unchanged.
- **Formatting.** `runtime/agent_cli.rs`, `agent_evaluation.rs` and `agent_research.rs`
  were reformatted with rustfmt and now print no diff. The earlier "rustfmt-clean" claim
  in the AGENT-API-5 handoff was wrong: stdin `--check` exits 0 even with a diff. The
  correction is recorded in that handoff's Resolution. CI does not run rustfmt.

## Residual risks

- **No agent path to market data.** `campaign.preview` and `campaign.admission` are only
  useful once a workspace has market snapshots. Agents get those through AGENT-API-3b,
  which is still blocked on the maintainer's N1 inputs.
- **Exposed artifact path.** `research.attempt.list` exposes the artifact's relative path
  inside the workspace (`resultArtifact.reference.relativePath`), as the desktop row does.
  It is an output, never an input, so the "no file paths inside the API" rule for inputs
  holds.

## Next

AGENT-API-6b: `report.build` (report JSON/CSV text, no file writes, B1 and B8). Its output
shape is decided in that slice. After that comes AGENT-API-7 (MCP stdio adapter).

## Resolution (added when acted on)

Delivered by [#254](https://github.com/yoyoCadence/AlphaFactorForge/pull/254):

- head `440dea8`, normal merge `f78b240` on 2026-12-10, at the expected head SHA;
- workflow 48483230947 ran all seven exact-head jobs successfully;
- the automated Codex review of `440dea8` completed with no findings.

AGENT-API-6b records this receipt on the board
([handoff](2026-12-10-agent-api-6b-report-v1.md)). That slice also moves every stored-JSON
read in the agent command line, including `research.attempt.get`, to correctly rounded
parsing.

# Handoff: agent evaluation and result queries (AGENT-API-5)

Date: 2026-12-10
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Contract: [`docs/plans/agent-api-evaluation-v1.md`](../docs/plans/agent-api-evaluation-v1.md) (`agent-evaluation-v1`, delivered by #252)
Status: resolved: delivered by #253 (merge `4b948d4`) on 2026-12-10

## Summary

An agent can now evaluate a strategy with one command and receive Train/Validation
evidence, the trial count and a reproducibility record. Four catalog commands were added
(the catalog now lists 24):

- **`evaluation.run`** (long-running, idempotent by `requestId`) takes
  `{strategyId, datasetId, rootSeed?, holdingAllowanceBars?}`.
  1. The command line loads the library params strategy, removes the definition markers,
     builds the contract §2.2 `discovery-config-v1` and checks it with the runner's own
     `parse_discovery_config`.
  2. It starts the config through the dispatcher's existing `discovery.start`, with no new
     runner or execution path, and waits in the foreground.
  3. The outcome is read from **this run's** research attempt: the attempt's
     `outcome.recordId` points to the validation record, which is checked to belong to
     the same run, strategy and dataset.
  4. The result follows contract §2.3: `runId`, `status`, `dataset`, `sourceStrategy`,
     `evaluatedStrategy`, `outcome`, `trials {datasetTrialCount, eventIds}` and `record`.
- **`validation.list`** returns record rows without documents. **`validation.get`** returns
  one record, refused whole if any top-level document key is outside the E7 allowlist
  (B7).
- **`result.list`** returns `train`/`validation` summaries only; `test` and `full` are
  filtered in the SQL query (B1).
- **`--record-out <file>`** (only with `evaluation.run`) writes `result.record` as pretty
  JSON, with LF line endings and a trailing newline, creating parent directories. It is a
  client-side write; no command accepts a path.

Supporting changes, both additive:

- `TrialLedger::effective_dataset_trials(dataset_hash)` counts effective events by
  `json_extract(payload_json, '$.datasetHash')` across the bound registry.
- `DiscoveryRunner::trial_ledger()` is a read-only accessor.
- The catalog's `idempotency` now reports `requestId` for every long-running command,
  because the host-built `evaluation.run` is still a dispatcher request.

## Decisions within the contract's bounds

- **The run's own record only.** The outcome is never "the latest record for this strategy
  and dataset". A mutant that reads the latest record fails the replay-after-second-seed
  assertion.
- **The input is a closed object.** Any key other than the four inputs is refused with a
  B5 message before anything is written. A non-params library row (for example a
  person's `code` strategy) is refused with a B6 message.
- **`evaluatedStrategy` is always present.** It comes from the run's attempt, so it is
  present whatever the status. `outcome` and `record` are `null` unless the status is
  `completed`, per §2.3.
- **Edge cases of `--record-out`, which the contract leaves open:**
  - With no record (run not completed), the file is not written, stderr says why, and the
    exit code follows the document.
  - If the write fails, stdout carries a `Validation` error with the `requestId`, so a
    replay can rewrite the file, and the exit code is 1.
  - With any other command, the flag is a usage error (exit 64, JSON document).
- **`result.list` shape.** Each summary has `summaryId`, ids, segment, times, a `metrics`
  object (16 values), `gatePassed`, `score` and `createdAt`. Score breakdowns and
  benchmark documents are read through `validation.get`.
- **Page sizes.** `validation.list` and `result.list` default to 50 rows, with a maximum
  of 200.
- **Record path helper.** `agent_cli::evaluation_record_path` derives the N2 path
  `research-runs/agent/<12 hex>/<12 hex>-<seed>.json` for tests and documentation. It is
  not part of the command output, since the contract fixes the output fields.

## Verification (local, Linux container, rustc 1.97.0, base #252 `b6fe487`)

### New in-process tests (`discovery_runner/tests/agent_evaluation.rs`, 6)

- **The run's own outcome, end to end.** An agent dataset and an agent strategy produce a
  completed evaluation.
  - The outcome equals the record that the run's attempt links to, field by field, and
    D3 holds.
  - No `test`/`full` keys appear in the result.
  - The trial count is 1, with one `trial-event-v1` id.
  - Every field of the record is checked (§3 inputs; the config has no `dataset.id`; the
    digest is recomputed independently), as is its path.
  - An immediate replay returns an identical result.
  - A second seed gives a new run and record, and a count of 2.
  - Replaying the first request id returns the first run's own outcome and digest. The
    count is still 2, so the replay adds no trial.
  - The same id with other inputs gives `DuplicateRequest` and no new run.
  - A second dataset starts its own count at 1.
  - `validation.list` filters and ordering are checked.
- **Determinism across workspaces.** Two workspaces with different serials (an extra
  dataset first) give identical `inputs`, `outcome`, `outcomeDigest`, `engine` and
  byte-identical record files.
- **Refusals write nothing.** The following are refused:
  - eleven frozen-profile keys (B5 message);
  - eight malformed values, a missing `datasetId` and two `NotFound` cases;
  - a person's `code` strategy (B6 message).

  Afterwards there are zero runs, attempts and validation records, and the registry
  holds 0 trials for the dataset and no events for the workspace.
- **B1/B7 negative cases built with SQL.**
  - `test` and `full` summary rows are inserted, and `result.list` still returns only
    train and validation, under three filters.
  - A record document with `testMetrics` is refused whole (the message names the key and
    B7), while the clean record stays readable.
  - A missing record gives `NotFound`.
  - Five malformed query payloads are refused.
- **Allowlist unit test.** The allowlist has exactly 15 unique keys, accepts the runner's
  full key set, and refuses five extra keys and a non-object.
- **Seed formula pinned.** An independent byte-level computation pins the §2.1 seed
  formula.

### Updated unit tests

- The catalog's long-running list now includes `evaluation.run`.
- B1, B5 and B6 tag lists.
- `evaluation.run` idempotency is `requestId`.
- `--record-out` argument parsing, including the refusal for other commands.
- `docs/agent-api.md` was regenerated; the drift test passes.

### Real-binary smoke (`tests/service_smoke.rs`, now 4/4, headless)

- Import from a payload file, `strategy.save`, then `evaluation.run --record-out` into a
  nested directory. The file equals the pretty `result.record` plus a newline, byte for
  byte.
- A replay rewrites the same bytes.
- `result.list` returns only train and validation; `validation.get` matches the outcome.
- `--record-out` on another command exits 64 with a JSON document.

### Mutants: 11 of 11 caught, files restored byte-for-byte

| # | Mutation | Caught by |
| --- | --- | --- |
| M1 | Read the latest record instead of the run's own attempt link | the run's-own-outcome test |
| M2 | No segment filter in `result.list` | the B1/B7 test |
| M3 | No B7 allowlist check | the B1/B7 test |
| M4 | `dataset.id` kept in the record | the run's-own-outcome test and the determinism test |
| M5 | Extra payload keys accepted | the refusal test |
| M6 | Non-params strategies accepted | the refusal test |
| M7 | Trial count not filtered by dataset | the run's-own-outcome test |
| M8 | Seed separator dropped | the seed-formula test |
| M9 | `evaluation.run` idempotency reported as `content` | the catalog test and the doc drift test |
| M10 | Record file written without its trailing newline | the determinism test |
| M11 | Supplied request id ignored | the run's-own-outcome test |

### Suite results

- **Default features.** `cargo test` passes **1207, with 1 ignored**: 297 lib, 906 bin and
  4 smoke. Both source-pin controls are included.
- **Clippy.** Only the five pre-existing warnings, none in changed files.
- **Headless.** `cargo build --locked --no-default-features --bin alpha-factor-forge-service`
  passes.
- **Untouched files.** `Cargo.lock`, `identity.rs`, `research/mod.rs`,
  `research/artifacts.rs`, the migrations and `market/` are unchanged. The changed files
  are rustfmt-clean.
- **Frontend.** Not re-run locally, because this container has no `node_modules` and no
  frontend file changed. CI runs typecheck, test, build and e2e.

## Residual risks

- **R1 (unchanged from the contract).** The score's data-mining penalty is per run. Agent
  iterations are visible only through `trials.datasetTrialCount`, which the docs tell
  agents to report with every score. `SCORE-AGENT-001` remains a proposed design.
- **Digest numbers.** `outcome.train`/`validation` are read from the stored
  `record_json` with `serde_json`'s default float parse, the same reader `validation.get`
  uses. The digest is therefore defined over the values exactly as the record shows them,
  and it is stable across workspaces, because the same text gives the same parse. A
  verifier that recomputes from the raw validation record with a different float parser
  could differ by one ulp in rare cases. The contract's check (rerun `evaluation.run` and
  compare digests) is unaffected.
- **The count spans the user's registry.** `datasetTrialCount` counts every workspace
  bound to the same registry, as the contract specifies. Deleting the registry directory
  resets it, so the docs tell agents to keep it.

## Next

AGENT-API-6: research history and campaign read commands, and `report.build`.
AGENT-API-3b stays blocked on the maintainer's N1 inputs.

## Resolution (added when acted on)

Delivered by [#253](https://github.com/yoyoCadence/AlphaFactorForge/pull/253):

- head `5324fa5`, normal merge `4b948d4` on 2026-12-10, at the expected head SHA;
- workflow 48445932556 ran all seven exact-head jobs successfully;
- the automated Codex review of `5324fa5` completed with no findings.

**Correction.** The verification above says the changed files are rustfmt-clean. That
check piped each file into `rustfmt --check` on stdin, and in that mode rustfmt exits 0
even when it prints a diff, so the check proved nothing. Rechecked by counting the diff
hunks it prints:

- `runtime/agent_cli.rs` had been clean before this slice and was left with formatting
  differences;
- `agent_evaluation.rs` was not clean either.

CI does not run rustfmt, so behaviour and the CI result are unaffected. AGENT-API-6a
reformats both files
([handoff](2026-12-10-agent-api-6a-history-campaign-v1.md)). The other changed files
(`service.rs`, `service_smoke.rs`, `discovery_runner/mod.rs`, `trial_ledger.rs`) were
already not rustfmt-formatted on `main` and are left as they are.

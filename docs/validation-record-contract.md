# Validation Record Contract (PERSIST-001)

Status: adopted Phase B foundation, 2026-07-19. Implements the PR #64 handoff Resolution (`handoffs/2026-07-19-persist-001-validation-record-proposal-v1.md`), revised Option C — the Resolution overrides the original proposal.

## Purpose

One completed validation assessment produces one **immutable, append-only** row in `validation_records` (migration `0002_validation_records.sql`) plus the refreshed Train/Validation `backtest_summary` rows. The summaries remain the mutable "current/latest" view (their key upserts on re-runs); the record is the historical decision audit snapshot that survives every re-run. There is no update or delete path for validation records.

## Schema (0002)

`validation_records(id, strategy_id FK, dataset_id FK, record_version, gate_passed CHECK(0/1), score, record_json, created_at)` with the D3 invariant locked at the DB layer: `CHECK ((gate_passed = 0 AND score IS NULL) OR (gate_passed = 1 AND score IS NOT NULL))`. The Rust command validates the finite score and JSON contents first; the CHECKs are the second line of defense. Multiple records per strategy × dataset are expected (one per assessment), indexed by `(strategy_id, dataset_id, created_at)`.

## The immutable snapshot (`validation-record-v2` and `validation-record-v3`)

`record_json` is self-contained: strategyId + strategyHash, datasetId + datasetHash, the embargo derivation (VAL-003), the complete split plan (VAL-001), JSON-safe Train and Validation metric snapshots, the complete benchmark record, the full encoded GateVerdict, the full ScoreBreakdown (or null on gate fail), the testedCombinations evidence, and the contract versions (`backtest-execution-v1`, `benchmark-suite-v1`, `metrics-v2`, `gate-v1`, `score-v1`-or-null). Candidate trades/equity stay in their own tables; benchmark equity/trades are never stored.

`validation-record-v1` rows predate the metrics contract field. They remain readable append-only history, but their metrics formula is unknown and they are never defaulted to `metrics-v2`. New writes reject v1 and every unknown record version.

Since 2026-12-23 a candidate judged by `gate-v2` is stored as `validation-record-v3`; v2 stays the record of a candidate judged by `gate-v1`. Everything above holds for both. In v3:

- `contracts.gate` and `gate.version` are `gate-v2`, and `contracts` also names `randomEntry` (`random-entry-v2`).
- `benchmark.version` is `bench-record-v2`. Its `randomEntry` is null **exactly when** the candidate closed no Validation trades; such a candidate failed the Gate and has no Score.

The four versions of a set belong together. The write boundary refuses a mixture, a null `randomEntry` with trades, and evidence without trades. There is no migration: `record_version` tells the two apart.

The benchmark snapshot (`bench-record-v1`, or v2 as above) records the interval, inclusive validation bar range, startEquity, inherited costs, each deterministic benchmark's exact strategy config (null only for Buy & Hold, whose behaviour the benchmark contract fixes) with metrics-only snapshots, and the FULL Random Entry evidence including the `netReturns` distribution. The same snapshot is duplicated into the Validation summary's `benchmark_result_json` (latest view) — deliberate, for historical immutability.

## Summary-row semantics (D3)

- Train row: `gate_passed` / `score` / `score_breakdown_json` / `benchmark_result_json` all null.
- Validation row: benchmark record and `gate_passed` required; gate fail ⇒ `score` and `score_breakdown_json` null; gate pass ⇒ finite `score` + full breakdown required.
- Test rows are never created; the Test segment is never read, executed, or persisted.
- The TS composer (`services/validationRecord.ts`) expresses the outcome as a discriminated union (`AssessmentOutcome`), so "gate failed but has a score" is unrepresentable.

## JSON discipline

The Rust write boundary dispatches on `record_version` before opening a transaction and deserializes v2 and v3 through `deny_unknown_fields` DTOs. It validates every contract constant, durable hash format, embargo/split arithmetic, complete metric field/status snapshots, the fixed four benchmark identities and full Random Entry distribution, all eight Gate criteria, Score components/penalties/evidence, and summary/row/envelope consistency. JSON floating-point summary comparisons allow only a four-ULP round-trip tolerance.

All encoding goes through the shared `services/metricsCodec.ts` (extracted from the report exporter so exactly one codec exists): metrics encode as finite-or-null values plus explicit METRIC-001 statuses; encoded GateVerdict criteria carry `valueStatus` for non-finite values; `assertJsonSafe` recursively rejects any unencoded non-finite number BEFORE serialization; every payload survives stringify → parse → deepEqual.

## Atomicity (D5)

ONE Tauri command `save_validation_record` persists the whole bundle — Train summary + trades, Validation summary + trades, record — in one SQLite transaction; any failure rolls everything back. The bundle is fully validated BEFORE the transaction opens (segments exactly train/validation, durable identity and metric snapshots match, gate/score consistency, Phase B nulls on the Train row, and explicit record-version dispatch). The runner commit path invokes the same validator before its larger candidate transaction. Typed read paths `list_validation_records` (newest first, optional strategy scope) and `get_validation_record` intentionally continue returning legacy v1 rows unchanged; the dev mock client mirrors the v2 and v3 pins and cross-row invariants.

## Read path additions (P01 Results Explorer, 2026-09-16)

The typed read DTO now also carries `discovery_run_id` (migration 0003's column; `None` for a manual save). It is read-only: `insert_validation_record_for_run` still takes the run id as its own argument, so a caller cannot claim a run through the DTO. A separate read-only command `get_backtest_result_detail(summary_id)` returns a summary row together with its stored trades (oldest entry first) from one transaction, or `null` for an unknown id; the pair exists so a reader can compare the returned summary with the row it displays, since a re-save of the same key reuses the id and `created_at` while replacing the trades. The explorer parses `record_json` defensively (`services/resultsExplorer.ts`): v1 rows are shown as legacy and never interpreted, an unreadable snapshot reports why, and absent sections are listed rather than defaulted. Nothing about the write path, the JSON discipline, or atomicity changed.

## Non-goals

- Lifecycle promotion/rejection; the discovery runner state machine (the `discovery_run_id` linkage arrived with migration 0003 and is exposed read-only as above).
- Test-segment execution or persistence; broad persistence refactors beyond this schema.

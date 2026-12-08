# Handoff: bounded original trial registry rows capture (P13c-4b-2c-5b-1)

Date: 2026-12-08
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `6c70a89` (#246; trial code identical to #245 `b446a8b`)
Status: resolved: delivered by #247 (merge `d92f0e5`) on 2026-12-08

## Summary

Implements the capture frozen by
[the capture contract](../docs/plans/research-original-trial-registry-capture-v1.md):
`TrialLedger::capture_original_trial_rows`, a zero-argument private research method
that returns an immutable `OriginalTrialRegistryRowsCapture`. It reads the twelve
main-schema trial tables and all 56 columns exactly as stored, in one pinned DEFERRED
snapshot of the handle's own connection. Success means bounded original SQL shape and
bytes only. It is not a verified chain, current binding, admission count or source
authority, and nothing here converts it into one. Parent 5b-design and the
trial/source/live parents stay open.

## Scope

New:

- `src-tauri/src/research/trial_ledger_capture.rs` (implementation)
- `src-tauri/src/research/trial_ledger_capture_controls.rs` (`cfg(test)` controls)

Changed:

- `trial_ledger.rs`: one private `mod capture` declaration, with no re-export.
- `confirmation_inputs.rs` and `confirmation_inputs/original_json.rs`: the contract's
  narrow `pub(in crate::research)` visibility on the `original_json` module, the
  `OriginalJson` type, and the three existing accessors used (`parse_with_node_limit`,
  `as_bytes`, `node_count`), plus the test-only `owned_copy_count`.
  `OriginalJson`'s parsing, limits and errors are unchanged, and so are its callers.

Unchanged: the frozen catalog fixture and its scripts, runtime commands,
schema/migrations, producers, the frontend and dependencies.

## Implementation notes

- **Entry and transaction.** The method takes the handle's own mutex. It refuses, without
  ending it, a transaction already active on that connection (`is_autocommit`). It then
  opens one owned DEFERRED transaction, commits it on success, and rolls it back by drop
  on refusal. Every refusal, SQLite errors included, becomes the single static
  `StateInvalid("original_trial_registry_capture_refused")`, and partial rows are dropped.
- **Schema gate.** Every lookup is bound to `main`:
  - `pragma_table_list(?) WHERE schema='main'` checks main/table/ncol/wr=0/strict=0.
  - `pragma_table_xinfo(?, 'main')` checks the exact column count, order, name, declared
    type, notnull, default, pk ordinal and hidden=0.
  - `pragma_index_list/index_xinfo(?, 'main')` checks that every complete primary key and
    the extra `seq`/`idempotency_key` keys are backed by a unique, non-partial index with
    BINARY key collation. The primary key must come from the `pk` index. The three
    AUTOINCREMENT ids are rowid aliases.

  Schema metadata has transient limits of 1024 rows, 1 MiB in total, 4096 bytes per cell
  and 32 indexes per table, and is checked borrowed. A probe confirmed that an unqualified
  `pragma_table_xinfo('t')` resolves a TEMP shadow first.
- **Record pass and migration check.** The global R pass probes each fixed table with
  remaining+1 rows before any data read or copy. The seven known migration versions must
  then appear exactly once, compared borrowed.
- **Data pass.** Each logical cell is a SQL validity marker plus a guarded value,
  following the pattern of `confirmation_inputs/source_rows.rs`, so oversized or
  wrongly typed values never cross into Rust.
  - **Text cells.** Exact borrowed length and remaining B are checked before the single
    owned copy.
  - **JSON cells.** Remaining B is checked first. The unchanged `OriginalJson` carrier then
    parses with the remaining J, applying its own per-document clamp, depth, decoded-key
    and duplicate-key checks before its single owned copy.
  - **Integers and kinds.** Integer domains are checked against inclusive ranges
    (`effective` is exactly 0 or 1). `kind` must be one of the six original values,
    compared byte-exact.
  - **Ordering.** Rows come in the frozen complete unique order, and each table's key
    sequence must strictly increase.
- **Result.** The `registry_meta` row whose key is `registry_id` must be unique and must
  equal the handle's observed ID. The capture's `registry_id()` borrows that retained row.
  Typed rows have private fields and borrowing getters. There is no
  Debug/serde/Default/Clone and no constructor outside the capture.

## Controls (17 tests, all on fresh owned file-backed registries)

- **Catalog conformance.** The SHA-pinned catalog matches the compiled specification:
  limits, migrations, 12 tables and 56 columns, policies, nullability, order and keys.
- **All 22 producer recipes.** They run through the unchanged original writers:
  - native registration of all 17 batches, the known 2-to-3 protocol upgrade, and the
    unrelated mixed-kind batch;
  - three transfer cases built with the original `export_json_lines`/`import_json_lines`:
    import, the receipt conflict (original forgery, resealed body hash) and origin
    divergence (rebuilt chain/head/body hash).

  Every captured cell equals an independent SQL read whose columns and order come from
  the catalog. Per-table counts, R, B and J match independent counts and the catalog
  totals, including serde-counted J. Each recipe's JSON document multiset (role, bytes,
  nodes, and SHA-256 for every non-dynamic document) equals the catalog. Audit checks
  cover import 3/0/0 with `file_sha256` = SHA-256 of the export bytes, receipt-conflict
  0/3/1 with the old receipt kept, divergence 3/0/1 with no fork checkpoints, and a
  single upgrade row for tests_per_trial 3.
- **Pinned snapshot.** A real second `TrialLedger` writer commits from the test hook
  between the record pass and the data pass. The capture keeps the old snapshot whole, and
  a later capture sees the growth. A registry filled to exactly R = 10000 stays captured in
  its pinned snapshot, and the next capture refuses the growth.
- **Active transaction.** An open `BEGIN` or `SAVEPOINT` on the registry connection is
  refused, stays open and unchanged, and can be rolled back afterwards.
- **TEMP and attached shadows.** A TEMP table and view and an attached `:memory:` schema
  with the same names are never inputs. A TEMP substitute for a dropped main table is
  refused.
- **Shape refusals.** View, FTS5 virtual table, STRICT, WITHOUT ROWID, extra column,
  generated hidden column, declared type, TEXT-PK notnull metadata, default, column order,
  rowid-alias type, missing table, missing `seq` unique key, NOCASE unique key and
  partial-only unique index. An explicit complete unique index plus an extra ordinary
  index is accepted. Index count passes at 32 and refuses at 33.
- **Migrations.** Unknown, missing, NULL and BLOB versions are refused.
- **Cell domains.**
  - Refused: BLOB/REAL/TEXT in typed columns, invalid UTF-8, NULL TEXT primary keys,
    `effective` 2, unknown or miscased kind, seq/origin_seq/conflict_id 0, tests_per_trial
    1, negative counters, invalid JSON, text over 4096 bytes, and a `registry_id` row that
    does not name the handle.
  - Retained exactly: i64::MAX, SQL NULL versus JSON `null`, and malformed hash-shaped
    claims, which are kept as opaque shape.
- **Syntax and boundaries.**
  - All 8 frozen syntax controls behave exactly, keeping exact bytes and node counts.
  - The 10 per-cell exact/+1 boundaries are rebuilt in Rust and match the catalog's
    frozen raw SHA-256 values.
  - R, B and J pass exactly at the limit and refuse at +1 on non-target rows. The
    carrier's owned-copy counter shows that the R pass precedes every copy, that an
    oversized document is never copied, and that a JSON document overflowing B is refused
    before it is copied.
- **Isolation and reuse.**
  - Non-empty alpha/confirmation tables holding garbage values stay unread and unchanged.
  - A copied same-ID registry yields the identical historical shape, with no
    current-replacement claim.
  - After refusals, the handle is unlocked, in autocommit, and keeps registering through
    the original producer.
- **State preservation.** Every capture, successful or refused, leaves the complete
  registry image unchanged: schema, all tables, `total_changes`, pragmas and autocommit.
  It also leaves the caller's pending workspace savepoint, artifacts and lease untouched.

## Behavioural mutants

Each mutant was applied alone to the implementation, run against the 17 controls, and
then the file was restored. Restoration was verified by SHA-256: the hash matches the
original before and after.

Caught:

- **unqualified `table_xinfo`**: caught by the TEMP-shadow test.
- **record pass off by one**: caught by the R+1 and later-growth tests.
- **unbounded `effective`**: caught by the catalog and domain tests.
- **no remaining-B check before a JSON parse**: caught by the B+1 owned-copy assertion.
  This mutant first survived, and the test was tightened so the overflowing cell is the
  JSON document.
- **registry ID not compared**: caught by the domain test.
- **unique keys unchecked**: caught by the shape test.
- **extra migration allowed**: caught by the migration and reuse tests.
- **open kind vocabulary**: caught by the domain test.
- **text limit raised in both layers**: caught by three tests.

Documented redundancies:

- **The text limit raised in one layer only** is masked by the second, independent
  layer.
- **The `type='table'` flag check removed alone** has no constructible witness. Views and
  virtual tables never report the expected primary-key/column metadata, so the column gate
  refuses them first. The flag check stays as the contract-required gate.

## Verification (local, Linux container, rustc 1.97.0)

- Baseline before the change: 1166 Rust passed, 1 ignored (297 lib + 867 bin + 2
  service smoke).
- After the change, the full `cargo test --locked` run passes **1183, with 1 ignored**:
  297 lib, 884 bin (the 867 existing tests plus the 17 new controls) and 2 service smoke.
  It took 174 s.
- `cargo clippy --locked --all-targets` reports exactly the five pre-existing warnings
  (clamp, RangeInclusive, two map_or, &PathBuf) and none in the new files.
- Frontend files are unchanged; CI runs Vitest/typecheck/build/E2E/native smoke as usual.
- CI's `cargo-check` job runs these controls on Windows. The Windows-sensitive spots: the
  copied-registry test copies only the main file after a TRUNCATE checkpoint, since WAL
  locks live in `-shm`, and every extra handle is dropped before the harness cleanup.
- Catalog artifacts:
  - `python3 -I alpha-factor-forge/scripts/generate-original-trial-registry-capture-v1.py`
    reproduces 107230 LF bytes with SHA-256 `985d4ed5…86dd`, and the fixture is unchanged
    in git.
  - `node alpha-factor-forge/scripts/verify-original-trial-registry-capture-v1.cjs`
    passes.
- `rustfmt --check` passes on the two new files. Existing files were not rustfmt-clean
  before this change, so they were not reformatted.

## Next

Per the 2026-12-08 decision Q1, AGENT-API-1..7 come next, starting with AGENT-API-1, the
GUI-free build. The next P13c child (coupled original vectors and the whole trial
consumer's joint work contract, parent 5b-design) queues behind them.

## Resolution (added when acted on)

Delivered by [#247](https://github.com/yoyoCadence/AlphaFactorForge/pull/247):

- head `4298941`, base `6c70a89`, normal merge `d92f0e5` on 2026-12-08, at the expected
  head SHA;
- workflow 48062455159 ran all six exact-head jobs successfully (typecheck, test, build,
  cargo-check, e2e and native-smoke). The Windows `cargo-check` lane ran the 17 new
  controls alongside the full Rust suite;
- the automated Codex review reported no findings.

The board receipt was recorded by AGENT-API-1.

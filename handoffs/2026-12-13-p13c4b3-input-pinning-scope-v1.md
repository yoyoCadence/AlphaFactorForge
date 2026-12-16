# Handoff: scope of immutable input pinning (P13c-4b-3)

Date: 2026-12-13
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-4b3-scope
Board item: P13c-4b-3 (queued 2026-12-13 after design-2 delivery)
Status: scope only (AGENTS.md Mode A). No contract, bound, fixture or code is frozen here.

## Why a scope note first

The composed consumers (lineage, warmup, market, trial) observe workspace and registry
**rows**. A row's hash claim (`raw_sha256`, `research_artifacts.sha256`, `dataset_hash`) is
checked only as a string next to other strings; no consumer reads the bytes or candles it
names. [Source reference observation §1](../docs/plans/research-source-reference-observation-v1.md#1-grounded-boundaries-and-implementation-order)
reserves that step for 4b-3: "Only verified bytes can upgrade row hash claims to file
evidence." [Workspace input observation §4](../docs/plans/research-workspace-input-observation-v1.md#4-remaining-source-and-input-contracts)
lists what must be frozen before any 4b-3 code. Contract §7 of the
[trial consumer](../docs/plans/research-original-trial-consumer-v1.md#7-implementation-gates)
keeps 4b-3 mandatory before any `RegisteredSource`. This note fixes what the source already
establishes, proposes a split, and lists what must be answered before a contract is frozen.

## Inputs verified in source (main @ `406e74b`)

1. **Raw provenance files.** `market_provenance` rows name `raw_artifact_path`,
   `raw_sha256`, `raw_byte_len` and `raw_media_type`. The bytes live in the
   `ArtifactStore` under the workspace data directory. The market consumer
   (`original_lineage/market/verify.rs`) already requires the path to equal
   `<sha[..2]>/<sha>.<ext>` for an allowed media type and recomputes `record_hash` from the
   row fields, but it never opens the file. A snapshot names up to 1024 sources
   (`market_snapshot_sources`, `LIMIT 1025` in `graph/rows.rs`). One retrieval is capped
   by `market/http.rs` at 64 MiB by default; some clients set 8 MiB.
2. **Attempt result artifacts.** `research_attempts.result_artifact_id` points at a
   `research_artifacts` row (`sha256`, `byte_len`, `relative_path`). The graph captures the
   row, not the bytes. `ArtifactStore::read` preallocates from the row's `byte_len` and
   reads the file to its end before checking length or hash, so it is not a bounded reader
   (already noted in source reference observation §1); 4b-3 must not call it.
3. **Candles.** Candles are rows in the workspace database (`candles`, unique on
   `dataset_id, timestamp`), not files. `datasets.dataset_hash` is
   `identity::dataset_content_hash`: versioned SHA-256 (`dataset-content-v2`) over a field
   mapping version, exchange, symbol, interval, the two bounds, the count, and 48 bytes per
   normalized candle (timestamp and five f64). The schema comment in `0001_init.sql`
   ("hash(symbol+interval+bounds+version)") is stale. Legacy rows can hold
   `legacy-unversioned`, which `verify_dataset_identity` refuses.
4. **The runner already re-verifies at start.** `discovery_runner::load_verified_dataset`
   compares the config's content hash, rereads candles with `get_candles`, runs
   `verify_dataset_identity`, `market_data::ensure_admissible` and the count check, in that
   order. `research/campaign_snapshot.rs` does the same. Both reread the database; neither
   consumes a pinned buffer.
5. **Availability.** `market_provenance.available_at` is nullable (NULL = unknown). The
   market consumer requires `available_at <= retrieved_at`, requires a known
   `available_at <= cut` for a forward-observed snapshot, and requires
   `observed-at-retrieval` for `binance-archive`. Coverage (`coverage_json`) must claim
   `expectedCount = observedCount = matchedCount = candle_count`, with
   `1 <= candle_count <= 1_000_000` (`MAX_EXPECTED_BARS`). These are the document's claims;
   no consumer counts the candles or recomputes expected bar starts from the calendar.
6. **Write behaviour.** The workspace database runs in WAL mode. `ArtifactStore::put`
   writes through a staging file and a rename, and refuses to replace an existing file with
   different bytes. No supported path rewrites an artifact in place.

## Obligations already frozen (carried, not re-decided)

From workspace input observation §4 and source reference observation §1:

- per-input and joint resource bounds with checked byte and count arithmetic;
- a path and handle policy; original JSON and source parsing through the bounded
  `OriginalJson`; candle identity and occupied support;
- immutable backend-owned buffers, materialized outside registry locks; final execution
  consumes the pinned verified bytes and never rereads a filename;
- an explicit definition of file mutation or replacement during preparation, of the final
  recheck, and of what a pinned handle guarantees on each supported platform; no claim of a
  filesystem-wide atomic snapshot from hashes or a SQLite transaction;
- refusal of stale preparation when a source, reference, artifact, snapshot or owner changes
  before the final guard, with defined detection;
- boundary mutations that refuse without changing the frozen original request; pinned bytes
  never excuse a mismatched authenticated reference or a claim that the current file is
  intact.

## A tension to settle before freezing

The composed consumer's whole-stage hash ceiling W is 33554432 bytes. The supported
maxima exceed it on their own:

| Input | Supported maximum | Hash input |
| --- | --- | --- |
| Candles | 1000000 bars | about 48000000 bytes |
| One raw provenance file | 64 MiB | 67108864 bytes |
| Raw files per snapshot | 1024 | up to 1024 x 64 MiB |

So 4b-3 cannot share the market stage's W, and its own budget decides which original
workspaces can ever be admitted. Options for the contract: (a) a separate 4b-3 budget sized
to the supported maxima, (b) lower supported maxima for confirmation only, refusing larger
originals, or (c) a separate budget per input kind plus a joint ceiling. This needs a
maintainer decision when the contract is frozen; the scope note does not choose.

## Proposed split (one verified PR each)

1. **4b-3-design**: the contract and an independent fixture (Python author, Node verifier),
   as for the earlier consumers: inputs, bounds, order, refusal stages, platform statement,
   stale detection, exact/+1 recipes.
2. **4b-3a bounded pinned file reader**: open by store-relative path only, compare the
   file's length with the row's `byte_len` before allocating, read exactly that many bytes,
   hash, and hand back an owned immutable buffer. Covers raw provenance files and result
   artifacts.
3. **4b-3b candle pinning**: read the dataset's candles under a bounded count, normalize,
   recompute `dataset_content_hash` and compare, and check occupied support against the
   calendar's expected bar starts instead of the coverage document's claim.
4. **4b-3c final recheck**: the stale-input refusal and the handover of pinned buffers to
   execution. It touches the runner's start path, so it may belong with 4d; the contract
   decides.

## Questions to answer from source before freezing

1. **Which files.** Only the snapshot's `market_snapshot_sources`, or each source's whole
   revision chain? Every attempt's result artifact, or only the admitted batch's?
2. **Candle read and the row snapshot.** Can the candles be read inside the same pinned
   read transaction as the row graph (consistent by construction under WAL), or must they
   be read separately, which then needs its own stale detection? What does a long read
   transaction cost the writer (checkpoint starvation only)?
3. **Occupied support.** Does it mean the candle timestamps equal
   `discovery_core::market_foundation::expected_bar_starts` for the snapshot's calendar and
   range (as `market/snapshot.rs` uses it), and is that function bounded and usable without
   loading the whole series twice?
4. **Platform statement.** The operator runs Windows. What does an open handle guarantee
   there (share modes) versus Linux and macOS (an open descriptor survives a rename but not
   an in-place write)? The proposal is to rely only on the owned buffer and claim nothing
   about the file after the read.
5. **Final recheck.** Re-hash, re-stat, or compare row versions only? What counts as stale
   for each input kind?
6. **Legacy identities.** Refuse `legacy-unversioned` datasets outright (proposed), as the
   runner does today?
7. **Result artifacts.** They hold observed Train/Validation outcomes, not protected unseen
   input (source reference observation §1). Are they pinned as evidence only, with no
   execution use?

## Source answers (2026-12-15, main @ `880589a`)

1. **Which files.** Exactly the rows the sealed graph already captures
   (`capture_source_rows_in` in `source_rows/graph.rs`): the provenance rows named by the
   snapshot's `market_snapshot_sources` (at most 1024), and the `research_artifacts` rows
   named by every attempt of the run (at most 4096 distinct). Revision chains are not
   followed: `revision_of` is only a checked field. Pinning these same sets keeps 4b-3
   aligned with the observed graph and adds no new selection.
2. **Candle read and the row snapshot.** The graph is captured inside a caller-owned
   transaction; there is no production caller yet. The controls mostly open the default
   `DEFERRED` transaction and some open `IMMEDIATE` (the workspace writer lock). If the
   caller holds the writer lock, reading about 48 MB of candles there holds it for the
   whole read and hash, against the obligation to materialize expensive data outside
   locks. Candles are written only by `import_dataset_with_candles`, in the same
   transaction as their dataset row, and no supported path updates or deletes them, but
   no trigger forbids it (unlike provenance, snapshots and artifacts). Proposal: read the
   candles in a separate `DEFERRED` read transaction (WAL: it never blocks the writer),
   recompute `dataset_content_hash`, and bind the pinned candles to the dataset row that
   the final row recheck still sees. A changed candle then shows as a hash mismatch at
   pinning, and execution never sees later changes because it consumes the pinned copy.
3. **Occupied support.** `discovery_core::market_foundation::expected_bar_starts` is
   pure and bounded (it refuses beyond `MAX_EXPECTED_BARS` = 1000000 timestamps, at most
   8 MB). `market/snapshot.rs` builds the snapshot's coverage by passing the dataset's
   range and calendar to it and the candle timestamps to `audit_coverage`. 4b-3 can
   recompute that report from the pinned candle timestamps and require it to equal the
   stored `coverage_json`, which the market consumer already requires to be fully matched.
   The series is not loaded twice; only the expected timestamps are allocated.
4. **Platform statement.** Supported platforms are Windows (desktop, CI `windows-latest`)
   and Linux (headless service, CI `ubuntu-latest`). Rust's `File::open` on Windows shares
   read, write and delete with other processes, so an open handle does not stop a change
   there either; on Linux an open descriptor survives a rename but not an in-place write.
   No supported platform lets 4b-3 claim anything about a file after reading it. The
   contract should rely only on the owned buffer, and say so.
5. **Final recheck.** `recheck_source_rows_in` already recaptures the whole row graph and
   requires it to equal the saved one, so row changes are detected. Provenance rows,
   snapshot rows and artifact rows are immutable by trigger, and `ArtifactStore::put`
   never replaces a file. Proposal: the final guard reruns the row recheck and confirms
   the pinned buffers are the ones bound to those rows; it does not re-hash files, because
   execution uses the buffers and the contract claims nothing about the current files.
6. **Legacy identities.** `verify_dataset_identity` recomputes the `dataset-content-v2`
   hash, so a `legacy-unversioned` (or any other) value is a mismatch and is refused. The
   runner refuses the same way. Proposal: refuse, with no special case.
7. **Result artifacts.** No consumer parses them, and confirmation does not execute from
   them. Pinning upgrades their `sha256` row claim to verified bytes and nothing more:
   evidence only. Their `byte_len` has no stored ceiling, so the contract needs one.

These answers leave one decision for the maintainer: the 4b-3 budget (see "A tension to
settle before freezing"). After it, 4b-3-design can be frozen.

## Next

1. Deliver this note (CI and review). Delivered by #265 (merge `880589a`).
2. Answer the seven questions from source (done 2026-12-15, above), then ask the
   maintainer to settle the budget tension, then freeze 4b-3-design.

## Resolution (added when acted on)

Answers delivered by [#266](https://github.com/yoyoCadence/AlphaFactorForge/pull/266) (head `a5b66de`/merge `6dc93e5`). Maintainer decision 2026-12-15: option 3, a limit per input kind plus a joint limit. Contract: [4b-3-design](../docs/plans/research-original-input-pinning-v1.md), [handoff](2026-12-15-p13c4b3-design-input-pinning-contract-v1.md).

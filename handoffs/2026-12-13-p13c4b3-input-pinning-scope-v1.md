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

## Next

1. Deliver this note (CI and review).
2. Answer the seven questions from source, then ask the maintainer to settle the budget
   tension, then freeze 4b-3-design.

## Resolution (added when acted on)

<pending>

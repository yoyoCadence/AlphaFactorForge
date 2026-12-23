# P13c-4b-3-design immutable input pinning contract v1

Status: design (docs and data), implemented by 4b-3a, 4b-3b and 4b-3c. Baseline `main` @ `6dc93e5`.
Decision 2026-12-15 (maintainer, option 3): a limit for each kind of input plus one joint
limit, with the numbers measured when this contract is written.
Amended 2026-12-16 (4b-3a): raw files take all four media types of
`provenance::RAW_MEDIA_TYPES`; `text/plain` (`.txt`) was missing from §3 and the fixture.
Amended 2026-12-20 (4b-3c): `Tpin` (§2.2) is the measured scratch of the stages as built, not
a sum of named buffers; the preimage is streamed into the hasher (§4); buffers are moved into
`Arc<Vec<_>>`, never copied.

This contract freezes how the confirmation side reads the bytes and candles that the sealed
row graph only names, and what it may claim about them afterwards. It follows the scope note
([2026-12-13 4b-3 scope](../../handoffs/2026-12-13-p13c4b3-input-pinning-scope-v1.md)),
including its source answers, and the obligations in
[workspace input observation §4](research-workspace-input-observation-v1.md#4-remaining-source-and-input-contracts)
and [source reference observation §1](research-source-reference-observation-v1.md#1-grounded-boundaries-and-implementation-order).
It changes no runtime, schema or existing fixture.

## 1. What is pinned

Pinning is one operation after the market consumer has observed the same sealed graph. It
borrows the sealed `SourceRowsObservation` and the verified market preparation (calendar,
instrument, snapshot, coverage document and the provenance rows' checked shape), and it
selects nothing the graph did not already capture:

| Kind | Selected rows | Bytes pinned | Verified against |
| --- | --- | --- | --- |
| Raw provenance file | the `market_provenance` rows named by the snapshot's `market_snapshot_sources` (at most 1024, capture `LIMIT 1025`) | the file at `raw_artifact_path` | `raw_sha256`, `raw_byte_len` |
| Result artifact | the `research_artifacts` rows named by every attempt of the run (at most 4096 distinct, capture `LIMIT 4097`) | the file at `relative_path` | `sha256`, `byte_len` |
| Candles | the `candles` rows of the dataset that the snapshot binds | 48 bytes per candle, normalized | the captured `datasets` row's `dataset_hash` and the coverage document |

Revision chains are not followed (`revision_of` is only a checked field). Result artifacts are
evidence only: pinning upgrades their row hash to verified bytes, and nothing parses or
executes from them. Raw files and candles are the inputs that final execution consumes (§7).

Both file kinds live in the workspace's `ArtifactStore` (`<data dir>/artifacts`). Two rows
that name the same relative path are one pinned file, charged once; they must agree on
`sha256` and `byte_len`.

## 2. Limits (option 3)

| Limit | Value | Why this number |
| --- | ---: | --- |
| bytes per pinned file `F` | 67108864 | the largest retrieval cap any fetcher uses (`market/http.rs` default 64 MiB; Tiingo and the TW ETF client use 8 MiB). Measured result artifacts (§2.1) need about 194 bytes per trade, so `F` holds about 345000 trades |
| raw provenance files | 1024 | unchanged capture limit |
| result artifacts | 4096 distinct | unchanged capture limit |
| candles `n` | 1 to 1000000 | `MAX_EXPECTED_BARS` and the market consumer's coverage range |
| pinned candle bytes | `48n`, at most 48000000 | timestamp and five `f64` per normalized candle |
| joint pinned bytes `J` | 268435456 | every distinct file plus `48n`; admits the largest candle set beside three full files, or four full files beside a one-candle set |
| expected timestamps | at most 1000000 (8000000 bytes) | `expected_bar_starts` refuses beyond `MAX_EXPECTED_BARS`; scratch, never pinned |

Each file's limit is checked on its row's `byte_len` before anything is opened, and again on
the opened file's length before anything is allocated (§4). `J` is checked on the rows'
values before anything is opened. The pinning stage has its own budget: it adds nothing to
the composed consumers' whole-stage ceilings (W 33554432 and the rest), which keep their
meaning for row and document work.

### 2.1 Measurements behind the numbers

Real data from the [P07 Binance handoff](../../handoffs/2026-09-20-p07-binance-adapter-v1.md):
a year of data over two runs kept 45 raw files totalling 1.2 MB, and the workspace database
was 2.4 MB. Result artifacts have no stored ceiling today, so they were measured on `main` @
`6dc93e5` with a scratch test that was never committed: the real `DiscoveryRunner` with an `ArtifactStore`, one candidate
(fastMA 1, slowMA 3, priceAboveSlow) on trade-dense alternating daily candles.

| Candles | Trades | `candidate-result-v1` bytes |
| ---: | ---: | ---: |
| 240 | 92 | 32736 |
| 2400 | 956 | 205731 |
| 24000 | 9596 | 1883572 |

About 194.2 bytes per trade, 78.5 bytes per candle when every other bar trades. A 4 MiB
per-file limit (the `OriginalJson` document limit) would refuse such a run above about
50000 candles; `F` refuses it only above about 850000. Typical data is far smaller.

### 2.2 Exact quantities

Over the distinct pinned files `f` and the dataset's `n` candles, with `s` the UTF-8 bytes of
the dataset's `exchange`, `symbol` and `interval` (each at most 4096 through the capture):

- `Pin = Σ_f byte_len_f + 48n` (bytes held after pinning; checked `≤ J`)
- `Wpin = Σ_f byte_len_f + 19 + 109 + s + 48n` (bytes hashed: each file once, and the
  `dataset-content-v2` preimage once)
- `Tpin = max(48n + 48 * max(⌈n/2⌉, min(n, 166666)), 88n, 12582912) + 65536` (reserved
  scratch, the largest stage, never summed across stages): `candles` holds the decoded rows
  and the stable sort's scratch inside `normalize_dataset_candles` (Rust's driftsort takes
  `max(⌈n/2⌉, min(n, 8000000 / 48))` elements); `occupied_support` with matching timestamps
  holds less than `88n` (the expected bar starts and the per-timestamp counts at their
  power-of-two capacities, mid-growth, and three copies of the timestamps); when it refuses
  before the coverage audit it holds only the expected bar starts, at most `1000000`, which
  peak at `8 * (2^19 + 2^20)` bytes during their last doubling; 64 KiB covers the rest.

`Wpin` and `Tpin` follow from `Pin`, `n` and `s` and are not gated separately. At the limits
`Tpin` is at most 88065536 bytes, so the reserved peak is at most `J + Tpin`. The first
version summed a decoded copy, a preimage buffer, `8 * 1000000` and `8n` (112012397 at the
limits); measured on the built stages it was exceeded from about 300000 candles (growth of the
preimage vector inside `identity.rs`, the sort's scratch, the audit's own copies), so 4b-3c
streams the preimage and replaces the formula with the measured stages above. The
preimage is `"dataset-content-v2" NUL` followed by the mapping string (`u32` big-endian
length, 73 bytes), the three metadata strings, `start_time` and `end_time` (`i64`), `n`
(`u32`), then per candle sorted by timestamp the timestamp (`i64`) and five `f64` with
negative zero written as zero, all big-endian. The fixture recomputes the committed
TypeScript identity fixture's hash this way (240 hashed bytes for two candles).

All arithmetic is checked; an overflow refuses at `gate`.

## 3. Fixed stage order and refusal

| # | Stage | Reads | May refuse with |
| ---: | --- | --- | --- |
| 1 | `measure` | the captured rows only | `pin_row_shape_invalid` |
| 2 | `gate` | the measured totals | `pin_budget_exceeded` |
| 3 | `candles` | one `DEFERRED` read transaction on the workspace | `pin_candles_unavailable`, `pin_candle_count_mismatch`, `pin_dataset_hash_mismatch` |
| 4 | `occupied_support` | the pinned timestamps and the verified market preparation | `pin_occupied_support_mismatch` |
| 5 | `files` | the store, one file at a time in ascending path byte order | `pin_file_unavailable`, `pin_file_length_mismatch`, `pin_file_hash_mismatch` |
| 6 | `finish` | nothing new | none |

Rules:

- `measure` checks every selected row before any I/O. Result artifact rows must have a
  64-lower-hex `sha256`, `kind` `candidate-result-v1` or `candidate-result-v2`,
  `relative_path` exactly `<sha256[..2]>/<sha256>.json`, and `0 ≤ byte_len`. Raw rows keep
  the market consumer's checks (a media type in `RAW_MEDIA_TYPES`, path
  `<sha[..2]>/<sha>.<json|csv|zip|txt>`).
  Rows that share a path must agree on hash and length.
- Stages 1 and 2 open no file, read no candle and allocate no pinned buffer.
- The pinning returns one static diagnostic, `original_input_pin_invalid`, for every
  refusal. The reasons above are a `cfg(test)` tap.
- No partial result: the pinned inputs exist only after stage 6. On refusal every buffer is
  dropped.
- Pinning runs outside every registry lock and outside the workspace writer lock. It
  refuses (`pin_candles_unavailable`) if handed a connection that is already inside a
  transaction, so it can never extend the caller's `IMMEDIATE` transaction.

## 4. Reading

**Candles (stage 3).** Open `BEGIN DEFERRED` on a connection with no open transaction and
read `SELECT timestamp, open, high, low, close, volume FROM candles WHERE dataset_id = ?1
ORDER BY timestamp ASC LIMIT n + 1`, decoded as `get_candles` decodes them, then end the
transaction. There is no time-range filter: a row outside the dataset's bounds must be seen,
not hidden. Any row count other than `n` refuses `pin_candle_count_mismatch`. Normalize with
`normalize_dataset_candles` and recompute the `dataset-content-v2` hash with the captured
`datasets` row (`exchange`, `symbol`, `interval`, `start_time`, `end_time`, `candle_count`);
it must equal the captured `dataset_hash`, else `pin_dataset_hash_mismatch`. The preimage is
written into the hasher as it is produced, never buffered (`identity.rs` is source-pinned and
its own encoder grows a whole-preimage vector); every positive control compares the result
with the original `dataset_content_hash`. A
`legacy-unversioned` or any other value is a mismatch with no special case. The normalized
`Vec<Candle>` becomes the pinned candles; the decoded rows and the preimage are dropped.

**Occupied support (stage 4).** Call `expected_bar_starts` with the verified calendar, the
instrument's `listed_from`, `delisted_at` and suspensions, the snapshot's interval, `from =
start_time` and `to_exclusive = end_time + 1` (as `market/snapshot.rs` does). It must report
no issue, and its timestamps must equal the pinned candles' timestamps in order. Then
`audit_coverage` with the snapshot's `as_of` must produce a report equal to the captured
coverage document. Otherwise `pin_occupied_support_mismatch`. The expected timestamps are
dropped after the comparison. The series is never loaded twice.

**Files (stage 5).** For each distinct path, built only from the checked row values:

1. Join the two components to the store root. The path must already have passed the form
   check, so it is relative, has exactly two normal components and no separator but `/`.
2. `symlink_metadata` must report a regular file; anything else (missing, directory,
   symlink, FIFO, device) refuses `pin_file_unavailable`.
3. Open read-only (on Unix with `O_NONBLOCK`, so a file replaced by a FIFO cannot block).
   The open handle's metadata must report a regular file whose length equals the row's
   `byte_len`, else `pin_file_length_mismatch`. Nothing is allocated before this check.
4. Allocate exactly `byte_len` bytes and `read_exact` them; then one more read must return
   end of file. A short read or extra bytes refuse `pin_file_length_mismatch`.
5. SHA-256 of the buffer must equal the row's hash, else `pin_file_hash_mismatch`.
6. The buffer is moved, not copied, into an immutable shared `Arc<Vec<u8>>` keyed by path
   (`Arc<[u8]>::from` a vector would hold the file twice).

`ArtifactStore::read` is never used: it allocates from the row and reads to end of file
before checking either.

## 5. What is and is not claimed

Supported platforms are Windows (desktop, CI `windows-latest`) and Linux (headless service,
CI `ubuntu-latest`). Rust's `File::open` on Windows shares read, write and delete with other
processes, and on Linux an open descriptor survives a rename but not an in-place write. So:

- **Claimed:** each pinned buffer is exactly the bytes whose SHA-256 and length its row
  names, as read once; the pinned candles are exactly the normalized set whose
  `dataset-content-v2` hash equals the captured `dataset_hash`, with timestamps equal to the
  calendar's expected bar starts; the buffers are owned by the backend and never change.
- **Not claimed:** anything about a file or the `candles` table after it was read. A file
  changed, replaced or deleted after its read, or a candle row changed after stage 3, does
  not affect the pinned copy, and pinning makes no statement that the current store or
  table still holds the same content. No filesystem-wide atomic snapshot is claimed from
  hashes, handles or a SQLite transaction.
- **Mutation during preparation** means a file or the candle set whose content changes
  between its row capture and its read. It is detected only through the content: a length
  or hash mismatch at stage 5, or a count or dataset-hash mismatch at stage 3. A torn read
  that still matches the hash is not considered (SHA-256).

## 6. Final recheck

A separate operation, run by the composed final guard (4d) after its own
`recheck_source_rows_in`, which already recaptures the whole row graph and requires it to
equal the saved one. The pinning recheck then requires the pinned inputs' bindings to equal
those derived from the rechecked graph:

- the dataset binding: `datasets` row id, `dataset_hash`, `candle_count`, bounds and the
  three metadata strings;
- each file binding: every row naming the path, with its hash and length.

Any difference refuses `pin_stale`. The recheck does not re-hash files, re-stat them or
reread candles, because execution uses the pinned copies and §5 claims nothing about the
current files. Provenance, snapshot and artifact rows are immutable by trigger and
`ArtifactStore::put` never replaces a file; candles have no trigger, which is why stage 3
binds them by content rather than by row identity.

## 7. Handover and split

Final execution must consume the pinned normalized candles and the pinned raw buffers and
never reread a filename or the `candles` table. Today `discovery_runner::load_verified_dataset`
rereads the database at start; replacing that read with the pinned copy is part of the
final fence (4d), which has the only production caller. This contract does not change the
runner.

Implementation PRs, one verified PR each:

1. **4b-3a bounded pinned file reader** (§3 stage 1 and 2 for files, §4 files): both file
   kinds, the shared-path rule, `F` and `J` on the rows.
2. **4b-3b candle pinning** (§4 candles and occupied support).
3. **4b-3c pinning operation and final recheck** (§3 order, §6), composing 3a and 3b, with
   the guard test below.

## 8. Independent fixture

[original-input-pinning-v1.json](../../alpha-factor-forge/fixtures/research/original-input-pinning-v1.json)
is written by the stdlib Python
[generator](../../alpha-factor-forge/scripts/generate-original-input-pinning-v1.py) and checked
by the separately written Node
[verifier](../../alpha-factor-forge/scripts/verify-original-input-pinning-v1.cjs). Neither runs
product code. They read the baseline source through git and the committed TypeScript
identity fixture, both pinned by LF SHA-256.

The fixture freezes the limits, twelve source facts found again in the baseline text, the
`dataset-content-v2` preimage (it reproduces the committed hash, and negative zero hashes as
zero), fifteen path cases, the stage order and refusal stages, the measurements in §2.1,
and nine budget recipes:

| Recipe | Files | `n` | `Pin` | Expected |
| --- | --- | ---: | ---: | --- |
| file exact | `F` | 1 | 67108912 | pinned |
| file one over | `F+1` | 1 | 67108913 | `pin_budget_exceeded` |
| joint exact | `F, F, F, F-48` | 1 | 268435456 | pinned |
| joint one over | `F, F, F, F-47` | 1 | 268435457 | `pin_budget_exceeded` |
| joint exact, most candles | `F, F, F, 19108864` | 1000000 | 268435456 | pinned |
| joint one over, most candles | `F, F, F, 19108865` | 1000000 | 268435457 | `pin_budget_exceeded` |
| shared path | the same `F` path twice, and `F` | 1 | 134217776 | pinned (charged once) |
| shared path disagreeing | one path with lengths 10 and 11 | 1 | | `pin_row_shape_invalid` |
| most candles alone | none | 1000000 | 48000000 | pinned |

The verifier recomputes everything and fails eleven wrong models: the preimage without the
NUL separator, little-endian, a `u64` count, unsorted rows, negative zero kept, a path check
that only keeps paths inside the store, charging a shared path per row, leaving candles out
of `J`, no per-file limit, a strict `< J`, and a candle read filtered by time range (which
hides an extra row outside the bounds).

## 9. Implementation gates

The implementation adds, in real migrated, file-backed workspaces produced by the original
producers:

- every §3 refusal reached at its stage by a real mutation: a result row with a wrong path
  form, rows sharing a path with different lengths, a missing file, a directory or symlink
  at the path, a file one byte shorter and one byte longer than its row, a file with one
  byte changed, an extra candle row outside the bounds, a missing candle, one candle value
  changed, a timestamp moved off the calendar;
- exact/+1 runs for `F` and `J` from §8 on real files. The lever is result artifact bytes,
  written only through `ArtifactStore::put`, `history::insert_artifact` and
  `history::complete_candidate`. If that cannot build them, the implementation amends this
  section (as design-2b §6.1 did) rather than test the gate with numbers alone;
- a guard test with `cfg(test)` counters: bytes hashed must equal `Wpin`, pinned bytes must
  equal `Pin`, and measured scratch must stay within `Tpin`, for every positive and every
  refusal up to its stage, running in the normal `cargo test --locked`;
- a check that no stage before `files` opens a file and no stage before `candles` reads a
  candle;
- `pin_stale` for a changed dataset row, a changed artifact row and a changed snapshot
  source set between pinning and the recheck;
- actual-source mutants that must fail: use `ArtifactStore::read`, allocate before the
  length check, read candles by time range, skip the extra end-of-file read, charge a shared
  path twice, and take the expected timestamps from the coverage document instead of the
  calendar.

No `RegisteredSource`, `numericCostsHash` or `sourceEvidenceHash` follows from this design.
Supported action and cost originals and the actual-owner and registry final fence (4d) stay
mandatory before any `RegisteredSource`.

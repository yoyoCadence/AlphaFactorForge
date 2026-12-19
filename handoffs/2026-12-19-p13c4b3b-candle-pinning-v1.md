# Handoff: candle pinning (P13c-4b-3b)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Board item: P13c-4b-3b
Status: verified locally; delivery pending.

## Summary

This is the second implementation slice of the
[input pinning contract](../docs/plans/research-original-input-pinning-v1.md). It covers stages
`candles` and `occupied_support` of §3 and the candle reading of §4, in
`source_rows/graph/pinning.rs`. No consumer calls it yet. 4b-3c composes 3a and 3b into the
operation and adds `finish`, the `Wpin`/`Tpin` guard and `pin_stale` (§6, §9).

- **`pin_candles` (stage 3).**
  - Refuses a connection already inside a transaction (`pin_candles_unavailable`), so it
    never extends the caller's transaction.
  - Opens one `DEFERRED` transaction and reads `SELECT timestamp, open, high, low, close,
    volume FROM candles WHERE dataset_id = ?1 ORDER BY timestamp ASC LIMIT n + 1`. There is
    no time-range filter, so a row outside the bounds is seen. The rows are decoded as
    `get_candles` decodes them, and the transaction ends.
  - Any count other than `n` refuses with `pin_candle_count_mismatch`.
  - The rows are normalized once into the pinned `Arc<[Candle]>`, and the decoded rows are
    dropped before hashing. The `dataset-content-v2` hash is then recomputed with the
    captured `datasets` row, and a mismatch refuses with `pin_dataset_hash_mismatch`.
- **`check_occupied_support` (stage 4).**
  - Calls `expected_bar_starts` with the verified calendar, the instrument's listing,
    delisting and suspensions, and the snapshot's interval over `start_time` to
    `end_time + 1`, as `market/snapshot.rs` derives them. The result must report no issue
    and equal the pinned timestamps in order.
  - `audit_coverage` with the snapshot's `as_of` must produce exactly the captured coverage
    document. Otherwise it refuses with `pin_occupied_support_mismatch`.
  - The expected timestamps are scratch only.
  - The verified market preparation arrives as `SupportInputs` (calendar, listing,
    delisting, suspensions, coverage document). 4b-3c fills it from the market consumer's
    verifier. The tests build it from the captured documents right after
    `observe_original_market` verified them.
- **Tap and counters.** The tap now has five stages: `measure`, `gate`, `candles`,
  `occupied_support` and `files`. The cfg(test) counters gain `candles` (rows decoded) and
  `expected` (expected bar starts produced). There is still one static diagnostic,
  `original_input_pin_invalid`.

## Decisions recorded here

- **Contract amendment (§9 and the header).** The contract asked for "a timestamp moved off
  the calendar" to be reached by a real mutation. In practice no real row mutation can
  reach stage 4:
  - the graph capture (`graph.rs` 203–209) requires the dataset row's hash to equal the
    snapshot's and the campaign selection's;
  - the market verifier (`verify.rs` 280) requires the same;
  - snapshot rows are immutable by trigger.

  So the moved timestamp is caught at stage 3 by content (`pin_dataset_hash_mismatch`), and
  the test asserts exactly that. Stage 4 is reached when the verified market preparation
  disagrees with the pinned candles:
  - a suspension over one pinned bar (this also catches the contract's mutant that takes
    the expected timestamps from the coverage document);
  - a listing that starts after the first pinned bar;
  - a coverage document that differs from the recomputed report.

  The fixture is unchanged: it maps reasons to stages and encodes no mutation cases.
- **The hash is computed on the normalized copy.** `identity::dataset_content_hash`
  normalizes again inside the frozen `identity.rs`. The decoded rows are dropped before the
  call, so peak scratch stays within §2.2's `48n + (109 + s + 48n)` structure. Counting the
  preimage's hashed bytes for `Wpin` needs that encoding and is left to 4b-3c's guard
  design. `identity.rs` cannot change.

## Verification

- **New controls in `pinning_controls.rs`** (three), on real workspaces built by the
  original producers:
  - **All four families.** No candle is read before `candles`. Every row is read once, and
    no file is opened. The read transaction ends. The pinned candles equal an independent
    normalized read, bit for bit. The occupied support passes, with the calendar expecting
    every pinned bar. The workspace SQL state is unchanged.
  - **Real-mutation refusals at stage 3:**

    | Mutation | Refusal | Rows read |
    | --- | --- | --- |
    | an extra row 30 days past the bounds | `pin_candle_count_mismatch` | `n + 1` |
    | a deleted middle candle | `pin_candle_count_mismatch` | `n − 1` |
    | one close changed | `pin_dataset_hash_mismatch` | |
    | a timestamp moved by 1 ms | `pin_dataset_hash_mismatch` | |
    | a caller's open `BEGIN` | `pin_candles_unavailable` | none |

    The caller's `BEGIN` is still open afterwards.
  - **Stage 4.** The suspension, listing and coverage cases above each refuse at
    `occupied_support`, with nothing read or opened. The unchanged preparation passes.
- **The frozen-contract test** now checks all five implemented stages against the fixture's
  `stageOrder`.
- **Source mutants.** Each was applied alone and the file restored by content.

  | # | Mutant | Result |
  | --- | --- | --- |
  | M1 | Read candles by time range (contract) | caught by the refusal test |
  | M2 | `LIMIT n` instead of `n + 1` | caught by the refusal test |
  | M3 | Dataset hash not compared | caught by the refusal test |
  | M5 | Expected bar starts taken from the observed series instead of the calendar (contract) | caught by the occupied-support test |
  | M7 | Coverage report not compared | caught by the occupied-support test |
  | M4 | Autocommit check removed | survived: documented redundancy |
  | M6 | Expected-range issue check removed | survived: documented redundancy |

  - **M4:** SQLite refuses to begin a transaction inside an open one, and that error maps
    to the same `pin_candles_unavailable`.
  - **M6:** a reported issue returns no timestamps, so the timestamp comparison refuses
    anyway (n ≥ 1).

  Both guards stay, as the contract requires them.
- **Suite results** (base #268 `b3bf3d4`).
  - **Default features.** `cargo test` passes **1246, with 1 ignored**: 297 lib, 944 bin
    (the 941 before, plus 3 new controls) and 5 smoke.
  - **Headless.** `cargo build --locked --no-default-features --bin
    alpha-factor-forge-service` passes.
  - **Clippy.** It reports 12 warnings and none is in this slice's files. Five are the long
    pre-existing ones. Seven arrived with the already merged #259–#263 (`trial.rs`,
    `coupled_corpus_controls.rs`, `trial_consumer/boundaries.rs`,
    `market_trial_boundaries.rs`) and are left for their owner slice.
- **Formatting.** `pinning.rs` and `pinning_controls.rs` print no rustfmt diff (counted
  `Diff in` lines, not the exit code).

## Next

1. Deliver this PR (CI and review).
2. 4b-3c: the operation in §3 order (`measure` → `gate` → `candles` → `occupied_support` →
   `files` → `finish`), composed after the market consumer so `SupportInputs` comes from
   its verifier. It also adds the `Wpin`/`Tpin` guard test, including how the dataset
   preimage's hashed bytes are counted, and `pin_stale` (§6).

## Resolution (added when acted on)

<pending>

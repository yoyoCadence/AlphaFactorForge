# Handoff: candle pinning (P13c-4b-3b)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-4b3b-candle-pinning
Board item: P13c-4b-3b
Status: delivered by #269.

## Summary

The second implementation slice of the
[input pinning contract](../docs/plans/research-original-input-pinning-v1.md): stages
`candles` and `occupied_support` of §3 and the candle reading of §4, added to
`source_rows/graph/pinning.rs` next to the 4b-3a file reader. No consumer calls it yet;
4b-3c adds the operation, `finish`, the scratch guard and the recheck.

- `pin_candles(conn, rows, plan, support)` runs after `plan_files` and before `pin_files`.
  It refuses (`pin_candles_unavailable`) a connection that is inside a transaction, opens one
  `DEFERRED` read transaction, and reads `candles` by `dataset_id` in timestamp order with
  `LIMIT n+1` and no time-range filter, decoding as `get_candles` does. It stops at the first
  row past `n`; any count other than `n` refuses `pin_candle_count_mismatch`.
- The rows go through the original `verify_dataset_identity` (`normalize_dataset_candles`,
  then the `dataset-content-v2` preimage of the captured `datasets` row, compared with its
  hash). Any failure, a legacy hash included, refuses `pin_dataset_hash_mismatch`.
- `occupied_support` calls `expected_bar_starts` with the verified calendar, the
  instrument's listing window and suspensions (passed in as `Support`), the snapshot's
  interval and `[start_time, end_time + 1)`. It must report no issue and give exactly the
  pinned timestamps, and `audit_coverage` at the snapshot's `as_of` must equal the captured
  coverage document; otherwise `pin_occupied_support_mismatch`.
- The tap gains the stages `candles` and `occupied_support` and a counter of decoded candle
  rows. The 4b-3a control helper now runs the whole order (`measure`, `gate`, `candles`,
  `occupied_support`, `files`).

## Decisions recorded here

- **Support is an input.** The market consumer verifies the calendar and instrument but
  returns neither; 4b-3c will hand its verified values to `pin_candles`. The controls parse
  the same original documents and first run the original market consumer on every family.
- **One extra copy while hashing.** `identity.rs` is source-pinned by the frozen market
  projection packages, so its no-copy `dataset_content_hash_normalized` stays private and
  `verify_dataset_identity` holds the decoded rows and the normalized copy together with the
  preimage (about `144n` bytes at peak, against `Tpin`'s `48n + (109 + s + 48n) + 8·10^6 + 8n`).
  4b-3c's scratch guard must count this, and amend §2.2 if `Tpin` is to bound it.

## Verification

- Two new controls in `pinning_controls.rs`: all four families pin exactly the stored,
  normalized candles (each row decoded once, no file opened), then the whole order passes;
  ten refusals at their stage: a caller's open transaction (no candle read), a value the
  decoding cannot read, an extra row past `end_time` (exactly `n + 1` rows decoded), a
  missing row, one changed value, a legacy dataset hash, a timestamp moved off the calendar
  with the hash recomputed, the same with the coverage document rewritten to match (only the
  timestamp equality sees it), another data cut, and a suspension the calendar expectation
  now honours.
- Source mutants, each made one at a time and caught: a time-range filter, `LIMIT n`, no
  expected-timestamp check, no coverage comparison, no hash comparison.
- Local service suite (with the uncommitted `test = true` flip): 913 passed;
  `cargo build --locked --no-default-features --bin alpha-factor-forge-service` passes.

## Next

1. Deliver this PR (CI and review).
2. 4b-3c: the operation and `finish`, wiring `Support` from the verified market
   preparation, the `Wpin`/`Tpin` guard (with the copy above), and `pin_stale` (§6, §9).

## Resolution (added when acted on)

Delivered by [#269](https://github.com/yoyoCadence/AlphaFactorForge/pull/269), merged at
Yoyo's word on 2026-12-20 ("兩個可以合併"). First head `a1859da` (workflow 50450298087,
seven jobs successful, Codex no findings). `main` had moved (the other account's agent), and
the ruleset requires the branch to be up to date, so `main` was merged into it: head
`79ac8c6`, workflow 50559088173, seven exact-head jobs all successful; merge `808ed9b`.

The extra normalized copy recorded above no longer exists: 4b-3c streams the
`dataset-content-v2` preimage into the hasher and amends `Tpin`
([handoff](2026-12-20-p13c4b3c-pinning-operation-v1.md)).

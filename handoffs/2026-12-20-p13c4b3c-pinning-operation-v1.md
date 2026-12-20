# Handoff: pinning operation and final recheck (P13c-4b-3c)

Date: 2026-12-20
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-4b3c-pinning-operation
Board item: P13c-4b-3c
Status: verified locally; delivery pending.

## Summary

The last slice of the [input pinning contract](../docs/plans/research-original-input-pinning-v1.md):
the operation in §3's fixed order, the final recheck of §6 and the guard of §9, composing the
4b-3a file reader and the 4b-3b candle pinning. No production caller yet: the composed final
guard (4d) runs it and its recheck, and hands the pinned copies to the runner.

- `pin_inputs(conn, store, rows, support)` runs `measure`, `gate`, `candles`,
  `occupied_support`, `files`, `finish` and returns `PinnedInputs`: the dataset binding, the
  file bindings (path, hash, length and every row naming the path), the pinned candles and
  files, and `Pin`. All or nothing, one static diagnostic.
- `recheck_pinned(pinned, rechecked)` derives the bindings again from a graph that
  `recheck_source_rows_in` already accepted and refuses `pin_stale` on any difference. It
  rereads nothing.
- The original market consumer's `verify::all` now returns the verified calendar and the
  instrument's listing window and suspensions (moved out, never copied), and
  `market::observe_with_support` hands them over. `observe_composed` and every existing
  caller are unchanged.

## Decisions recorded here

- **`Tpin` amended (§2.2).** The first formula summed named buffers. A test-only counting
  allocator measured the built stages: with the original encoder the candle stages used
  44677698 bytes at 300000 candles, above the first `Tpin` (39200125), because
  `identity.rs` grows the whole preimage in a vector, `normalize_dataset_candles` sorts with
  scratch, and `audit_coverage` makes its own copies. `identity.rs` is source-pinned, so the
  preimage is now streamed into the hasher (every positive compares with the original hash,
  negative zero included) and `Tpin` is the largest measured stage:
  `max(48n + 48·max(⌈n/2⌉, min(n, 166666)), 88n, 12582912) + 65536`, 88065536 at the
  limits. Generator, verifier and fixture updated (20032 LF bytes, SHA-256 `727a7ff2…a37d9`).
- **No copies of pinned buffers.** `Arc<[u8]>::from(Vec)` in 4b-3a copied each file, so a
  64 MiB file was held twice while pinning. Files and candles are now moved into
  `Arc<Vec<_>>`; §4 step 6 says so.
- **Support from the consumer.** Pinning takes the verified calendar as an input rather than
  parsing documents again; the composition (4d) runs the market consumer, ends the capture
  transaction, then pins.

## Verification

- New controls in `pinning_controls.rs`: the operation on all four families with completed
  candidates (stage `finish`, `Pin` held, `Wpin` counted where hashed, peak within
  `Pin + Tpin`, store unchanged, every row naming a path bound, recheck passes on a recapture);
  the candle stages at 131073 and 300000 candles within `Tpin` by measurement; a candle and a
  file refusal that hold nothing afterwards; a 64 MiB file read with no scratch; `pin_stale`
  for four dataset-row edits, a changed artifact row, a dropped source row, an added
  artifact row and an added row naming an already pinned path.
- Source mutants caught: copying a file into its `Arc`, buffering the preimage, a recheck
  without the row names, a recheck without the dataset binding. Dropping the streamed
  hash's own count and bounds check is not observable: the original producer refuses the
  same inputs, and a hash over other bounds can only equal the captured one by collision.
- Local service suite (with the uncommitted `test = true` flip): 926 passed; the service
  build and the service smoke test pass; the fixture verifier fails on a tampered capacity.

## Next

1. Deliver this PR (CI and review).
2. 4d: the composed final guard (runs `recheck_source_rows_in`, then `recheck_pinned`) and the
   runner handover to the pinned copies, with supported action and cost originals and the
   actual-owner and registry final fence (trial consumer contract §7).

## Resolution (added when acted on)

<pending>

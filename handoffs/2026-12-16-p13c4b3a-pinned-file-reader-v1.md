# Handoff: bounded pinned file reader (P13c-4b-3a)

Date: 2026-12-16
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-4b3a-file-reader
Board item: P13c-4b-3a
Status: resolved: delivered by #268 (merge `b3bf3d4`) on 2026-12-19

## Summary

The first implementation slice of the
[input pinning contract](../docs/plans/research-original-input-pinning-v1.md): stages
`measure`, `gate` and `files` of §3 and the file reading of §4, in
`source_rows/graph/pinning.rs`. No consumer calls it yet; 4b-3b adds candle pinning and 4b-3c
the operation and its recheck.

- `plan_files` reads only the captured rows. Raw rows need a media type in
  `provenance::RAW_MEDIA_TYPES` and the path `<sha[..2]>/<sha>.<ext>`; result rows need kind
  `candidate-result-v1` or `-v2` and `<sha[..2]>/<sha>.json`. Rows naming one path must agree
  on hash and length, and that path is charged once. Then the gate: raw files ≤ 1024, result
  artifacts ≤ 4096, candles 1..=1000000, each file ≤ `F`, and `Σ distinct bytes + 48n ≤ J`, all
  with checked arithmetic.
- `pin_files` reads each distinct file once, all or nothing: `symlink_metadata` must show a
  regular file; the open handle (non-blocking open on Linux and macOS) must be a regular file
  of exactly the row's length before any buffer is reserved (`try_reserve_exact`); then
  `read_exact`, one more read that must return end of file, and the SHA-256. The result holds
  owned buffers only. `ArtifactStore::read` is not used.
- One static diagnostic, `original_input_pin_invalid`. The stage, reason and counters
  (files opened, bytes allocated, bytes hashed) are a cfg(test) tap, plus a cfg(test) hook that
  lets a test change a file after its handle passed the length check.

## Decisions recorded here

- **Contract amendment.** §3 and the fixture listed raw paths as `json|csv|zip`, but
  `RAW_MEDIA_TYPES` has four entries; `text/plain` (`.txt`) was missing. The contract, the
  generator (it now requires the four-entry table), the verifier (it builds the allowed set
  from the declared table) and the fixture (fifteen path cases) were amended in this slice.
- **Exact/+1 on real files.** §9 asked for `F` and `J` exact/+1 built only through
  `ArtifactStore::put`, `history::insert_artifact` and `history::complete_candidate`; that
  works, so §9 needed no amendment. In a debug build the `F` pair takes about 11 s and the `J`
  pair about 40 s.

## Verification

- `pinning_controls.rs` (child of the market controls, on real workspaces from the original
  producers), six tests: frozen contract pins and limits; all four families with every
  candidate completed (no file opened before `files`, `Pin` = Σ + 48n, buffers equal the files,
  bytes allocated and hashed equal the distinct file bytes, store unchanged); a path named by a
  raw row and a result row is read and charged once; fourteen refusals at their stage (four
  wrong row shapes and a shared path with another length at `measure`; `F`+1 at `gate` with
  nothing opened; missing file, directory, symlink, one byte shorter, one byte longer, one byte
  changed, and a file that grows or shrinks after the handle's length check, at `files`);
  `F` exact/+1; `J` exact/+1.
- Source mutants, each made one at a time and caught: skip the end-of-file read, allocate
  before the length check, charge every row instead of every distinct path, drop the
  regular-file check, drop the hash comparison.
- Local service suite (with the uncommitted `test = true` flip): 911 passed. `cargo build
  --locked --no-default-features --bin alpha-factor-forge-service` and the service smoke test
  pass.
- These controls also run on Windows in the `cargo-check` job (the desktop binary's tests).
  The first run at `85a94d0` failed there: the test hook shrank the file through an
  append-only handle, which Windows refuses ("Access is denied"), and `FileBinding::byte_len`
  was unused in that build. The hook now opens a write handle to shrink, and the positive test
  sums `byte_len`.
- Fixture `original-input-pinning-v1.json`: 20031 LF bytes, SHA-256 `4480010a…0bd805`; the
  generator reproduces it and the verifier passes (9 recipes, 15 path cases, 12 source facts,
  11 wrong models caught).

## Next

1. Deliver this PR (CI and review).
2. 4b-3b candle pinning (§3 stages `candles`, `occupied_support`; §4 candles), then 4b-3c the
   operation, `finish`, the `Wpin`/`Tpin` guard and `pin_stale` (§6, §9).

## Resolution (added when acted on)

Delivered by [#268](https://github.com/yoyoCadence/AlphaFactorForge/pull/268):

- head `a46a6d3`, base `4ae624f`, normal merge `b3bf3d4` on 2026-12-19, at the expected head
  SHA;
- workflow 49699893786 ran all seven exact-head jobs successfully;
- the automated Codex review of the first head `85a94d0` completed with no findings, and
  the second head only fixed the Windows test hook.

Before the merge, the session that resumed the board reproduced the fixture independently
in a separate worktree at the PR head:

- the generator rewrote 20031 LF bytes, SHA-256 `4480010a…0bd805`, with no diff;
- the verifier passed: 9 recipes, 15 path cases, 12 source facts, 11 wrong models caught.

Next is 4b-3b, candle pinning
([handoff](2026-12-19-p13c4b3b-candle-pinning-v1.md)).

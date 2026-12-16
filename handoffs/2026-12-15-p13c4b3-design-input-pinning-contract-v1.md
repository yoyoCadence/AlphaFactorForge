# Handoff: input pinning contract (P13c-4b-3-design)

Date: 2026-12-15
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-4b3-design
Board item: P13c-4b-3-design
Status: verified locally; delivery pending. Docs and unconsumed data only.

## Summary

The contract freezes how confirmation reads the bytes and candles that the sealed row graph
only names: which rows select them, the limits, a fixed six-stage order with one static
diagnostic, how each file and the candle set is read, what is and is not claimed on Windows
and Linux, the final recheck and the implementation split.
[Contract](../docs/plans/research-original-input-pinning-v1.md).

## Decisions recorded here

- **Budget (option 3).** Yoyo chose on 2026-12-15 ("合併，照方案 3") a limit for each kind of
  input plus a joint limit, measured at contract time. Per pinned file 67108864 bytes (the
  largest fetch cap), raw files 1024 and result artifacts 4096 (the capture limits), candles
  1 to 1000000 at 48 bytes each, joint pinned bytes 268435456. The pinning stage has its own
  budget and adds nothing to the composed consumers' ceilings.
- **Measured result artifacts.** A scratch test on `main` @ `6dc93e5` (never committed) ran the
  real runner on trade-dense data: 32736, 205731 and 1883572 bytes for 240, 2400 and 24000
  candles, about 194 bytes per trade. A 4 MiB limit would refuse such runs above about 50000
  candles; 64 MiB only above about 850000.
- **Order.** `measure` and `gate` read only captured rows; candles before files; occupied
  support is recomputed from the calendar and must equal the pinned timestamps and the stored
  coverage report.
- **Reading.** Candles by dataset with `LIMIT n+1` and no time-range filter; files after a
  regular-file check, a length check on the open handle before allocating, `read_exact` plus
  an end-of-file read, then the hash. `ArtifactStore::read` is never used.
- **Claims.** Only the owned buffers are claimed; nothing about the files or the candle table
  after they are read.
- **Final recheck.** `pin_stale` compares the pinned bindings with the rechecked graph; it runs
  inside the 4d final guard, which also owns the runner handover.

## Verification

- `python3 alpha-factor-forge/scripts/generate-original-input-pinning-v1.py` reproduces the
  same bytes: 19709 LF bytes, SHA-256 `642b9133…a383`.
- `node alpha-factor-forge/scripts/verify-original-input-pinning-v1.cjs` passes: 9 recipes,
  14 path cases, 12 source facts at `6dc93e5`, the committed identity fixture's hash
  reproduced, and 11 wrong models caught. Two hand-tampered fixtures (one number, one path
  verdict) made it fail.

## Next

1. Deliver this PR (CI and review).
2. 4b-3a bounded pinned file reader, then 4b-3b candle pinning, then 4b-3c the operation and
   its recheck (contract §7, §9).

## Resolution (added when acted on)

Delivered by [#267](https://github.com/yoyoCadence/AlphaFactorForge/pull/267), merged
2026-12-16 at Yoyo's word ("合併吧"): head `5257d2f`, merge `4ae624f`, workflow 49473734578
ran seven exact-head jobs, all successful; Codex had no findings.

Amended 2026-12-16 in 4b-3a ([handoff](2026-12-16-p13c4b3a-pinned-file-reader-v1.md)): raw
files take all four media types of `provenance::RAW_MEDIA_TYPES`; `text/plain` (`.txt`) was
missing from §3 and the fixture, which now has fifteen path cases (20031 LF bytes, SHA-256
`4480010a…0bd805`).

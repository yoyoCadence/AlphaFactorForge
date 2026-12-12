# P13c-4b-2c-5b coupled original market+trial corpus v2 and producer controls

Date: 2026-12-12 (UTC+8). Baseline: #259 merge `f6ce913`.
Unconsumed data plus cfg(test) producer controls. No runtime, schema or consumer change.

This supersedes the [v1 corpus](research-original-coupled-trial-corpus-v1.md) for producer work.
The v1 fixture and its scripts stay unchanged and are pinned by v2. §4 (cases and link checks)
and §5 (dynamic originals) of v1 remain binding; this note only records what changed and why.

## 1. Why v1 could not be produced

The v1 positives used the market families' declared spans: 4 bars (BTCUSDT, 1h) and 2 bars
(SPY, 1d). The original campaign start runs `preflight_walk_forward` before any write. It
requires every candidate's walk-forward plan to be `ELIGIBLE`, with `minimumTrainBars` at least
the candidate's signal lookback (22, 10, 34 and 4 here). Under v1 every candidate took the
`candidate_lookback` error path, so the start refused with no admission, attempt or trial row.
There was no genuine batch to couple, and the v1 "NOT_ELIGIBLE admission" in v1 §6 could not exist.

## 2. What v2 changes

**Longer market data.** `marketExtension` appends, after the complete frozen market-source
setup, through the unchanged original producers:

| Step | Row | Content |
| --- | --- | --- |
| `register_instrument` | instrument 4 | a BTCUSDT revision with `listedFrom` 2024-01-01 (the frozen revision has none, and `bind_campaign` requires the binding's `listedAtMs` to equal it) |
| `import_dataset_with_candles` | dataset 3 `crypto-long` | 300 hourly bars ending at the frozen crypto end |
| `import_dataset_with_candles` | dataset 4 `etf-long` | 259 SPY sessions, 2024-01-03 to 2024-12-31, from `fixture-us-v1` minus holidays and suspensions |
| `build_snapshot` | snapshots 8 and 9 | based on `historical-new-instrument-revision` and `etf-versions-declared`, with complete non-blocking coverage |

259 is every session inside the SPY listing window, so it is the hard limit for the ETF case.

**One walk-forward policy.** Both coupled configs and their campaign `samplePolicy` use
`{minimumTrainBars 34, foldValidationBars 4, foldCount 2}`, with `minimumTotalBars` equal to the
dataset's bar count. Every candidate plan is `ELIGIBLE` with two folds.

**Holding allowance 0 for the link cases.** With the frozen allowance of 7, candidate 2
(lookback 34, embargo 41) needs 124 outer-train bars; 259 SPY sessions give only 106. The three
link-check positives set `embargo.holdingAllowanceBars` to 0.

**The allowance is still exercised, both ways.**

| Case | Allowance | Bars | Candidate 2 outer train | Outcome |
| --- | ---: | ---: | --- | --- |
| `crypto-v3-holding-7` (positive) | 7 | 300 BTCUSDT | 131 available, 124 required | `ELIGIBLE`; the start writes a real admission, attempts and batch |
| `etf-holding-7-not-eligible` (`startRefusals`) | 7 | 259 SPY | 106 available, 124 required | `insufficient_train_history`; the preflight refuses before any write |

At allowance 7 every candidate's embargo equals the frozen `expectedWarmup`, so these cases also
check that the original embargo derivation still adds the allowance.

Each coupled case records `configChanges` (dataset and walkForward, plus embargo.holdingAllowanceBars
where it is 0), the
rewritten `campaignDocumentJson` and its `campaignId`, and the recomputed hypotheses. Strategy and
engine hashes are unchanged. Hypothesis (its applicability names the dataset), seeds and split
hashes are recomputed for the new dataset.

## 3. What the real producers added

Running the recipes through the original export/import showed two rows v1 did not list:

- `receipt-conflict` and `origin-divergence` first import the source's genuine export of the same
  batch, which adds the source's receipt for the target batch.
- `origin-divergence` then imports a third registry's history of the same family under
  `coupled-crypto-v3-divergent`, exported with the source's registry ID. Its batch, events and
  receipt keep the third registry's origin (`otherRegistryId` in `exampleInstantiation`), and the
  divergence is recorded against the source.

Both cases still refuse with `conflict_recorded`.

## 4. Producer controls

`discovery_runner/coupled_corpus_controls.rs` (cfg(test)) runs in migrated file-backed owned
workspaces with sibling registries:

- It builds the frozen market setup and the extension, asserting rows, snapshot IDs, status and
  coverage.
- It starts each coupled config through `start_campaign_for_request` and waits for the coordinator.
  The admission row exists; its status is a dynamic original.
- It starts each start refusal the same way and requires the preflight error for the named
  candidate, with every workspace table (runtime bookkeeping included) and every registry row
  unchanged.
- It runs every refusal recipe through `register_batch`, export/import and conflict recording.
  The only non-producer steps are the tampers a recipe names (an admission or attempt link, one
  unrelated batch). Each drops and restores exactly the append-only trigger it needs.
- No candidate executes, so no protected worker, benchmark attestation or Test-seed activity runs.
- It substitutes the actual workspace and registry IDs, recomputes every payload, event, member,
  batch and chain value with the same framing, and compares all rows exactly. Prior market and
  workspace rows must be unchanged; only the trial ledger binding head may move.

A second test pins the 17 source files at `f6ce913` and the 9 fixture packages.

## 5. Artifact and verification

From the repository root:

```sh
python3 alpha-factor-forge/scripts/generate-original-coupled-trial-corpus-v2.py
node alpha-factor-forge/scripts/verify-original-coupled-trial-corpus-v2.cjs
cd alpha-factor-forge/src-tauri && cargo test --locked coupled_corpus
```

The Node verifier imports no product code. It rederives the market extension (dataset hashes,
instrument content hash, snapshot content and IDs, coverage), the campaign IDs, hypotheses, seeds,
`ELIGIBLE` walk-forward reports with folds, payloads, registry rows and every refusal. It also
checks the source pins and packages. These invalid-artifact controls must be caught: the nine
from v1, plus the holding allowance restored, an extension candle dropped, a snapshot ID not
rederived, walk-forward folds dropped, the campaign listing left null, the divergent batch
dropped, the holding-7 positive relaxed to 0, the start refusal relabelled eligible, and the start
refusal dropped. That makes eighteen.

The v1 verifier's split helper re-reads its remainder bound inside the loop. That is harmless at
v1's sizes (at most one extra bar) but wrong at 239 usable bars; the v2 verifier fixes it.

Frozen artifact: 359954 LF bytes, SHA-256
`7ebdbb7f68d7c0a6c5a3c72cf766b65f3fce81aa6ce6f4689715a78f41aa0456`.

## 6. Next

Design-2b, the joint P/P+E/W/C/A/Q/O work contract, consumes this corpus. It must refuse every
case here, with full global validation and no subset or filter.

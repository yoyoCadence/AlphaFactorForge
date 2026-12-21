# Tactical alpha v2 — reproducibility bundle (research only)

See [research handoff](../../2026-12-21-cross-market-tactical-alpha-research-v2.md) for conclusions, definitions and limitations. This is an independent research prototype and is not integrated into AlphaFactorForge's production DSL, trade execution, data ingestion, or release gates. It tests **mechanical breakout variants** plus a separate direct RSV9 event audit; it does not claim to reproduce subjective Elliott-wave or Fibonacci swing anchoring.

## Re-run
Python 3.11+ with numpy and pandas. Public HTTP endpoints may change, reject or throttle requests; read data-provider terms before downloading. Use a clean local directory and do not publish raw/vendor data. Data collectors preserve data locally; public APIs are not vintage archives and revisions may change results. Original normalized input SHA-256s and provenance are in the manifest and two JSONL files. Original Taiwan ZIP was master at the pinned commit; the replay uses the commit URL, so ZIP metadata/path prefix may differ while constituent CSVs should be identical.
```bash
python -m pip install numpy pandas
python bootstrap.py                  # Taiwan archive & benchmark; creates snap/
python snapshots.py                  # 8 CMC top-100 historical snapshots
python download_crypto.py            # initial date-range fetch (NOT sufficient for daily!)
python repair_crypto_daily.py         # repairs coarse sampling with <=600-day daily requests
python repair_crypto_density.py       # repairs low-density records
python download_us.py                # 6 IWM SEC NPORT files, fixed CUSIP samples, current Yahoo resolution
python tw_cohorts.py                 # Taiwan Index Plus review lists
python backtest.py CRYPTO US TW
python diagnostics.py                 # monthly block bootstrap + fixed-horizon RSV9 test
```
Check each collector's logs before trusting results. In the original run all coarse crypto series were repaired; one ID (3519) remained sparse (84.5% density, median gap 1 day). BTC contained 3,184 unique daily rows from 2017-04-15 to 2026-01-01. Missing quote dates are **not** filled when forming signals; running date ranges end at 2025-12-31. For repeat runs do not silently use prior failed US mappings; delete cached metadata to retry and compare coverage. A missing ID is not a zero-return asset, and the universe is not a full delisting-return database. Source data is deliberately excluded from the repository.

## Evidence files
- membership_*.csv: dates, identities, rank/filter or mapping status at activation; Taiwan intentionally uses turnover-rank proxy, and names/metadata do not imply exact sector/size identification. US CUSIPs are sampled independently each year with the same deterministic hash seed. Crypto historical ranks by stable CMC ID, not ticker.
- result_*.json: full and independent early/later cash-reset simulations, benchmarks, event aggregates, stress tests. Returns are **fractions** (1.0 = +100%); periods include full cash-reset split, not a previously unseen holdout. "unique_with_data" counts the entire panel with valid prices (Taiwan archive), not selected universe; selected unique counts are in "unique_eligible". "avg_days" uses session count.
- diagnostics.json: 5,000 month-block bootstrap draws on complete 10-day excess returns (descriptive, no multiplicity correction), direct exact-zero/<=5 RSV9 event returns, with missing-horizon counts and stress.
- manifest.json: source URLs, selected SEC NPORT accession metadata, index review IDs/codes, raw file hashes, and aggregate normalized folder hashes. The latter hash sorted JSON mapping relative paths to per-file SHA256, using compact separators. 
- provenance_us.jsonl / provenance_crypto.jsonl: per-ID resolution, raw and normalized hashes including daily repair chunk dates. Crypto absent quotes explicitly recorded. For original fetch use historical API path and epoch start/end parameters in these records; repaired chunks use interval=daily and convertId=2781.
- Output NAV/trade/event files are produced locally, intentionally excluded from repo. Reproducibility requires matching vendor data vintages and hashes. No live integration or actual deployment.

## Interpretation rules
Accumulate monthly contributions by buying normalized NAV units on first available observation each month (zero additional ETF subscription fee); not an independent cash-flow-by-position fill engine. ETF benchmark QQQ/SPY/IWM adjusted close; TW0050 price only (unadjusted, excludes dividend), BTC quoted USD. Comparison across markets is not synchronized time period, investor FX/tax/risk, nor an allocation proposal. Costs modeled per leg; real market impact, auction fills, dividends on TW, taxes, liquidity availability/withdrawals, exchange failures, corporate actions, capacity, and currency conversion remain unresolved. Use independently licensed point-in-time price+delist data to confirm results before any money.

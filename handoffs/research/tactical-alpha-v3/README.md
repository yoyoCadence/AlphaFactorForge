# Tactical alpha v3 reproducibility bundle
Research-only. See [handoff](../../2026-12-22-cross-market-tactical-alpha-research-v3.md). This continues PR #283 without modifying its files or production AlphaFactorForge code. No financial execution, no API keys. Model results are fractions (0.10 = +10%).
## Repeat
Python 3.12, pandas 2.2.3, numpy 2.3.5. Collectors download public vendor data locally; access may be blocked or revised. Confirm terms before retrieval. Do not redistribute raw vendor quotes. Data through 2026-11-30 only for evaluations; CMC snapshots and quote resolution retrieved 2026-12-22. Future runs must compare provenance and missingness.
```bash
# from this directory, after checking out repository and fetching prior v2 branch
mkdir -p v2 out data/crypto data/venue data/us data/tw data/twadj
git show a69622281310e7dc09e214f4b3ec3d8489f99bf9:handoffs/research/tactical-alpha-v2/membership_US.csv > v2/membership_US.csv
git show a69622281310e7dc09e214f4b3ec3d8489f99bf9:handoffs/research/tactical-alpha-v2/membership_CRYPTO.csv > v2/membership_CRYPTO.csv
python -m pip install pandas==2.2.3 numpy==2.3.5
python collect_crypto.py
python collect_us.py
python collect_tw.py
python collect_tw_adjusted.py
python -m unittest -v test_validate
python validate.py US CMC VENUE TW
python extra_diagnostics.py
python sector_diagnostic.py
python paper_scan.py --market US --asof 2026-11-30
```
The v2 seeds are pinned to the exact prior commit (see manifest SHA256); if the commit is absent, fetch branch research/tactical-alpha-pit-v2-20261221 or retrieve membership files from PR #283. No duplicate v2 files included. CMC collector downloads 2026 annual/quarter snapshots and daily USD OHLCV, plus Binance venue daily USDT, with archive fallback for invalid pairs, no automatic token migration. TW collector verifies official response date; dated quotes for 499 weekdays (market holidays return no table); official session calendar and 0050 adjusted benchmark reconciled. Current Yahoo mapping/sector metadata are not frozen PIT metadata; split mismatch/unknown assets excluded and denominator retained. TW Yahoo adjusted close scaled to official OHLC; raw turnover and share volume used. Initial NAV is 100k in local currency (TWD for TW, USD/USDT elsewhere); capacity at 1% lagged median dollar turnover excludes market-impact and execution complexity.
Run diagnostics after all four markets finish. Data files and additional derived outputs under data/ and out/ not all committed; representative result JSON, full cohort audits, provenance, and primary trade/NAV traces retained. Output coverage includes earlier annual cohorts for venue simulations because same panel supports both dates. PREREG.md was written before computing 2026 returns; not externally timestamp-registered and not a truly prospective live test. PAPER_PROTOCOL.md sets future trial policy; scanner is offline historical, never executes trades.

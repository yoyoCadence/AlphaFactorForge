# 2026-12-21 — Cross-market tactical alpha research v2

**Status: exploratory / not production-ready / no capital deployment.** Follow-up to [v1 archive PR #281](https://github.com/yoyoCadence/AlphaFactorForge/pull/281). User requested historical small/mid/cyclical Taiwan, Russell 2000 US, and historical top-100 crypto including failures; volume, volatility and market-regime conditioning. This advances that request with actual historical cohorts and calculations but is **not a complete bias-free universe**. Do not treat the best historical result as a validated trading rule.

## 1. Universe and sources

| Market | Rule as of historical date | Backtest | Coverage |
|---|---|---|---|
| Taiwan | 16 quarterly cohorts; prior 60-session median turnover ranks 51–250; union additions/removals/reserves in most recent Taiwan Index Plus Mid-Cap 100 review; four-digit code filter, turnover >= NT$10m, 50 observations; prior last quote required for turnover selection | 2017–2020 | 504 distinct selected, 205–214/cohort; 979 archive series processed. Archive available through 2020 for tested range; incomplete delisted & OTC history, incomplete corporate-action adjustment. Not true market-cap ranks. |
| US | SEC IWM NPORT as of Dec 31 2019–2024; domestic USD positive equity holdings, valid CUSIP; deterministic SHA256('IWM-PIT-v2:'+CUSIP) order first 100 each; activate following Mar 1 after publication | 2020-03 to 2025-12 | 181 distinct sampled; **102 valid price-data mappings** (56.4%); 55–80/100 per year. No backfill or replacement for failures; current CUSIP-to-ticker resolution risks survival/identity bias. Not full Russell 2000 holdings. |
| Crypto | CMC eight historical top 100 snapshots (2017-12-31, 2018-12-30, 2019-12-29, 2020-12-27, 2022-01-02, 2023-01-01, 2023-12-31, 2024-12-29); effective next day, stable/wrapped/liquid-staking tags/symbols removed | 2018–2025 | 308 unique historical IDs; 288 eligible, **264 valid data files**. The raw top 100 includes old failures: BCC 1513 no retrievable series, LUNA/LUNC 4172, FTT 4195 and UST 7129 histories retrieved (UST excluded by stablecoin rule). Tag metadata may be revised. No full delist settlement. |

Source files, precise SEC URLs, calendar and per-ID mapping/failure records: [reproducibility bundle](research/tactical-alpha-v2/README.md). Raw historical prices not redistributed. Taiwan source [archive](https://github.com/taiwanan/TW_Stock_Exchange_Crawler/tree/e1ba4ef5068c54b43f432be01ea449308a21d68e/tse_trading_raw_data), [TIP historical reviews](https://taiwanindex.com.tw/news/169); US source [SEC NPORT IWM example](https://www.sec.gov/Archives/edgar/data/1100663/000175272425043851/primary_doc.xml), [Yahoo Finance](https://finance.yahoo.com/); crypto [CMC 2017 snapshot](https://coinmarketcap.com/historical/20171231/), [CMC 2022 snapshot](https://coinmarketcap.com/historical/20220102/); ETF benchmark [adjusted close archive](https://github.com/manisahni/marketdata/blob/main/daily_adjclose.csv). Public data provenance is not upstream quality certification.

Data-quality correction: CMC wide intervals returned coarse sampling; first exploratory run was **discarded**. 114 coarse series and 51 sparse series re-requested in <=600-day daily chunks; remaining series median daily cadence, one sparse ID 3519 at 84.5% density. Do not use uncorrected long-range CMC responses as daily bars. 4172 close 82.239549 (2022-05-01) to 0.000215 (2022-05-15); FTT 25.873477 (2022-11-01) to 1.835913 (2022-11-15). These examples demonstrate the inclusion of actual failed assets, NOT complete failure coverage.

## 2. Rules
- Long-only, no leverage; day t signal at close; next available scheduled session close execution if valid quote; rank by past 20-session return, up to five simultaneous holdings, each new slot 1/5 NAV capped by cash. No signal if malformed OHLC or invalid volume, lagged 20-day median dollar turnover < US$1m or NT$10m (Taiwan).
- Base: close above prior 20 closing-price maximum, MA100, and positive 20-session return. Weak: 180-session return negative. Volume: current volume >=1.5x prior 20-session mean; crypto uses reported daily USD volume (turnover, not base-token units), which can co-move mechanically with price. Highvol: 20-session realized daily-return std > preceding 120-session median. Bull: market benchmark above MA200 (IWM/0050/BTC). Test same core rule and filters in all three markets.
- Exit next session close after close below prior 10-session closing minimum, MA100, prior universe/liquidity failure, or 20 sessions elapsed. Quotes missing: stale mark up to five sessions, then -100% stress writeoff; compare alternative stale-mark policy. Neither is a vendor delisting return. Open positions marked to final close, not all liquidated.
- One-way base costs: TW buy 0.1425%, sell 0.4425%; US 0.1%, crypto 0.2% each side; stress TW 0.6%, US/crypto 0.5% each side. These are modeled assumptions, not individualized fee quotes. Market impact and exchange-level tradeability unmodeled; no FX, interest, investor tax. US adjusted OHLC, TW unadjusted; benchmark QQQ/SPY/IWM adjusted close, 0050 price-only (not total return), BTC USD quote. DCA buys units of each strategy/benchmark NAV at each month's first available close, equal cash contribution and final mark, no subscription costs; MDD calculated on strategy NAV rather than DCA cash balance. Benchmark currency conversion unmodeled.
- Independent 10/20-session fixed-horizon event study uses base signal and next session close, de-clusters within asset / 20 sessions, paired market benchmark excess, approximate round-trip fees. Missing target close not imputed; report missing count and -100% sensitivity. Correlated assets and periods mean event counts are not independent draws. Additional exact-zero and <=5 RSV9 (intraday high/low over 9 sessions) entry with same liquidity/universe rules, no breakout restriction, fixed exit horizons. Neither subjective wave counting nor Fibonacci swing anchoring was modeled; this isolates mechanically testable signals.

## 3. Actual results: full period DCA return (%)

| Strategy | Taiwan | US | Crypto |
|---|---:|---:|---:|
| 0050 / QQQ / QQQ | 46.5 | 77.1 | 126.7 |
| SPY (US / crypto only) | — | 63.5 | 91.8 |
| IWM / BTC same market | — | 33.7 | 479.4 |
| Base | 30.5 | 50.0 | 1885.4 |
| Weak | -18.0 | -16.0 | 725.4 |
| Volume | 48.3 | 138.0 | 1725.8 |
| Highvol | 5.4 | 70.0 | 1638.5 |
| Bull | 5.6 | 34.5 | 899.2 |
| Weak + volume | -20.2 | 7.7 | 1213.9 |
| Volume + bull | 11.8 | 53.0 | 446.8 |
| Highvol + volume | 0.6 | 47.0 | 768.3 |

| Candidate | CAGR / NAV MDD | Closed trades / win % | Early DCA vs benchmark | Later DCA vs benchmark | high cost DCA | remove top trade-return-sum name DCA |
|---|---|---|---|---|---:|---:|
| TW volume | 8.3% / -48.0% | 351 / 36.2% | -0.5% vs -5.8% | 49.0% vs 40.5% | 21.1% | 25.7% (2478) |
| US volume | 29.9% / -26.7% | 434 / 44.7% | 38.9% vs 42.7% QQQ | 65.1% vs 23.1% QQQ | 61.0% | 82.2% (RKLB) |
| Crypto weak + volume | 51.2% / -58.6% | 453 / 42.6% | 1072.4% vs 254.4% BTC | 70.5% vs 16.0% BTC | 758.5% | 777.4% (LRC) |

Early/later reset to cash in 2019 (TW), 2024-03 (US), 2024-01 (crypto). Later is an internal time split **not untouched holdout**. US higher costs erase outperformance against QQQ over full period. TW price-only benchmark understates total return; volume result is fragile; stale mark alternative yields 101.8% vs 48.3% writeoff case, highlighting unresolved data. Crypto base -91.8% drawdown despite full-period DCA 1885.4%; no leverage does not mean low risk. Weak + volume lowers MDD relative to other tested crypto variants but -58.6% is severe. Crypto daily/venue quote methodology, early cohorts, fat-tail returns, exchange/capacity risk and excluded assets create uncertainty.

## 4. Event diagnostics: mean 10-session returns after costs and paired excess
| Market condition | TW n / excess | US n / excess | Crypto n / excess |
|---|---|---|---|
| all breakout | 4070 / -0.66% | 1575 / -0.03% | 3767 / +1.94% |
| volume | 2592 / -0.81% | 430 / +0.83% | 1928 / +1.91% |
| no volume | 1478 / -0.39% | 1145 / -0.36% | 1839 / +1.96% |
| weak | 1039 / -1.09% | 472 / -0.89% | 1554 / +1.14% |
| non-weak | 3031 / -0.51% | 1103 / +0.33% | 2213 / +2.50% |
| high volatility | 1644 / -0.53% | 751 / +0.17% | 1824 / +2.50% |
| low volatility | 2426 / -0.75% | 824 / -0.22% | 1943 / +1.41% |
| bull | 3050 / -0.79% | 1189 / -0.07% | 2895 / +2.50% |
| bear | 1020 / -0.26% | 386 / +0.09% | 872 / +0.06% |
| weak + volume | 679 / -1.23% | 130 / +0.02% | 834 / +1.34% |

Volume minus no-volume mean excess (5000 month-block resamples, descriptive 95% percentile range): TW -0.43 pp [-0.84,-0.01]; US +1.19 pp [-0.18,+2.69]; crypto -0.06 pp [-1.99,+1.76]. US positive point estimate, uncertainty crosses zero; no proven universal volume factor. Within TW, cycle-code proxy n=962 mean -0.29% and excess -0.91%; other n=3108 mean +0.12%, excess -0.58%. Code proxy is not verified industry taxonomy. Crypto weak+volume portfolio higher risk-adjusted historical outcome does NOT mean weakness predicts stronger per-event return: ordinary nonweak breakouts had higher mean excess. Path, exposure, portfolio ranking and volatility matter. Large outlier examples LRC, ZEC, CHZ and LUNC included; remove-one sensitivity is exploratory after looking, not independent proof.

### RSV9 zero: directly test the friend's high-win claim
| Market | 10-day complete events | Win / after-cost mean / excess | 20-day win / mean |
|---|---:|---|---|
| TW | 3347 | 46.2% / -0.47% / -0.92% | 49.1% / +0.56% |
| US | 257 | 44.7% / +0.13% / -0.33% | 46.7% / +0.80% |
| Crypto | 760 | 40.1% / -3.96% / -3.30% | 40.5% / -2.61% |

RSV9 <=5: 10-day winners TW 44.1%, US 49.8%, crypto 45.3%. Exact-zero n excludes missing horizon quotes (5/0/2). RSV formula uses 9-day rolling intraday high/low, threshold exact within numerical tolerance, next-close execution. Different exit definitions/holding windows and friend-specific discretionary filters can change win rate; **no evidence here supports an 80–90% unconditional edge under these definitions**. Do not conflate this with a full replication of the friend's unspecified rules.

## 5. Decision and gate
1. Prioritize US volume breakout as an investigation lead, not a trade signal: secure full historic universe with delist returns and ticker identity, reconstruct monthly/quarterly constituent history, adjusted OHLCV and auction/slippage simulation. Retest unchanged on held-out periods/cohorts against QQQ and IWM, with factor/sector/market exposure and equal-risk comparison.
2. Crypto weak + volume is the only weak-asset candidate warranting continued research in these samples. Secure venue-specific quote+liquidity histories, actual listing/retirement/settlement, token contract/id migration, wash-trade-quality flags, more frequent PIT membership and execution reality. Test missed historical failures and multi-asset exclusions, compounded risk, tail/capacity. Do not fund based on this test.
3. Taiwan result does not justify active execution. Upgrade to official TWSE/TPEX point-in-time security master, industry/cap and total-return series (including dividends, rights, splits/delisting) and rerun. Ex-ante sector definitions rather than code prefix. 
4. Pre-register definitions including alternate actual RSV/fibonacci/confirmed swing rules and objective exclusions before next holdout. Establish net, risk-budgeted alpha after costs and benchmark-relative uncertainty rather than optimize historical CAGR. Report negative and null findings. No production changes, no task-board edits, no Morrow migration.

This version is a research reproducibility bundle, not a complete investing/market data system. Maturity gate remains **NOT PASSED**.

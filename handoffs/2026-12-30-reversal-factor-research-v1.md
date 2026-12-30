# Handoff: reversal factor research (RESEARCH-REVERSAL-001)

Date: 2026-12-30
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `7e7799f`
Status: US and crypto finished, nothing passed. Taiwan waits for data after 2021-04 for its one out-of-sample run.

## Summary

- The question: after a large fall, can oversold signals (RSV), moving-average deduction and turns, Fibonacci levels or Elliott
  waves tell which stock or coin will recover? The report is in [REPORT.md](research/reversal-v1/REPORT.md) (Chinese).
- 21,762 strategies were tried on Train in three markets. Ten were frozen before the out-of-sample data was opened. The two for
  the US and the four for crypto all failed. The four for Taiwan are not judged yet.
- No strategy goes to paper trading. There is no product change, no order, and Muse was only read.

## Decisions

- **Peers, not the market.** A signal is compared with other names that fell as much on the same day. Against the market, any
  signal that fires on a rebound day looks good.
- **Names of that day.** The universes contain companies that went bankrupt and coins that were delisted. With today's survivors
  only, one losing crypto rule improves from -27.9% to -0.9% a year.
- **Own scripts.** The engine backtests one instrument at a time. The scripts agree with it trade by trade where both can
  express the rule (154 trades). Strategy Discovery with Gate v2 also refused all 40 candidates it can express.
- **Raw prices stay out of the repository**: most may not be redistributed. The folder's README has sources and hashes.
- **Rules for stopping a paper trade** are fixed now, in section 8 of the report, before Taiwan is opened.

## Where things are

Everything is in `handoffs/research/reversal-v1/`; its [README](research/reversal-v1/README.md) lists the files and the commands.
`PREREG.md` and `AMENDMENTS.md` were committed before the results they govern (`f407cc5`, `7dd5067`, `f712ccf`; first
out-of-sample results `3035235`). Do not edit them.

## Verification

- `test_research.py`: a turning point is known only on the bar that confirms it; deleting the future changes nothing in 35
  factors on five panels; the engine equals a slow reference; a planted effect is found; the index benchmarks fill like the strategies.
- `crosscheck.py`: 24 of 24 cases equal to the TypeScript engine, largest difference 7e-16.
- The frozen files' hashes match the code of `f712ccf`. Since then only the index benchmarks in `oos.py` changed.
- The review of #351 found two errors: the small-cap universe left out companies that joined the S&P 500 later, and the index
  benchmarks of crypto and Taiwan filled a day's session later than the strategies. Both are fixed and rerun with the same frozen
  strategies. No verdict changed; before and after are in section 9 of the report.
- `download_binance.py` was run for six pairs and gave the same files and rows as the data used.

## Risks

- The crypto out-of-sample period was seen by earlier studies of other questions. It is not entirely unseen.
- The Taiwan archive has no company delisted before 2020-04, so its Train and Validation results are too good.
- Ablation, survivors and pooled tables were made after the out-of-sample run. They explain, they do not promote.
- All segments of US and crypto are used up for these questions. A new idea needs data after 2026-12.

## Required Action / Decision

None for this pull request.

## Next Suggested Step

RESEARCH-REVERSAL-TW-001 in the Backlog: official Taiwan prices for 2020-10 to 2026-11, then one run of `oos.py`.

## Resolution (added when acted on)

Delivered by [#351](https://github.com/yoyoCadence/AlphaFactorForge/pull/351): head `ccc2b941844a6388c380643c4de1108cdcd57871`, merge `d022ed527744771caa1b83ff444ac6adf2916507`, workflow 52667762750. All 14 jobs passed on that head.

Taiwan, tried on 2026-12-30: `www.twse.com.tw` was opened for the cloud session and answered a handful of requests, then refused
them all with HTTP 307 and a security page. Nothing was downloaded and it is not worked around. FinMind (`api.finmindtrade.com`)
lists the delisted companies and marks ex-dividend days so that the same adjustment as in Train applies (`spread` is 0 while the
close moved). Without an account its limit is counted per address and was used up after four requests. One request a stock gives the
whole history, so about 1,050 requests are enough with a free token. Two traps for whoever builds the panel: a stock that moved
from the OTC or the emerging board keeps its older prices under the same code and must count only from the day it was listed on the
exchange, and days without a price are zeros.

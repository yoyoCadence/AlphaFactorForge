# Handoff: warn about splits, refuse them in new runs (RAW-SPLIT-GUARD-001)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `d3f6dfc`
Status: delivered by #338

## Why

After a split the price is a fraction of the day before, and nobody lost money. The backtest counted it as a loss of 75%
or more, without a warning. The P18 design found this for Taiwan ETFs. It is wider: Binance keeps the symbol when a token
is redenominated, so archive files contain such steps too.

Net return in Validation with the program before this change, three moving-average strategies on real daily bars:

| Market | What happened | Net return |
| --- | --- | --- |
| COCOSUSDT | 1,000 tokens became one, 2021-01-23 | +164,164%, +157,485%, −17% |
| DREPUSDT | 100 became one, 2021-04-02 | +25,637% to +51,885% |
| QUICKUSDT | one became 1,000, 2023-07-21 | −99.9% in all three |

The gate rejected all of them, and six more with hourly bars. So no such strategy had passed, but a good one could be
rejected, and every number on screen was wrong.

## What changed

- One rule, in TypeScript and Rust with shared cases: the open differs from the close before it by a factor of 1.6 or
  more, and the bars are at most 30 days apart.
- The import preview, the dataset section and the backtest result show a warning.
- `discovery.start`, `campaign.start` and `evaluation.run` refuse such a dataset before anything is written.
- [Contract §8](../docs/market-data-quality-contract.md) has the rule, its reasons and what it cannot find.

## Decisions made here

- **One limit, 1.6.** In 71,887 daily steps of 65 random Binance markets, the largest real one was 1.28. Three others were
  100 or more, all redenominations. ETFs can fall 30% overnight, so a limit of 1.4 would refuse real crashes.
- **Agent evaluations are refused, not only warned about.** The proposal said "warn". An evaluation is a discovery run and
  counts as a trial, so a warning would still spend the trial on a wrong number.
- **Only bars before any possible Test bar decide.** The refusal therefore says nothing about Test.
- **The known splits of the ETF importers are not used.** They are in the import report but not in the workspace.
  Storing them needs a schema change.

## Verification

- 11 shared cases, four with the prices of real markets, pass in both languages.
- All 15 evaluations of the real markets are now refused, with the day and both prices.
- A run is refused for a jump at bar 1, 150 and 191 of 240, and nothing is written. At bar 192, the first possible Test
  bar, it runs and says nothing about the jump.
- 26 deliberate faults are caught.
- 1,009 Rust backend tests, 346 library tests, 1,739 unit tests and 165 browser tests pass. The headless service builds
  without warnings.

## Risks

- A real move of 60% between two bars is refused too. Volatility funds had such nights. The way out is to import only the
  bars on one side.
- Splits smaller than 8:5, such as 3:2, are not found.
- Results stored before this change are not marked.
- `campaign.start` refuses as well. The P13c work is not touched, and its datasets (BTC, ETH) have no such step.

## Next

Prices adjusted for splits would solve it, instead of only stopping it. The P18 kernel can do that once runs use it.

## Resolution

Delivered by [#338](https://github.com/yoyoCadence/AlphaFactorForge/pull/338): head `d661aa08186c0b832570a1059679854eeab09abe`, merge `d16a02e8e500b5068cc1537d3427ffa20c8bcb4f`, workflow 51527983538.
All jobs passed on that head; Codex did not review it: over its usage limit.

# Handoff: crypto data that a campaign accepts (AGENT-API-3b)

Date: 2026-12-30
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `a576747`
Status: delivered by #349

## Summary

- An agent can now go from nothing to a finished campaign on real BTC and ETH data, by following `docs/agent-api.md`.
- Before, every campaign refused what `market.fetch` had downloaded: nobody had confirmed the costs or the listing date.
  The maintainer did both in #345.
- The document has a new section, "Run a campaign".

## Decisions

- **The agent confirms nothing itself.** `market.fetch` registers the two committed settings files, and only if the
  workspace has no listing date. An existing date stays, even a different one.
- **The snapshot's cost label is `crypto-spot-commission-slippage-v1`**, the entry of the cost catalog in #326. It names
  the model and holds no numbers; those are in each campaign.
- **So a campaign on Binance data must assume at least `feePct` 0.1 and `slipPct` 0.02** (B5). Without this rule an agent
  could freeze a campaign with no costs at all under a label that says "confirmed". Higher is allowed, for the check with
  twice the slippage. `discovery.start` and `evaluation.run` stay free.
- **The app is unchanged.** Its download form still confirms no costs, so its snapshots serve no campaign.
- **`market.fetch` returns the snapshot it made.** It used to return the newest one of the dataset, which could be one
  made by the app.

## Where things are

- `src-tauri/src/market/crypto_listing.rs`: `register_confirmed` and the committed files, which are part of the program.
- `src-tauri/src/market/download.rs`: the cost label is an argument now, and the result carries the snapshot.
- `src-tauri/src/runtime/agent_market.rs`: the label and the two lowest costs. A test compares them with
  `docs/research-costs-v1.md`.
- `src-tauri/src/runtime/agent_cli.rs`: the B5 rule and the new section of the document.
- `src-tauri/src/runtime/agent_examples.rs`: the examples now use the confirmed costs and date.

## Verification

- 1,049 backend, 346 library and 7 real-program tests pass, the headless build has no warnings, and the format check passes.
- 15 of 15 deliberate faults in the new code are caught; one of them only after a test was extended.
- Ways around the cost rule, tried with the real program and all refused: other costs in the strategy than in the
  benchmark, a second strategy without costs, a sweep over the costs, and another or misspelled instrument.
- With the headless program and the real archive: BTCUSDT and ETHUSDT 1h for all of 2025, 8,760 of 8,760 bars each in
  about eight seconds each. The documented examples then ran through preview, freeze, start and admission: `ELIGIBLE`, four
  candidates, none passed the Gate. The same start with `feePct` 0.05 was refused.
- The app's and the agent's downloads of the same days, in turns: each gets its own snapshot.
- August 2017: the days before the listing no longer count as missing.

## Risks

- **A daily bar of 2017-08-17 is no full day, so 1d data has to start on 2017-08-18.** The answer has no snapshot then, and
  the description of the field says why.
- The listing date is new to a workspace that an older build used, so the same days get a second snapshot there. The old
  one stays readable and still serves no campaign.
- The same days in another workspace give the same `datasetHash` but another `snapshotId`, and so another `campaignId`,
  because a snapshot records when it was downloaded. In one workspace, a repeated download gives the same snapshot.
- `api.binance.com` (about the last two days) is blocked here and was not tried.

## Required Action / Decision

**TW ETF: now or later?** Recommended: later. What is missing:

- The settings cover 2025 only: 243 daily bars, of which Validation gets 48. The Gate wants 30 closed trades in
  Validation, so practically nothing can pass.
- More years help slowly, because Validation is a fifth of the data. A strategy with 12 trades a year needs more than 12
  years. 0050, 0056 and 006208 are old enough. 00713 (2017) needs about 16 trades a year, 00878 (2020) about 23.
- It would take: calendars, dividends, splits and halts of all those years with evidence, confirmed by the maintainer;
  `api.finmindtrade.com` and `www.twse.com.tw` allowed in the agent's environment; and downloads of more than 31 days,
  since each one makes a dataset of its own today.
- The minimum commission of NT$20 in the settings is not verified. Below about NT$50,000 per order it counts more than the
  rate.

Proposal, not done: give the app's download form the same confirmed values, so that its data serves a campaign too.

## Next Suggested Step

Run a real campaign on the BTC and ETH data, with a hypothesis from the maintainer.

## Resolution (added when acted on)

Delivered by [#349](https://github.com/yoyoCadence/AlphaFactorForge/pull/349): head `91f41b22474824f17788f2e5612682a8802a0f97`, merge `886ea118560dda9b6d94ddfc7493e5d873016730`, workflow 52652718904.
All jobs passed on that head; the Codex review of the first head had no findings, and only documents changed after it.

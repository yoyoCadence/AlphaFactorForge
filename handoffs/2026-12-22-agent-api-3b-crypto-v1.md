# Handoff: market commands for agents, crypto (AGENT-API-3b, first part)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `e2638cd`
Status: delivered by #317

## Why

An agent could evaluate a strategy, but had to bring its own candles or know the separate `fetch` subcommand.
AGENT-API-3b was blocked as a whole. Its crypto part needs no operator settings since PARITY-002, so it can go
first.

## What changed

Three commands in the catalog, and so three MCP tools:

- `market.instrument.list`: what can be downloaded (BTCUSDT, ETHUSDT) and what is registered.
- `market.fetch`: one range of days from Binance as a dataset. It says which bars are missing, which files were
  refused and whether files disagreed.
- `market.snapshot.list`: the snapshots, and whether a campaign may use each.

`src-tauri/src/runtime/agent_market.rs` holds all three. The download is the app's own (`market/download.rs`),
which the headless build now also compiles.

## Decisions

- An agent cannot name a cost model or a listing date. A payload that tries is refused. So these snapshots
  stay `degraded`, and a campaign refuses them. The first download registers the instrument without a listing
  date, lot size or price step, as the app and the `fetch` subcommand already did.
- `market.fetch` is idempotent by content: the same range again asks for no stored file and gives the same
  dataset and snapshot.
- A failed connection is `Busy` and retryable; HTTP 403 or 451 is not. The message names the host, and for
  `api.binance.com` says that a range that ended two days ago does not need it.
- No other host is used, not even Binance's own storage host. A second source would be a new decision.

## Remaining

- `data.binance.vision` is not allowed in the agent environment yet (N1, decided 2026-12-08). Until then
  `market.fetch` says so.
- TW ETF, and crypto data that a campaign accepts: both need settings that the maintainer commits.
- A later, longer download can show bars that were Test in an earlier dataset. That already holds for imports;
  ABC-07 has the ledger for it.

## Verification

- 992 Rust and 1,681 unit tests pass; the screens did not change
- With the real archive: BTCUSDT 1h for all of 2025 gave 8,760 of 8,760 bars from 24 files in about five
  seconds. The example strategy then saved and evaluated on it. The files came from the storage host behind
  `data.binance.vision`, through a temporary test that is not in the repo, because this environment blocks the
  usual host. One file was compared with the repo's fixture and is identical.
- Not tried: `api.binance.com`.
- 12 deliberate faults, each caught.

## Resolution (added when acted on)

Delivered by [#317](https://github.com/yoyoCadence/AlphaFactorForge/pull/317): head `850c93b1ddbecef85e3479da0515bc48b010b717`, merge `c311879b1dc00fef0905b155261e97d189c236fa`, workflow 51173097720.
All jobs passed on that head; the Codex review had no findings.

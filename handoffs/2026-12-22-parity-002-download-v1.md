# Handoff: download candles in the app (PARITY-002)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2b3e3f3`
Status: delivered by #314

## What changed

- The dataset section has 「從 Binance 下載」: BTCUSDT or ETHUSDT, 15m, 1h, 4h or 1d, and a range of UTC days.
  It shows the progress, can be cancelled, and says how many bars came and which are missing.
- It uses the retrieval that `alpha-factor-forge-service fetch` has used since P07: the same checks, the same
  evidence, the same snapshot. Nothing about them changed.
- That retrieval no longer holds the database during a request. Otherwise the app would stand still for the
  length of a download.

## Where things are

- `src-tauri/src/market/download.rs`: one download at a time, progress, cancelling, and the short result.
- `src-tauri/src/market/ingest.rs`: takes the connection step by step. `market/fetch.rs`: `retrieve` is what
  the command line and the app share.
- `src-tauri/src/commands/market_commands.rs`: `download_candles`, `get_download_progress`,
  `cancel_download`.
- `src/components/DownloadPanel.tsx` and `src/services/candleDownload.ts`: the form and its wording.

## Decisions

- The page does not switch to the new dataset by itself. A download takes a while, and a switch would drop
  the result the user is looking at. A button offers it.
- Only while the app owns the workspace. In background mode the command says to leave it first. The other
  way round, background mode is refused during a download.
- The range starts at 2017-08-18, the first whole day of both pairs. An earlier start would cost about 60
  requests for each month without data.
- The snapshot stays `degraded`, as with `fetch` without `--cost-profile`: nobody confirmed a cost model.
- A downloaded dataset cannot be deleted, because its evidence refers to it. The form says so.

## Remaining

- **Not tried against the real Binance.** The agent's network does not allow its hosts. The tests use real
  Binance files from `fixtures/binance/`. The first real download is the maintainer's to try.
- Other pairs, exchanges and ETFs. The command line has the ETF sources.
- After a reload of the page, a running download goes on, but the form does not show it.

## Verification

- 980 Rust, 1,681 unit and 153 E2E tests pass, 12 of them unit, 7 Rust and 4 E2E tests for this. The Rust
  ones also pass when open files cannot be removed, as on Windows.
- 26 deliberate faults, each caught; the tests were extended for two of them.
- Not covered by a test: that background mode and a download refuse each other. Those are two short checks in
  the desktop's commands.

- Review of the PR found that a cancel during the last file was ignored: nothing asked again before the
  import. It is asked now, after the file is stored.

## Resolution (added when acted on)

Delivered by [#314](https://github.com/yoyoCadence/AlphaFactorForge/pull/314): head `b41e029eeb1002e365124daefdf1f164a959bde6`, merge `76ede3548ce49df7b40e3b3f8fa711dfc230b098`, workflow 51122854136.
All jobs passed on that head; the Codex review's one finding, a cancel during the last file, was fixed in the PR.

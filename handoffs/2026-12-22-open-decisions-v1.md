# Handoff: decisions that the open board items wait for

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `0a23a91`
Status: answered 2026-12-23; see Resolution

## Summary

Every open item on the board that needed no decision is done, apart from the phases of the plan. The items below each
need one. Each has a recommendation, so "as recommended" with the numbers is enough of an answer.

## Required Action / Decision

### Results that can mislead

1. **EXECUTION-TIMING-DECISION-001: when does an order fill by default?** Today at the close of the bar that gave
   the signal, which nobody can trade exactly.
   - Recommended: new strategies fill at the next bar's open. Saved strategies keep their setting.
   - Size of the effect: for BTCUSDT 1h in 2025 almost none. The next open differs from the close by 1.6 basis
     points at most, and by 0 in the median (8,760 bars). For ETFs, which gap overnight, it was not measured and is
     likely to matter.
2. **DECISION-ZERO-TRADE-001: what if a candidate never trades?** Today it fails the whole run, so one bad candidate
   ends a sweep.
   - Recommended: store it as rejected with the reason "no trades", and go on. This needs new versions of the
     Random Entry, Gate and record contracts.
3. **INTERVAL-CONTRACT-001 with METRIC-ANNUALIZATION-001: how are returns annualized?** An unknown interval counts as
   daily, and missing bars count as time that did not pass.
   - Recommended: refuse unknown intervals, as the market data code already does. Keep counting bars, because the
     app already warns about missing ones.
4. **BENCH-RANDOM-CONTRACT-001: random benchmark for strategies that are nearly always in the market.** It drops 6.5%
   of the trades at 95% exposure, and none at 50%.
   - Recommended: change nothing now, and fix it with the next Gate version, which item 2 needs anyway.

### Data for campaigns

5. **AGENT-API-3b: confirmed settings.** Campaigns refuse data whose costs, listing date or corporate actions nobody
   has confirmed. An agent must not confirm them.
   - Needed from the maintainer: a settings file like `alpha-factor-forge/config/tw-etf-2025.example.json` with
     checked values, and for BTC and ETH a cost profile and a listing date. Evaluations work without them.

### The app

6. **UX-LAYOUT-001: the mouse wheel over the chart.** It zooms, so the page stops scrolling there.
   - Recommended: the wheel scrolls the page, and Ctrl or Cmd with the wheel zooms. No tabs, since the run bar
     already stays in view.
7. **FONT-OFFLINE-001: fonts.** The app's security rules block Google Fonts, so every skin shows system fonts.
   - Recommended: ship the needed fonts with the app. Their licences have to be checked first.
8. **PARITY-003: deleting strategies.** Results and the research history refer to them.
   - Recommended: hide instead of delete.
9. **TRADE-REASON-001: why a trade ended** (signal, stop loss, take profit). The engine knows it and drops it.
   - Recommended: yes, together with item 2, because both change stored results.
10. **PARITY-001: the STOCH indicator.** It needs two new strategy fields, and with them changes to the strategy hash,
    the discovery contract, warm-up and score, in TypeScript and Rust.
    - Recommended: not now. It is close to RSI, which exists, and every additional signal raises the number of trials
      that a good result has to beat.

### Upkeep

11. **DOC-TASKS-ARCHIVE-001: `tasks.md` is 576 KB.**
    - Recommended: move finished entries to `docs/history/` when no other PR is open that edits it.
12. **SEC-NPM-AUDIT-SCHEDULE-001: development dependencies.** CI checks only what ships.
    - Recommended: a weekly job that reports and blocks nothing. Someone has to read it.
13. **CI-RUSTFMT-001: format all Rust code.** The files that tests compare by hash need a decision by the P13c owner.
    - Recommended: after P13c-4b-3 is merged.

### What comes next

14. **P18, the shared fill and accounting core.** P13c is in progress, and P14, P17, P19 and later wait for it. P15
    waits for proof that the AI is isolated. P18 needs only P08 and P11, which are done, so it could start now.
    - Recommended: yes, after item 1, beginning with a design note. It is the base for paper trading.

No decision needed: DB-CANDLE-INDEX-001 goes with the next database migration.

## Verification

- Item 1: Binance's monthly files for BTCUSDT 1h, January to December 2025, from their official storage host.
- Items 2, 3, 8, 9 and 10: read in the code on 2026-12-22. Item 4: measured earlier, see the board.

## Resolution

2026-12-23: the maintainer read the list and accepted every recommendation, with the instruction to keep developing and
merging. The order of work is in `tasks.md` under Next. Item 5 stays open, because it needs the maintainer's values.
This page was delivered by [#320](https://github.com/yoyoCadence/AlphaFactorForge/pull/320) (merge `2efe760`).

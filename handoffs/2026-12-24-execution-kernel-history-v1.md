# Handoff: historical bars through the execution kernel (P18 S4)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `61e97a9`
Status: delivered by #337

## Why

Last slice of the [design](../docs/plans/execution-kernel-v1.md). Before anything relies on the kernel, it has to make the
same trades as the present engine, and each difference needs a reason.

## What changed

- `execution_kernel/history.rs`: `run_history` sends bars, signals, dividends and splits through the kernel.
- `history_tests.rs`: the comparison with `backtest-execution-v1` and the ETF examples.
- The [contract](../docs/execution-kernel-v1.md) has the rules under "Historical bars", the design the measured result.

Nothing uses the module. No run, record, command or screen changes. P18 is complete with this slice.

The board also closes ABC-08, which P18 covers, and two decision items that Gate v2 had already delivered.

## Decisions made here

- **The last position is sold by an order that waits since the last opening.** The end of a test is known in advance, so
  no fill at an already known price is needed.
- **Both signals at once** sell and buy again at the same opening, as the present engine does. A first version only sold.
  On real data that moved the yearly return of one strategy by 3 to 4 points, so it was not a detail.
- **Without `sameInstantFill`** (markets with a night) that second purchase is not possible: its price would already be
  known. It waits for a new signal.
- **A dividend or split outside the tested bars, or inside a bar, is refused** instead of ignored.

## Verification

- 24 random runs without gaps: every trade and the worth at each of 400 bars equal the present engine.
- 24 random runs with gaps: same trades; the size differs exactly as the contract says.
- Later bars do not change earlier events. The log alone gives the same account, byte for byte.
- An ETF example with a 4:1 split and a dividend: the present engine loses 75%, the kernel nothing.
- Real hourly bars of BTCUSDT and ETHUSDT, all of 2025, three strategies: same trades; the yearly return differs by at most
  0.03 points with 10,000 USDT and 0.20 with 100 USDT.
- 37 deliberate faults are all caught.
- 345 Rust library tests and 1,726 unit tests pass; the headless service builds without warnings.

## Risks

- The lots, price steps and minimum in the measurement are assumed values. The venue's own list could not be reached.
- The effect on ETFs with real gaps at the opening is not measured.
- The measurement script is not in the repository; the design states its inputs.

## Next

P19 (paper account) needs P14 (backup and restore), which waits for P13. Backtest and discovery can move to the kernel
only after P13c accepts a new engine version. Until then RAW-SPLIT-GUARD-001 protects the present engine from splits.

## Resolution

Delivered by [#337](https://github.com/yoyoCadence/AlphaFactorForge/pull/337): head `b47dd4f6432cc233f03382d2fdbec202bc4e0dea`, merge `d3f6dfcf4e8be7cdb332d4b152c7a663878c5fd8`, workflow 51526450634.
All jobs passed on that head; Codex did not review it: over its usage limit.

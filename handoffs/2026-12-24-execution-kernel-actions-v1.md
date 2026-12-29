# Handoff: dividends and splits in the execution kernel (P18 S3)

Date: 2026-12-24
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `7c8e3bd`
Status: delivered by #336

## Why

Third slice of the [design](../docs/plans/execution-kernel-v1.md). On raw prices a 4:1 split looks like a loss of 75%,
and a dividend like a fall that can trigger a stop. Neither is one.

## What changed

- `execution_kernel/actions.rs`: the events `dividend`, `payDividend` and `split`.
- The account counts `dividends`, and money that is owed but not paid is part of its worth.
- `etf_comparison_tests.rs`: P08's 23 cases for costs, dividends, splits and worth, with each difference named.
- The [contract](../docs/execution-kernel-v1.md) has the rules under "Dividends" and "Splits".

Nothing uses the module. No run, record, command or screen changes.

## Decisions made here

- **The stop falls with the dividend; the target stays.** Otherwise the ex-date alone could sell the position.
- **A split pays less than one lot in cash** at a price that the caller gives. Without a price the split is refused, so no
  value disappears silently.
- **A dividend or split comes before the opening trade of its moment.** One that is learned after that trade is refused.
- **Dividend and split at the same moment:** the dividend must say which shares count.
- **Each dividend and split has the source's own ID** and counts once. This is not in the design; P08 has the same rule.
- **A split whose price can no longer be written is refused.** A first version rounded it up, and a new test showed that
  this doubled the worth of the account.

## Verification

- 899 events in 35 streams, 12 of them random, match an independent Python script, down to the hash of the stored state.
- No dividend or split changes the worth of an account by more than rounding.
- 19 of P08's 23 cases are compared, three of them with a named difference. The other 4 cannot occur here: another
  currency, another instrument, and two numbers beyond the range.
- 51 deliberate faults are all caught.
- 332 Rust library tests and 1,726 unit tests pass; the headless service builds without warnings.

## Risks

- **The existing backtest still treats a split in raw prices as a loss.** This slice does not change that. See
  RAW-SPLIT-GUARD-001 on the board.
- A dividend that is learned after the opening trade of its ex-date cannot be booked. A paper account needs its corporate
  actions before the market opens.
- Tax on dividends is the caller's job.

## Next

S4: a driver for historical bars, compared with `backtest-execution-v1`.

## Resolution

Delivered by [#336](https://github.com/yoyoCadence/AlphaFactorForge/pull/336): head `cf0f33e4b1e7e8515196f41de54d744571fafd44`, merge `61e97a9f1175b87c6435fc02e1d0553a8e1a82e0`, workflow 51524662225.
All jobs passed on that head; Codex did not review it: over its usage limit.

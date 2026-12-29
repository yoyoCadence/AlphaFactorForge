# Handoff: design for the shared fill and accounting core (P18)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2213e54`
Status: delivered by #333

## Why

The maintainer accepted decision 14 of the [decision list](2026-12-22-open-decisions-v1.md): start P18 with a design
note. Paper trading needs books that can stop, repeat and be checked; the backtest engine cannot do that.

## What changed

Documentation only: the [design](../docs/plans/execution-kernel-v1.md) and the board.

## What was found

- **A bug that exists today.** Raw ETF prices that contain a split make a backtest wrong, without a warning. The same
  bars give +61.6% without a split and −65.3% with one. The board has it as RAW-SPLIT-GUARD-001, a proposal.
- **A live order cannot get the next bar's open in a market that never closes.** That open is the moment of the signal.
  One minute later costs breakout signals about 3 basis points per fill; a whole bar later adds noise of 50 to 115
  basis points.
- **Floating point cannot count lots.** Dividing exact multiples of 0.00001 and rounding down is wrong in half of the
  cases.

## Proposed decisions

- A new core in Rust, next to the present engine, which stays frozen.
- Whole-number amounts, always rounded against the account, so that the books must match exactly.
- Long only at first. Strategies that go short are refused, because the present short model has no costs.
- An order's size is fixed when it is placed. If the open is too expensive, the order shrinks.
- In paper trading, crypto fills at the first one-minute open after the order.

Each can change before its slice starts. The maintainer should look at the third and the fifth first: they decide what a
paper account can do.

## Open point

AlphaBTC's code is not in this repository and this account cannot see it. The comparison cases of ABC-08 therefore use a
separate script, P08 and the present engine. Where AlphaBTC's behaviour is unknown, the design says so.

## Verification

- The measurements used Binance's one-minute files for 2025 and the built headless service. The method is in §8.1 of the
  design; the scripts are not committed.

## Risks

- Until the runner can use the new core, there are two sets of rules. Slice S4 lists every difference by name.

## Resolution

Delivered by [#333](https://github.com/yoyoCadence/AlphaFactorForge/pull/333): head `76310ddb95509d49a24ca7ba47c74e1c61aae634`, merge `274b293f42761d2882108f1ceda532f11eb7c216`, workflow 51479024273.
All jobs passed on that head; Codex did not review it: over its usage limit.

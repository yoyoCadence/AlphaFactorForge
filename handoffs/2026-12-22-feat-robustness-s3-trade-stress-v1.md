# Handoff: trade stress test (FEAT-ROBUSTNESS-001 S3, roadmap F6)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2b0349e` (#298)
Status: delivered by #299

## What changed

Under the monthly returns, 「壓力測試」 replays the backtest's own trades 1,000 times and shows the good,
middle and bad outcomes next to the real one. It runs when opened and stays open for later backtests.

## Method

- The roadmap asks for the drawdown and the net return after reordering the trades. Reordering cannot
  change the net return: position size is a fraction of the account, so returns multiply, and a product
  does not depend on its order. Two methods are therefore shown:
  - the same trades in another order: drawdown;
  - as many trades drawn from the same ones with replacement: drawdown and net return.
- The drawdown counts every bar, not only closed trades. Each trade is reduced to its end, low, high and
  inner drawdown relative to the account before it, which is enough to rebuild the exact drawdown of any
  order.
- The seed is fixed, so the same backtest always shows the same numbers.
- Both methods treat trades as independent. The page says so, and that the real risk is usually higher.

## Where things are

- `src/services/tradeStress.ts` (pure), `src/components/TradeStress.tsx`.
- It runs in `src/workers/backtest.worker.ts`; 50,000 trades take about 2.4 s.
- `src/services/workerJob.ts` replaces `sweepWorkerClient.ts`: the same job handling, for both messages.
- `docs/plans/overfit-risk-flags-v1.md` proposes the rules for the risk flags (F2), which need the
  maintainer's decisions.

## Verification

- The original order rebuilds the engine's own net return and drawdown for 18 combinations of
  direction, fill, stops and size. When a trade closes and another opens on the same bar in 雙向 mode the
  rebuilt drawdown can be deeper by up to one entry's costs, because the curve has no point in between.
- 30 new unit tests and 2 E2E tests. 22 deliberate faults: 17 were caught at first, all are now.
- Looked at in all ten skins.
- Codex review found that rounding was counted as a deeper drawdown: three trades that all lose showed
  64%, although their order cannot matter. Fixed with a tolerance of a billionth of the account, for the
  share of losing runs too.

## Resolution (added when acted on)

Delivered by [#299](https://github.com/yoyoCadence/AlphaFactorForge/pull/299): head `93e6cd860d56aebc5bc636a1b17b7354e70938c7`, merge `2bef9f5e839292abc9e17dd2bcc2837f4581e531`, workflow 51048109172. All seven
jobs passed on that head. The Codex review's one finding was fixed before the merge.

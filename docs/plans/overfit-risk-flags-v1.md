# Overfit risk flags (FEAT-ROBUSTNESS-001, roadmap F2): proposed rules

Status: the maintainer accepted D1 to D4 as recommended on 2026-12-22. Implemented in
`src/services/overfitRisk.ts`.
Date: 2026-12-22

## What the flags are for

After a backtest or sweep, name the reasons to distrust the result, before the user falls in love with
it. The roadmap asks for flags without a total score, with the rules shown in the help text and kept in
one file, `src/services/overfitRisk.ts`.

## The roadmap's out-of-sample rule does not work

It compares net returns: red when out-of-sample divided by in-sample is under 0.5. The two parts have
different lengths, so the ratio mostly measures the length. On a market that repeats exactly, where the
strategy is equally good everywhere:

| Holdout | MA 3/8, net return ratio | MA 9/21, net return ratio | Average return per trade, ratio |
| ---: | ---: | ---: | ---: |
| 20% | 0.18 | 0.23 | 1.00 |
| 30% (default) | 0.35 | 0.39 | 0.99 |
| 50% | 1.00 | 1.01 | 1.00 |

At the default Holdout every strategy would be red. The average return per trade does not depend on the
length.

## How much a single flag can say

Simulated with 30% held out, using rule 2 below without its trade minimums (20,000 strategies per row):

| Strategy | Trades (out of sample) | Still as good, yet red | Edge gone, and red |
| --- | ---: | ---: | ---: |
| 45% wins at 1.6 to 1 | 30 (9) | 36% | 52% |
| 45% wins at 1.6 to 1 | 100 (30) | 23% | 50% |
| 45% wins at 1.6 to 1 | 300 (90) | 10% | 49% |
| 55% wins at 1.6 to 1 | 100 (30) | 3% | 50% |

Two conclusions. With few trades a red flag is often a false alarm. And a strategy whose edge is gone
still escapes half of the time, so the absence of a flag proves nothing.

## Proposed rules

| # | Flag | Red | Yellow | Cannot tell |
| --- | --- | --- | --- | --- |
| 1 | Too few trades (full period) | under 10 | 10 to 29 | |
| 2 | Out-of-sample decay, average return per trade | it loses, with 30 or more out-of-sample trades | it loses with 10 to 29 trades, or earns less than half of in-sample | Holdout off, under 10 out-of-sample trades, or a loss in-sample |
| 3 | Lucky parameters: worst neighbour in the sweep (S1), for net return, Sharpe and Calmar | the worst neighbour loses | it reaches less than half of this combination | no current sweep contains this combination, or it is at an edge |
| 4 | Exposure | | in the market over 95% or under 5% of the bars | |
| 5 | Luck of the trades: redrawn runs that lose money (S3) | over 25% | over 10% | under 2 trades |

## Decisions

- **D1.** Replace the net-return ratio by the average return per trade (rule 2). Recommended: yes.
- **D2.** The thresholds above. Rule 1 and the 0.5 of rule 2 are the roadmap's numbers. The others are
  judgement calls, chosen so that red needs either enough data or an outright loss.
- **D3.** No green light. A rule that finds nothing says 「沒有發現」 in neutral grey, because of the 50%
  above. The roadmap has green. Recommended: no green.
- **D4.** Include rule 5, which is not in the roadmap's list. It needs the stress calculation after every
  backtest (in the worker; under 0.1 s for up to 2,000 trades). Recommended: yes.

## After approval

One pure function with a unit test per threshold, a row of flags above the metric tiles, the rules in
the help text. No engine, schema or export change.

# Yearly validation core (`yearly-validation-core-v1`)

Slice V1 of the [rules for validating Taiwan ETF strategies](plans/tw-etf-validation-v1.md): pure functions and the acceptance of their
test, on simulated data only. No runtime path calls them. They do not decide whether a strategy qualifies: shares of alpha, the ledger,
the Gate and real data belong to slices V2 to V5.

| Concern | Location |
| --- | --- |
| Pure functions | `alpha-factor-forge/src-tauri/src/discovery_core/yearly_validation.rs` |
| Independent reference | `alpha-factor-forge/scripts/author-yearly-validation-fixture.py`, `fixtures/rs-core/yearly-validation-v1.json` |
| Acceptance simulation | `alpha-factor-forge/src-tauri/src/discovery_core/yearly_acceptance.rs` |
| Frozen conditions | `alpha-factor-forge/fixtures/research/yearly-acceptance-v1.json` |
| Report of the official run | `alpha-factor-forge/fixtures/research/yearly-acceptance-v1-output.json` |
| Runner | `alpha-factor-forge/src-tauri/examples/yearly_acceptance.rs` |

## 1. Inputs

- **Calendar:** the exchange's trading days, ascending. The functions work with positions in it. They cannot see a missing day.
- **Fund:** one row and one return for every session from its first to the last. A row is whatever a rule may read, known at that
  session's close. Prices must include dividends and splits.
- **Return:** in two parts, overnight (last close to open) and intraday (open to close), because orders fill at the open.
- **Rule:** in the market or not, decided once per session. The function that decides receives **only the rows before that session**, so
  it cannot look ahead. It is not told which fund it trades, so it cannot treat one fund differently.
- **Costs:** a share of the traded value for buying and one for selling.

Unsound inputs are refused: missing rows, returns of -100% or less, folds with gaps, and sessions after the last fold. Those would be
the hidden test.

## 2. Folds and joining

- A fold is a calendar year. There must be sessions before the first fold.
- A fund can be held from the first session a year or more after its listing. A listing on 29 February counts from 1 March.

## 3. Trading

- Every fund has its own account, wholly in the fund or wholly in cash.
- A position is opened and closed at the open. The session of the exit stays flat, so a new position starts one session later at the
  earliest. This is how `backtest-execution-v1` fills at the next open.
- An open position stays with the rule that opened it, also after a new rule was chosen. The new rule can enter once the account is flat.

## 4. Choosing a rule every year

1. Before every fold, every rule is run alone over all earlier sessions, in all funds that have joined.
2. A rule needs at least 10 independent events. An event starts with an entry and takes in every entry of any fund within the next 20
   sessions.
3. The rule with the highest t value of the daily timing return is chosen. The earlier one wins a tie. Without an eligible rule the
   year stays in cash.
4. The final rule is the same choice made once more from all sessions.

The t value treats sessions as independent. It only ranks the rules; the test in §5 does not.

## 5. Daily timing return and its test

`d(t)` is the mean over the joined funds of `s(t) - p x h(t)`: the account's return after costs, less the same share of time held in the
fund. `p` is the share of the tested sessions that were held. Funds are averaged within a session first, so funds that move together
count once.

The test is the benchmark-excess test of `research-confirmation-statistics-v2`, unchanged, with `p x h` as the benchmark and its block
rule R3. That contract also tests the net return and corrects for two tests. Here a trial has one test, so only the raw p-value is used.

## 6. Acceptance

**Question.** How often does the whole procedure pass a strategy without skill? The statistic was accepted on up to 1,024 bars with noise
of constant size. Taiwan ETFs need 12 to 15 years, and their returns have fat tails and wild periods.

**Simulated returns.** Yearly volatility 19%, drift 10%, no costs. Costs would only lower the rate.

| Model | Variance of the next day | Shocks |
| --- | --- | --- |
| `garch` | 0.01 + 0.10 x last squared return + 0.89 x last variance | nearly Student's t with 5 degrees of freedom |
| `garch-wilder-falls` | the same, with 0.17 after a fall and 0.03 after a rise | the same |

**Entries.** At random, after wild days, or after falls. "Wild" and "fall" look at the last 20 sessions, with thresholds that about 15% of
all days meet. A position is held for 5, 20 or 60 sessions.

**Procedures.**

| Procedure | What is simulated |
| --- | --- |
| `fixed` | one fund, one rule |
| `yearly` | two funds with a correlation of 0.83, 20 rules, a choice before every year. The second fund joins at the first fold, as 0056 does |
| `hindsight` | one fund, 20 rules, the best one of the tested sessions themselves |

**Conditions, frozen before the run:**

- 24 cells without skill, 100,000 simulations each, 3,199 resamples, seed 20261230.
- Every cell must pass at all three shares, 1.25%, 0.625% and 0.3125%: the upper 95% Wilson bound of the rate is at most 1.2 times the share.
- 16 of the cells are the settled ones: 2,940 and 3,645 sessions, `garch`, random entries and entries after wild days.
- 8 cells are additional and count in the same way: entries **after falls**, with falls that make the market wilder. Rules that buy after a
  fall are the ones this research looks for, and they are the hardest case. Such a rule is in the market more in a bad decade than in a
  good one, and `p` is measured on the same sessions. That alone makes its timing look slightly better than it is.
- Two controls show that the test is not simply blind. A rule with a ratio of 1.0 must pass at least 80%, 40% and 20% of the time at the three
  shares. The best rule picked afterwards must pass at least four times too often.
- If a condition fails, the work stops and the result is reported. Nothing is tuned.

**Why 3,199 resamples when a formal test uses 19,999.** Every share is then a whole number of resamples, so no level is rounded. A pilot in
Python with 20,000 simulations gave the same rates with both numbers: at 1.25%, 0.51% and 0.53% with random entries held for 20 sessions,
0.20% and 0.22% after wild days held for 5.

**Result (2026-12-30): accepted.** All 24 cells and both controls meet the frozen conditions. The run used the build of commit
`bb4f06a`, which froze them. The [full report](../alpha-factor-forge/fixtures/research/yearly-acceptance-v1-output.json) is what the
runner printed.

Rate of passes without skill, with its upper 95% Wilson bound in brackets. "Worst" is the largest bound over its share. The limit is 1.2.

| Entries | Sessions | at 1.25% | at 0.625% | at 0.3125% | Worst |
| --- | --- | --- | --- | --- | --- |
| at random, held 5 | 2,940 | 0.415% (0.457%) | 0.114% (0.137%) | 0.032% (0.045%) | 0.37 |
| at random, held 20 | 2,940 | 0.465% (0.509%) | 0.164% (0.191%) | 0.046% (0.061%) | 0.41 |
| at random, held 60 | 2,940 | 0.729% (0.784%) | 0.303% (0.339%) | 0.134% (0.159%) | 0.63 |
| after wild days, held 5 | 2,940 | 0.151% (0.177%) | 0.029% (0.042%) | 0.002% (0.007%) | 0.14 |
| after wild days, held 20 | 2,940 | 0.208% (0.238%) | 0.050% (0.066%) | 0.012% (0.021%) | 0.19 |
| after wild days, held 60 | 2,940 | 0.295% (0.331%) | 0.082% (0.102%) | 0.021% (0.032%) | 0.26 |
| at random, held 5 | 3,645 | 0.434% (0.477%) | 0.144% (0.170%) | 0.035% (0.049%) | 0.38 |
| at random, held 20 | 3,645 | 0.470% (0.514%) | 0.161% (0.188%) | 0.058% (0.075%) | 0.41 |
| at random, held 60 | 3,645 | 0.726% (0.781%) | 0.315% (0.352%) | 0.137% (0.162%) | 0.62 |
| after wild days, held 5 | 3,645 | 0.190% (0.219%) | 0.047% (0.063%) | 0.009% (0.017%) | 0.18 |
| after wild days, held 20 | 3,645 | 0.221% (0.252%) | 0.060% (0.077%) | 0.012% (0.021%) | 0.20 |
| after wild days, held 60 | 3,645 | 0.300% (0.336%) | 0.092% (0.113%) | 0.025% (0.037%) | 0.27 |
| at random, chosen yearly | 2,940 | 0.685% (0.738%) | 0.276% (0.311%) | 0.115% (0.138%) | 0.59 |
| after wild days, chosen yearly | 2,940 | 0.330% (0.368%) | 0.102% (0.124%) | 0.036% (0.050%) | 0.29 |
| at random, chosen yearly | 3,645 | 0.806% (0.863%) | 0.357% (0.396%) | 0.152% (0.178%) | 0.69 |
| after wild days, chosen yearly | 3,645 | 0.369% (0.409%) | 0.132% (0.157%) | 0.041% (0.056%) | 0.33 |
| after falls, held 5 | 2,940 | 0.917% (0.978%) | 0.328% (0.365%) | 0.121% (0.145%) | 0.78 |
| after falls, held 20 | 2,940 | 0.734% (0.789%) | 0.263% (0.297%) | 0.072% (0.091%) | 0.63 |
| after falls, held 60 | 2,940 | 0.965% (1.028%) | 0.425% (0.467%) | 0.194% (0.223%) | 0.82 |
| after falls, held 5 | 3,645 | 0.985% (1.048%) | 0.397% (0.438%) | 0.127% (0.151%) | 0.84 |
| after falls, held 20 | 3,645 | 0.780% (0.837%) | 0.303% (0.339%) | 0.117% (0.140%) | 0.67 |
| after falls, held 60 | 3,645 | 0.882% (0.942%) | 0.370% (0.410%) | 0.170% (0.198%) | 0.75 |
| after falls, chosen yearly | 2,940 | 1.021% (1.085%) | 0.453% (0.497%) | 0.201% (0.231%) | 0.87 |
| after falls, chosen yearly | 3,645 | 1.060% (1.125%) | 0.465% (0.509%) | 0.202% (0.232%) | 0.90 |

| Control | at 1.25% | at 0.625% | at 0.3125% |
| --- | --- | --- | --- |
| A rule with a ratio of 1.0 passes (lower bound; required) | 93.0% (92.2%; 80%) | 88.0% (87.0%; 40%) | 81.4% (80.1%; 20%) |
| The best rule picked afterwards passes (lower bound; required) | 13.4% (12.4%; 5%) | 5.7% (5.0%; 2.5%) | 2.7% (2.2%; 1.25%) |

What it shows:

- **The hardest case is the one the research looks for.** At 1.25%, entries after falls, in the market where falls bring
  wilder days, pass 1.3 to 2.3 times as often as entries at random in the plain one. They come closest to the limit when a rule is chosen every year, and stay below it.
- **The test is strict in calmer cases.** Entries after wild days pass at a third of the share or less. That costs power, not safety.
- **Picking afterwards passes 9 to 11 times too often**, so the simulation does see selection.
- **The power control is not the power of a campaign.** It leaves out costs and the other criteria of the rules. The
  [plan](plans/tw-etf-validation-v1.md) has the estimates for the whole set in §5.

**Checked with a second implementation.** `compare.py` in the [folder of the plan](../handoffs/research/tw-etf-validation-v1/README.md)
runs the three cells with entries after falls and 3,645 sessions again in Python, with its own code and random numbers, 100,000
simulations each. All nine rates agree within 1.1 standard errors. An earlier pilot had a stricter definition of a fall (one standard
deviation instead of 0.7) and gave lower rates, 0.45% instead of 0.78% for 20 sessions. So the rate depends on the entry rule.

**Looser definitions of a fall**, tried afterwards with `compare.py`. They are not part of the acceptance and changed nothing in it. Rate at
1.25%, with the upper bound over the share in brackets, 3,645 sessions:

| Fall over 20 sessions | held 5 | held 20 | held 60 |
| --- | --- | --- | --- |
| 0.70 standard deviations (frozen) | 0.99% (0.84) | 0.78% (0.67) | 0.88% (0.75) |
| 0.35 | 1.07% (0.91) | 0.93% (0.80) | 1.15% (0.97) |
| any fall | 0.97% (0.83) | 1.05% (0.89) | 1.30% (1.10) |

The margin shrinks for rules that are in the market most of the time. The last one holds 86% of all sessions and is still within 1.2. A
strategy with more than about 70% of its time in the market deserves a simulation of its own before a share is spent on it.

**Reproduce** (about 5.5 hours on 4 processors; `--cell ID` runs one):

```bash
cd alpha-factor-forge/src-tauri
```

```bash
cargo run --release --locked --no-default-features --example yearly_acceptance -- ../fixtures/research/yearly-acceptance-v1.json
```

## 7. Limits

- Simulated returns are a model. They have no crises that last for years and no change of regime.
- A formal test on real data still needs slices V2 to V5.
- The rules in the simulation are simple: one entry condition and a fixed time in the market.

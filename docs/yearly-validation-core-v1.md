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

**Result.** Not run yet.

**Reproduce** (about 4 hours on 4 processors; `--cell ID` runs one):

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

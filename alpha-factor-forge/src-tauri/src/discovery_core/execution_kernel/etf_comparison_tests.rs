//! P08 wrote the rules for costs, dividends and splits first, with floats and
//! without an order book. Its cases must give the same answers here. Each known
//! difference is written down below; any other one fails.

use serde_json::Value;

use super::*;

/// The numbers of the P08 cases as exact amounts. `None` when out of range.
fn amount(value: &Value) -> Option<Amount> {
    format!("{}", value.as_f64()?).parse().ok()
}

fn day(value: &Value) -> i64 {
    let date = chrono::NaiveDate::parse_from_str(value.as_str().unwrap(), "%Y-%m-%d").unwrap();
    date.and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
}

/// US terms, but fractions of a share are allowed as in P08.
fn terms(costs: &Value) -> Option<TradingTerms> {
    let rate = |key: &str| costs.get(key).map_or(Some(Amount::ZERO), amount);
    Some(TradingTerms {
        currency: crate::discovery_core::etf::NativeCurrency::USD,
        money_step: "0.01".parse().unwrap(),
        lot_size: "0.0001".parse().unwrap(),
        price_step: "0.01".parse().unwrap(),
        minimum_notional: Amount::ZERO,
        costs: CostProfile {
            version: "fixture-cost-v1".into(),
            commission_rate: rate("commissionRate")?,
            minimum_commission: rate("minimumCommission")?,
            slippage_rate: rate("slippageRate")?,
            buy_tax_rate: rate("buyTaxRate")?,
            sell_tax_rate: rate("sellTaxRate")?,
        },
    })
}

/// The kernel's state for a P08 state. Its waiting limit order becomes the
/// target of the position and its stop order the stop.
fn state(old: &Value) -> State {
    let at = day(&old["lastEventDate"]);
    let mut state = State::open(terms(&Value::Null).unwrap(), Amount::ONE, false, at).unwrap();
    for item in old["receivables"].as_array().unwrap() {
        state.receivables.push(Receivable {
            dividend: 0,
            ex_at_ms: day(&item["exDate"]),
            payable_at_ms: item["paymentDate"]
                .is_string()
                .then(|| day(&item["paymentDate"])),
            amount: amount(&item["amount"]).unwrap(),
        });
        state.account.dividends = amount(&item["amount"]).unwrap();
    }
    for id in old["appliedActionIds"].as_array().unwrap() {
        state.actions.push(id.as_str().unwrap().into());
    }
    state.last_price = "100".parse().ok();
    let account = &mut state.account;
    account.cash = amount(&old["cash"]).unwrap();
    account.quantity = amount(&old["quantity"]).unwrap();
    account.cost_basis = amount(&old["costBasis"]).unwrap();
    account.opening_cash = account.cash.plus(account.cost_basis).unwrap();
    if account.quantity.is_positive() {
        state.levels = Some(ExitLevels {
            stop_loss: amount(&old["orders"][1]["stopPrice"]),
            take_profit: amount(&old["orders"][0]["limitPrice"]),
        });
    }
    State::restore(&state.checkpoint()).unwrap()
}

fn action(op: &str, input: &Value) -> Option<Action> {
    let action = &input["action"];
    let action_id = || action["id"].as_str().unwrap().to_string();
    Some(match op {
        "accrue" => Action::Dividend {
            action_id: action_id(),
            at_ms: day(&action["exDate"]),
            amount_per_share: amount(&action["amountPerShare"])?,
            payable_at_ms: action["paymentDate"]
                .is_string()
                .then(|| day(&action["paymentDate"])),
            counted: None,
        },
        "pay" => Action::PayDividend {
            dividend: 0,
            at_ms: day(&input["paymentDate"]),
        },
        "split" => {
            let (new_shares, old_shares) = match action["ratio"].as_f64()? {
                ratio if ratio > f64::from(u32::MAX) => return None,
                ratio if ratio == 0.0 || ratio >= 1.0 => (ratio as u32, 1),
                ratio => (1, (1.0 / ratio) as u32),
            };
            Action::Split {
                action_id: action_id(),
                at_ms: day(&action["effectiveDate"]),
                new_shares,
                old_shares,
                fraction_price: None,
            }
        }
        _ => unreachable!(),
    })
}

fn refusal_for(theirs: &str) -> &str {
    match theirs {
        "invalid_cost" => "invalid_rate",
        "out_of_order_action" => "invalid_time",
        "missing_receivable" => "unknown_dividend",
        other => other,
    }
}

#[test]
fn p08_cases_give_the_same_costs_dividends_and_splits() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/rs-core/etf-semantics-v1.json"
    ))
    .unwrap();
    let mut compared = 0;
    let mut different = vec![];
    for case in fixture["cases"].as_array().unwrap() {
        let (id, op) = (case["id"].as_str().unwrap(), case["op"].as_str().unwrap());
        let (input, expected) = (&case["input"], &case["expected"]);
        let same = |found: Amount, key: &str| {
            assert_eq!(Some(found), amount(&expected[key]), "{id}: {key}");
        };
        match op {
            "costs" => {
                let (Some(terms), Some(quantity)) =
                    (terms(&input["costs"]), amount(&input["quantity"]))
                else {
                    different.push((id, "cannot be written"));
                    continue;
                };
                if input["currency"] != input["costs"]["currency"] {
                    different.push((id, "one currency per account"));
                    continue;
                }
                let price = amount(&input["rawPrice"]).unwrap();
                let trade = if input["side"] == "buy" { buy } else { sell };
                let cash = "10000".parse().unwrap();
                let booked = Account::open(&terms, cash).and_then(|mut account| {
                    account.quantity = quantity;
                    trade(&account, &terms, quantity, price)
                });
                if let Some(error) = case["error"].as_str() {
                    assert_eq!(booked.unwrap_err().code(), refusal_for(error), "{id}");
                } else {
                    let booking = booked.unwrap().1;
                    same(booking.price, "executionPrice");
                    same(booking.commission, "commission");
                    same(booking.tax, "transactionTax");
                    let raw = quantity
                        .times(price, terms.money_step, Rounding::Down)
                        .unwrap();
                    let (more, less) = if booking.side == Side::Buy {
                        (booking.notional, raw)
                    } else {
                        (raw, booking.notional)
                    };
                    same(more.minus(less).unwrap(), "slippage");
                    same(booking.cash_delta, "cashDelta");
                }
            }
            "value" => {
                let mut state = state(&input["state"]);
                state.last_price = amount(&input["rawPrice"]);
                let value = state.value().unwrap();
                same(state.account.cash, "cash");
                same(value.market_value, "marketValue");
                same(value.receivable, "receivables");
                same(value.equity, "equity");
            }
            "accrue" | "pay" | "split" => {
                let before = state(&input["state"]);
                let instrument = &input["action"]["instrumentId"];
                if instrument.is_string() && *instrument != input["state"]["instrumentId"] {
                    different.push((id, "one instrument per account"));
                    continue;
                }
                let Some(action) = action(op, input) else {
                    different.push((id, "cannot be written"));
                    continue;
                };
                let found = before.apply(&Event {
                    seq: before.seq + 1,
                    observed_at_ms: 1_800_000_000_000,
                    action,
                });
                match (found, case["error"].as_str()) {
                    (Err(refusal), Some(error)) => {
                        let expected = match (op, error) {
                            ("accrue", "invalid_payment_date") => "invalid_dividend",
                            ("pay", "invalid_payment_date") => "invalid_time",
                            _ => refusal_for(error),
                        };
                        assert_eq!(refusal.code(), expected, "{id}");
                    }
                    (Ok(Applied::New { state, .. }), None) => {
                        same(state.account.cash, "cash");
                        same(state.account.quantity, "quantity");
                        same(state.account.cost_basis, "costBasis");
                        assert_eq!(state.actions, applied_ids(expected), "{id}");
                        let theirs = expected["receivables"].as_array().unwrap();
                        assert_eq!(state.receivables.len(), theirs.len(), "{id}");
                        for (ours, theirs) in state.receivables.iter().zip(theirs) {
                            assert_eq!(Some(ours.amount), amount(&theirs["amount"]), "{id}");
                        }
                        let Some(levels) = state.levels else {
                            assert!(!state.account.quantity.is_positive());
                            compared += 1;
                            continue;
                        };
                        let orders = &expected["orders"];
                        assert_eq!(levels.take_profit, amount(&orders[0]["limitPrice"]), "{id}");
                        if op == "accrue" {
                            // P08 leaves a stop where it is on the ex-date.
                            assert_eq!(levels.stop_loss, "88".parse().ok(), "{id}");
                            different.push((id, "the stop follows the dividend"));
                        } else {
                            assert_eq!(levels.stop_loss, amount(&orders[1]["stopPrice"]), "{id}");
                        }
                    }
                    (Ok(Applied::New { state, .. }), Some("unknown_payment_date")) => {
                        assert_eq!(state.account.cash, "1020".parse().unwrap());
                        different.push((id, "the money itself tells its date"));
                    }
                    other => panic!("{id}: {other:?}"),
                }
            }
            _ => continue,
        }
        compared += 1;
    }
    assert_eq!(compared, 19);
    assert_eq!(
        different,
        [
            ("no_currency_conversion", "one currency per account"),
            ("cost_overflow", "cannot be written"),
            (
                "ex_date_creates_receivable_only",
                "the stop follows the dividend"
            ),
            (
                "unknown_payment_keeps_receivable",
                "the stop follows the dividend"
            ),
            (
                "unknown_date_never_implies_payment",
                "the money itself tells its date"
            ),
            ("dividend_wrong_instrument", "one instrument per account"),
            ("split_overflow_refused", "cannot be written"),
        ]
    );
}

fn applied_ids(state: &Value) -> Vec<&str> {
    let ids = state["appliedActionIds"].as_array().unwrap();
    ids.iter().map(|id| id.as_str().unwrap()).collect()
}

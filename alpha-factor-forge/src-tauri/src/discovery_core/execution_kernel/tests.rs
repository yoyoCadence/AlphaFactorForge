use serde::Deserialize;

use super::*;

fn amount(text: &str) -> Amount {
    text.parse().unwrap()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fixture {
    version: String,
    #[allow(dead_code)]
    note: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Case {
    name: String,
    terms: TradingTerms,
    opening_cash: Amount,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Step {
    op: String,
    price: Amount,
    quantity: Option<Amount>,
    booking: Option<Booking>,
    valuation: Option<Valuation>,
    refused: Option<String>,
    account: Account,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!(
        "../../../../fixtures/rs-core/execution-kernel-v1.json"
    ))
    .unwrap()
}

/// The expected values come from scripts/author-execution-kernel-fixture.py.
#[test]
fn every_authored_step_is_reproduced_exactly() {
    let fixture = fixture();
    assert_eq!(fixture.version, EXECUTION_KERNEL_VERSION);
    let mut steps = 0;
    for case in fixture.cases {
        let terms = &case.terms;
        let mut account = Account::open(terms, case.opening_cash).unwrap();
        for (index, step) in case.steps.into_iter().enumerate() {
            let at = format!("{} step {index}", case.name);
            let refused = step.refused.as_deref();
            let traded = match step.op.as_str() {
                "buy" => buy(&account, terms, step.quantity.unwrap(), step.price),
                "sell" => sell(&account, terms, step.quantity.unwrap(), step.price),
                _ => {
                    let value = mark(&account, terms, step.price, Amount::ZERO);
                    assert_eq!(value.as_ref().err().map(|r| r.code()), refused, "{at}");
                    assert_eq!(value.ok(), step.valuation, "{at}");
                    assert_eq!(account, step.account, "{at}");
                    steps += 1;
                    continue;
                }
            };
            assert_eq!(traded.as_ref().err().map(|r| r.code()), refused, "{at}");
            if let Ok((next, booking)) = traded {
                assert_eq!(Some(booking), step.booking, "{at}");
                account = next;
            }
            assert_eq!(account, step.account, "{at}");
            steps += 1;
        }
    }
    assert!(steps > 300, "{steps}");
}

/// On every case of the fixture: the books match to the last unit, and a cut
/// purchase could not have been one lot larger.
#[test]
fn the_books_match_exactly_after_every_step() {
    let mut cuts = 0;
    for case in fixture().cases {
        let terms = &case.terms;
        let mut account = Account::open(terms, case.opening_cash).unwrap();
        let mut booked = case.opening_cash;
        for step in case.steps {
            let traded = match (step.op.as_str(), step.quantity) {
                ("buy", Some(quantity)) => buy(&account, terms, quantity, step.price),
                ("sell", Some(quantity)) => sell(&account, terms, quantity, step.price),
                _ => continue,
            };
            let Ok((next, booking)) = traded else {
                continue;
            };
            if booking.quantity < step.quantity.unwrap() {
                cuts += 1;
                let more = booking.quantity.plus(terms.lot_size).unwrap();
                let (_, again) = buy(&account, terms, more, step.price).unwrap();
                assert_eq!(again, booking, "{}", case.name);
            }
            booked = booked.plus(booking.cash_delta).unwrap();
            account = next;
            assert_eq!(account.cash, booked);
            assert!(!account.cash.is_negative() && !account.quantity.is_negative());
            assert!(account.quantity.is_positive() || account.cost_basis == Amount::ZERO);
            let value = mark(&account, terms, step.price, Amount::ZERO).unwrap();
            assert_eq!(
                value.equity.minus(account.opening_cash).unwrap(),
                account.realized.plus(value.unrealized).unwrap(),
                "{}",
                case.name
            );
        }
    }
    assert!(cuts > 10, "{cuts}");
}

#[test]
fn a_number_has_exactly_one_text() {
    for text in [
        "0",
        "1",
        "-1",
        "0.1",
        "-0.00000001",
        "188.75",
        "100000000000",
        "-100000000000",
        "99999999999.99999999",
    ] {
        assert_eq!(amount(text).to_string(), text);
        let json = serde_json::to_string(&amount(text)).unwrap();
        assert_eq!(json, format!("\"{text}\""));
        assert_eq!(serde_json::from_str::<Amount>(&json).unwrap(), amount(text));
    }
    for text in [
        "",
        "-",
        ".",
        "+1",
        " 1",
        "1 ",
        "01",
        "00",
        "-0",
        "0.10",
        "1.",
        ".5",
        "1e3",
        "1_000",
        "1,000",
        "0x1",
        "NaN",
        "0.000000001",
        "１",
        "1.2.3",
        "--1",
        "1.-5",
    ] {
        assert_eq!(
            text.parse::<Amount>(),
            Err(AmountError::Malformed),
            "{text:?}"
        );
    }
    for text in [
        "100000000000.00000001",
        "-100000000001",
        "999999999999",
        "99999999999999999999999999999999999999999999",
    ] {
        assert_eq!(
            text.parse::<Amount>(),
            Err(AmountError::OutOfRange),
            "{text}"
        );
    }
    assert!(
        serde_json::from_str::<Amount>("1").is_err(),
        "a JSON number"
    );
}

#[test]
fn products_are_rounded_once_in_the_asked_direction() {
    let times = |a: &str, b: &str, step: &str, rounding| {
        amount(a)
            .times(amount(b), amount(step), rounding)
            .unwrap()
            .to_string()
    };
    assert_eq!(times("188.65", "1.0005", "0.05", Rounding::Up), "188.75");
    assert_eq!(times("188.65", "1.0005", "0.05", Rounding::Down), "188.7");
    assert_eq!(times("3", "0.5", "0.5", Rounding::Up), "1.5", "exact");
    assert_eq!(times("3", "0.5", "0.5", Rounding::Down), "1.5", "exact");
    assert_eq!(times("-0.5", "1", "1", Rounding::Down), "-1");
    assert_eq!(times("-0.5", "1", "1", Rounding::Up), "0");
    // Far below one unit: still up, or nothing.
    assert_eq!(
        times("0.00000001", "0.00000001", "0.00000001", Rounding::Up),
        "0.00000001"
    );
    assert_eq!(
        times("0.00000001", "0.00000001", "0.00000001", Rounding::Down),
        "0"
    );
    let largest = amount("100000000000");
    assert_eq!(
        largest.times(largest, Amount::ONE, Rounding::Down),
        Err(AmountError::OutOfRange)
    );
    assert_eq!(
        largest.plus(amount("0.00000001")),
        Err(AmountError::OutOfRange)
    );
    assert_eq!(
        largest.share(largest, largest, amount("0.01")),
        Ok(largest),
        "no overflow on the way"
    );
    let ten = amount("10");
    assert_eq!(
        ten.share(amount("1"), amount("3"), amount("0.05")),
        Ok(amount("3.3"))
    );
}

fn terms() -> TradingTerms {
    fixture().cases.swap_remove(0).terms
}

#[test]
fn unusable_terms_are_refused_everywhere() {
    type Edit = fn(&mut TradingTerms);
    let good = terms();
    let account = Account::open(&good, amount("1000000")).unwrap();
    let edits: [(Edit, &str); 12] = [
        (|t| t.money_step = Amount::ZERO, "invalid_step"),
        (|t| t.lot_size = Amount::ZERO, "invalid_step"),
        (|t| t.price_step = amount("-0.05"), "invalid_step"),
        (|t| t.minimum_notional = amount("-1"), "invalid_minimum"),
        (
            |t| t.costs.minimum_commission = amount("-1"),
            "invalid_minimum",
        ),
        (
            |t| t.costs.minimum_commission = amount("20.5"),
            "invalid_minimum",
        ),
        (|t| t.costs.commission_rate = Amount::ONE, "invalid_rate"),
        (|t| t.costs.slippage_rate = Amount::ONE, "invalid_rate"),
        (|t| t.costs.buy_tax_rate = amount("-0.1"), "invalid_rate"),
        (|t| t.costs.sell_tax_rate = amount("1.5"), "invalid_rate"),
        (|t| t.costs.version = " ".into(), "missing_cost_version"),
        (|t| t.costs.version.clear(), "missing_cost_version"),
    ];
    for (edit, code) in edits {
        let mut bad = good.clone();
        edit(&mut bad);
        let one = Amount::ONE;
        assert_eq!(bad.validate().unwrap_err().code(), code);
        assert_eq!(Account::open(&bad, one).unwrap_err().code(), code);
        assert_eq!(buy(&account, &bad, one, one).unwrap_err().code(), code);
        assert_eq!(sell(&account, &bad, one, one).unwrap_err().code(), code);
        assert_eq!(mark(&account, &bad, one, one).unwrap_err().code(), code);
    }
    for cash in ["0", "-1", "0.5"] {
        assert_eq!(
            Account::open(&good, amount(cash)),
            Err(Refusal::OpeningCash)
        );
    }
}

/// An order larger than any amount of money is cut like any other.
#[test]
fn a_purchase_beyond_the_range_is_cut_to_the_cash() {
    let terms = terms();
    let account = Account::open(&terms, amount("1000000")).unwrap();
    let largest = amount("100000000000");
    let (_, booking) = buy(&account, &terms, largest, amount("188.65")).unwrap();
    assert_eq!(booking.quantity, amount("5290"));
    assert_eq!(
        buy(&account, &terms, Amount::ONE, largest),
        Err(Refusal::OutOfRange),
        "the price with slippage is beyond the range"
    );
}

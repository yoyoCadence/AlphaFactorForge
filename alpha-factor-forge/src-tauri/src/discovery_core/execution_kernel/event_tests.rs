use std::collections::BTreeSet;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fixture {
    version: String,
    #[allow(dead_code)]
    note: String,
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stream {
    name: String,
    terms: TradingTerms,
    opening_cash: Amount,
    same_instant_fill: bool,
    opened_at_ms: i64,
    /// SHA-256 of the checkpoint before any event.
    opened: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Step {
    event: Event,
    entries: Option<Vec<Entry>>,
    refused: Option<String>,
    #[serde(default)]
    repeated: bool,
    account: Account,
    order: Option<u64>,
    levels: Option<ExitLevels>,
    checkpoint: String,
}

fn streams() -> Vec<Stream> {
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../../fixtures/rs-core/execution-kernel-events-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture.version, EXECUTION_KERNEL_VERSION);
    fixture.streams
}

impl Stream {
    fn open(&self) -> State {
        State::open(
            self.terms.clone(),
            self.opening_cash,
            self.same_instant_fill,
            self.opened_at_ms,
        )
        .unwrap()
    }

    /// The states after every accepted event, with the entries.
    fn accepted(&self) -> Vec<(State, Vec<Entry>)> {
        let mut found = vec![(self.open(), vec![])];
        for step in &self.steps {
            if let Ok(Applied::New { state, entries }) = found.last().unwrap().0.apply(&step.event)
            {
                found.push((*state, entries));
            }
        }
        found
    }
}

fn sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn amount(text: &str) -> Amount {
    text.parse().unwrap()
}

/// The expected values come from scripts/author-execution-kernel-fixture.py.
#[test]
fn every_authored_event_is_reproduced_to_the_byte() {
    let mut steps = 0;
    let mut codes = BTreeSet::new();
    for stream in streams() {
        let mut state = stream.open();
        assert_eq!(
            sha256(&state.checkpoint()),
            stream.opened,
            "{}",
            stream.name
        );
        for (index, step) in stream.steps.iter().enumerate() {
            let at = format!("{} step {}", stream.name, index + 1);
            match state.apply(&step.event) {
                Ok(Applied::New {
                    state: next,
                    entries,
                }) => {
                    assert_eq!(Some(entries), step.entries, "{at}");
                    state = *next;
                }
                Ok(Applied::Repeated) => assert!(step.repeated, "{at}"),
                Err(refusal) => {
                    assert_eq!(Some(refusal.code()), step.refused.as_deref(), "{at}");
                    codes.insert(refusal.code());
                }
            }
            assert_eq!(state.account, step.account, "{at}");
            assert_eq!(state.order.as_ref().map(|o| o.order), step.order, "{at}");
            assert_eq!(state.levels, step.levels, "{at}");
            assert_eq!(sha256(&state.checkpoint()), step.checkpoint, "{at}");
            steps += 1;
        }
    }
    assert!(steps > 700, "{steps}");
    let expected = [
        "ambiguous_dividend",
        "conflicting_event",
        "duplicate_action",
        "insufficient_holdings",
        "invalid_action_id",
        "invalid_bar",
        "invalid_dividend",
        "invalid_level",
        "invalid_price",
        "invalid_quantity",
        "invalid_split",
        "invalid_time",
        "late_action",
        "missing_event",
        "missing_fraction_price",
        "old_event",
        "order_due",
        "order_open",
        "reduce_only",
        "unknown_dividend",
        "unknown_order",
        "wrong_open",
    ];
    assert_eq!(codes.into_iter().collect::<Vec<_>>(), expected);
}

/// Stopping after any event, storing the state and going on from the text gives
/// the same bytes as never having stopped.
#[test]
fn a_restored_checkpoint_continues_identically() {
    for stream in streams() {
        let accepted: Vec<&Event> = stream
            .steps
            .iter()
            .filter(|step| step.entries.is_some())
            .map(|step| &step.event)
            .collect();
        let mut stored = stream.open().checkpoint();
        for event in &accepted {
            let Ok(Applied::New { state, .. }) = State::restore(&stored).unwrap().apply(event)
            else {
                panic!("{}", stream.name);
            };
            stored = state.checkpoint();
        }
        let direct = stream.accepted();
        assert_eq!(direct.len(), accepted.len() + 1);
        assert_eq!(stored, direct.last().unwrap().0.checkpoint());
    }
}

/// Cash, equity and orders add up after every event of every stream.
#[test]
fn the_books_match_after_every_event() {
    for stream in streams() {
        let mut booked = stream.opening_cash;
        let (mut ended, mut submitted) = (BTreeSet::new(), 0);
        for (state, entries) in stream.accepted() {
            for entry in entries {
                match entry {
                    Entry::Traded { booking, .. } => {
                        booked = booked.plus(booking.cash_delta).unwrap();
                    }
                    Entry::OrderEnded { order, .. } => assert!(ended.insert(order), "twice"),
                    Entry::DividendPaid { amount, .. }
                    | Entry::Split {
                        cash_delta: amount, ..
                    } => booked = booked.plus(amount).unwrap(),
                    Entry::DividendAccrued { .. } | Entry::ExitFailed { .. } => {}
                }
            }
            if let Some(order) = &state.order {
                submitted += usize::from(order.order == state.seq);
            }
            assert_eq!(submitted, ended.len() + usize::from(state.order.is_some()));
            let account = &state.account;
            assert_eq!(account.cash, booked, "{}", stream.name);
            let value = state.value().unwrap();
            assert_eq!(
                value.equity.minus(account.opening_cash).unwrap(),
                account
                    .realized
                    .plus(value.unrealized)
                    .and_then(|sum| sum.plus(account.dividends))
                    .unwrap()
            );
            assert!(state.levels.is_none() || account.quantity.is_positive());
        }
    }
}

/// A dividend or a split is not a gain or a loss. What remains is rounding, and
/// a fraction that was paid at another price than the last one.
#[test]
fn a_dividend_or_split_does_not_change_the_worth() {
    let mut seen = [0, 0];
    for stream in streams() {
        for pair in stream.accepted().windows(2) {
            let ((before, _), (after, entries)) = (&pair[0], &pair[1]);
            let index = match entries.first() {
                Some(Entry::DividendAccrued { amount, .. }) if amount.is_positive() => 0,
                Some(Entry::Split { cash_delta, .. }) if *cash_delta == Amount::ZERO => 1,
                _ => continue,
            };
            // The scaled price is short by less than one unit for every share.
            let rounding = after
                .account
                .quantity
                .times(Amount::UNIT, Amount::UNIT, Rounding::Up)
                .and_then(|lost| {
                    lost.plus(after.terms.money_step)?
                        .plus(after.terms.money_step)
                })
                .unwrap();
            let was = before.value().unwrap().equity;
            let lost = was.minus(after.value().unwrap().equity).unwrap();
            assert!(
                !lost.is_negative() && lost <= rounding,
                "{}: {lost:?}",
                stream.name
            );
            seen[index] += usize::from(before.account.quantity.is_positive());
        }
    }
    assert!(seen.iter().all(|count| *count >= 5), "{seen:?}");
}

/// Other prices from some moment on leave everything before it as it was.
#[test]
fn a_different_future_does_not_change_the_past() {
    for stream in streams() {
        let before = stream.accepted();
        let half = stream.steps.len() / 2;
        let mut changed = streams()
            .into_iter()
            .find(|other| other.name == stream.name)
            .unwrap();
        for step in &mut changed.steps[half..] {
            if let Action::Fill { price, .. } = &mut step.event.action {
                *price = price.plus(*price).unwrap();
            }
        }
        let after = changed.accepted();
        let same = stream.steps[..half]
            .iter()
            .filter(|step| step.entries.is_some())
            .count();
        assert_eq!(before[..=same], after[..=same], "{}", stream.name);
    }
}

#[test]
fn a_checkpoint_that_does_not_fit_together_is_refused() {
    let mut holding = None;
    'found: for stream in streams() {
        for (state, _) in stream.accepted() {
            let sells = state.order.as_ref().is_some_and(|o| o.side == Side::Sell);
            if sells && state.levels.is_some() && state.last_price.is_some() {
                holding = Some(state);
                break 'found;
            }
        }
    }
    let mut good = holding.expect("a stream with a position, levels and a waiting sale");
    good.receivables = [1, 2]
        .map(|dividend| Receivable {
            dividend,
            ex_at_ms: good.market_at_ms,
            payable_at_ms: None,
            amount: Amount::ONE,
        })
        .into();
    good.account.dividends = amount("2");
    good.account.opening_cash = [good.account.cash, good.account.cost_basis]
        .iter()
        .fold(Amount::ZERO, |sum, part| sum.plus(*part).unwrap())
        .minus(good.account.realized)
        .unwrap();
    assert_eq!(State::restore(&good.checkpoint()).unwrap(), good);

    type Edit = fn(&mut State);
    let edits: [(&str, Edit); 28] = [
        ("version", |s| s.version = "execution-kernel-v2".into()),
        ("terms", |s| s.terms.costs.version.clear()),
        ("cash", |s| {
            s.account.cash = s.account.cash.plus(Amount::ONE).unwrap()
        }),
        ("realized", |s| {
            s.account.realized = s.account.realized.plus(Amount::ONE).unwrap()
        }),
        ("negative cash", |s| {
            let owed = s.account.cash.plus(Amount::ONE).unwrap();
            s.account.cash = Amount::ZERO.minus(Amount::ONE).unwrap();
            s.account.opening_cash = s.account.opening_cash.minus(owed).unwrap();
        }),
        ("part of a lot", |s| {
            s.account.quantity = s.account.quantity.plus(amount("0.00000001")).unwrap();
        }),
        ("no position but a basis", |s| {
            s.account.quantity = Amount::ZERO
        }),
        ("no price", |s| s.last_price = None),
        ("market after observation", |s| {
            s.market_at_ms = s.observed_at_ms + 1
        }),
        ("negative time", |s| s.market_at_ms = -1),
        ("chain", |s| s.chain = s.chain.to_uppercase()),
        ("short chain", |s| s.chain.truncate(63)),
        ("previous chain", |s| s.previous_chain = None),
        ("sequence", |s| s.seq = 0),
        ("order number", |s| {
            s.order.as_mut().unwrap().order = s.seq + 1
        }),
        ("sale beyond the position", |s| {
            s.order.as_mut().unwrap().quantity = Amount::MAX;
        }),
        ("order before its submission", |s| {
            let order = s.order.as_mut().unwrap();
            order.target_open_ms = order.submitted_at_ms - 1;
        }),
        ("purchase while only selling", |s| {
            s.reduce_only = true;
            s.order.as_mut().unwrap().side = Side::Buy;
        }),
        ("a dividend that nobody owes", |s| {
            s.receivables.truncate(1);
        }),
        ("a dividend from the future", |s| {
            s.receivables[1].dividend = s.seq + 1;
        }),
        ("ex-date after the market", |s| {
            s.receivables[1].ex_at_ms = s.market_at_ms + 1;
        }),
        ("the same dividend twice", |s| {
            s.receivables[1].dividend = s.receivables[0].dividend;
        }),
        ("a dividend of nothing", |s| {
            s.receivables[0].amount = Amount::ZERO;
            s.receivables[1].amount = "2".parse().unwrap();
        }),
        ("fill after the market", |s| {
            s.last_fill_at_ms = Some(s.market_at_ms + 1);
        }),
        ("split after the market", |s| {
            s.last_split_at_ms = Some(s.market_at_ms + 1);
        }),
        ("open count after the market", |s| {
            s.open_count_at_ms = Some(s.market_at_ms + 1);
        }),
        ("empty action", |s| s.actions.push(String::new())),
        ("dividends", |s| {
            s.account.dividends = s.account.dividends.plus(Amount::ONE).unwrap();
        }),
    ];
    let next = Event {
        seq: good.seq + 1,
        observed_at_ms: good.observed_at_ms,
        action: Action::ReduceOnly {},
    };
    assert!(matches!(good.apply(&next), Ok(Applied::New { .. })));
    for (name, edit) in edits {
        let mut bad = good.clone();
        edit(&mut bad);
        let refused = State::restore(&bad.checkpoint()).unwrap_err();
        assert!(
            matches!(refused, Refusal::State | Refusal::Terms(_)),
            "{name}: {refused:?}"
        );
        assert_eq!(bad.apply(&next).unwrap_err(), refused, "{name}");
    }
    let text = good.checkpoint();
    for bad in [
        "",
        "{}",
        "null",
        &text[1..],
        &text.replacen("\"seq\"", "\"more\":1,\"seq\"", 1),
    ] {
        assert_eq!(State::restore(bad), Err(Refusal::State));
    }
}

/// Unknown fields and other spellings of a number never reach the hash.
#[test]
fn an_event_has_one_text() {
    let text =
        r#"{"seq":1,"observedAtMs":5,"action":{"type":"fill","order":1,"atMs":4,"price":"10.5"}}"#;
    let event: Event = serde_json::from_str(text).unwrap();
    assert_eq!(serde_json::to_string(&event).unwrap(), text);
    for (from, to) in [
        ("\"10.5\"", "\"10.50\""),
        ("\"10.5\"", "10.5"),
        ("\"seq\"", "\"note\":1,\"seq\""),
        ("\"atMs\"", "\"note\":1,\"atMs\""),
        ("\"fill\"", "\"filled\""),
        ("\"observedAtMs\":5", "\"observedAtMs\":5.5"),
    ] {
        let other = text.replacen(from, to, 1);
        assert!(serde_json::from_str::<Event>(&other).is_err(), "{other}");
    }
}

/// The size of an order: what the last close would have allowed, to the lot.
#[test]
fn an_order_is_sized_to_what_the_funds_would_pay() {
    let mut checked = 0;
    for stream in streams() {
        let terms = &stream.terms;
        for price in ["3.75", "188.65", "90000"] {
            let price = amount(price);
            let funds = stream.opening_cash;
            let Ok(quantity) = affordable_quantity(terms, funds, price) else {
                continue;
            };
            let account = Account::open(terms, funds).unwrap();
            let (_, booking) = buy(&account, terms, quantity, price).unwrap();
            assert_eq!(booking.quantity, quantity);
            let more = quantity.plus(terms.lot_size).unwrap();
            let (_, booking) = buy(&account, terms, more, price).unwrap();
            assert_eq!(booking.quantity, quantity, "one lot more is not affordable");
            checked += 1;
        }
        assert_eq!(
            affordable_quantity(terms, Amount::ZERO, amount("188.65")),
            Err(Refusal::Cash)
        );
    }
    assert!(checked > 40, "{checked}");
}

//! The driver against `backtest-execution-v1`, and what it does beyond it.

use super::*;
use crate::discovery_core::backtest::{
    run_backtest, BacktestConfig, BacktestResult, CostModel, Direction, ExecutionModel, FillMode,
    RiskModel, Signals,
};

use crate::discovery_core::etf::NativeCurrency;
use crate::discovery_core::metrics::ExitReason;
use crate::discovery_core::prng::Mulberry32;
use crate::discovery_core::types::Candle;

const HOUR: i64 = 3_600_000;
const START: i64 = 1_766_000_400_000;

fn amount(value: f64) -> Amount {
    format!("{value}").parse().unwrap()
}

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1e-6 * right.abs().max(1.0)
}

fn number(value: Amount) -> f64 {
    value.to_string().parse().unwrap()
}

/// Costs in percent of nothing: rates only, and the smallest possible steps.
fn terms(fee: f64, slippage: f64) -> TradingTerms {
    TradingTerms {
        currency: NativeCurrency::USDT,
        money_step: Amount::UNIT,
        lot_size: Amount::UNIT,
        price_step: Amount::UNIT,
        minimum_notional: Amount::ZERO,
        costs: CostProfile {
            version: "test".into(),
            commission_rate: amount(fee),
            minimum_commission: Amount::ZERO,
            slippage_rate: amount(slippage),
            buy_tax_rate: Amount::ZERO,
            sell_tax_rate: Amount::ZERO,
        },
    }
}

struct Setup {
    candles: Vec<Candle>,
    signals: Signals,
    spend: f64,
    stop: Option<f64>,
    target: Option<f64>,
    fee: f64,
    slippage: f64,
}

impl Setup {
    fn random(seed: u32, gaps: bool) -> Self {
        let mut random = Mulberry32::new(seed);
        let cents = |value: f64| (value * 100.0).round() / 100.0;
        let mut close = 100.0;
        let mut candles = vec![];
        for index in 0..400 {
            let mut step = |size: f64| 1.0 + (random.next_f64() - 0.5) * size;
            let open = cents(close * if gaps { step(0.02) } else { 1.0 });
            close = cents(open * step(0.04));
            candles.push(Candle {
                timestamp: START + index * HOUR,
                open,
                high: cents(open.max(close) * (step(0.02) + 0.01)).max(open.max(close)),
                low: cents(open.min(close) * (step(0.02) - 0.01)).min(open.min(close)),
                close,
                volume: 1.0,
            });
        }
        let mut sometimes =
            |part: f64| -> Vec<bool> { candles.iter().map(|_| random.next_f64() < part).collect() };
        let (entry, exit) = (sometimes(0.15), sometimes(0.08));
        Self {
            candles,
            signals: Signals { entry, exit },
            spend: if seed % 2 == 0 { 1.0 } else { 0.4 },
            stop: (seed % 3 != 0).then_some(0.03),
            target: (seed % 4 != 0).then_some(0.05),
            fee: 0.0005,
            slippage: 0.0002,
        }
    }

    fn present(&self) -> BacktestResult {
        run_backtest(
            &self.candles,
            &self.signals,
            &BacktestConfig {
                exec: ExecutionModel {
                    direction: Direction::Long,
                    sizing_pct: self.spend,
                    fill_mode: FillMode::NextOpen,
                },
                cost: CostModel {
                    fee_pct: self.fee,
                    slippage_pct: self.slippage,
                },
                risk: Some(RiskModel {
                    stop_loss_pct: self.stop,
                    take_profit_pct: self.target,
                }),
                start_equity: Some(10_000.0),
                bars_per_year: 8_760.0,
                from: None,
                to: None,
            },
        )
        .unwrap()
    }

    fn bars(&self) -> Vec<HistoryBar> {
        let bar = |candle: &Candle| HistoryBar {
            open_at_ms: candle.timestamp,
            close_at_ms: candle.timestamp + HOUR,
            open: amount(candle.open),
            high: amount(candle.high),
            low: amount(candle.low),
            close: amount(candle.close),
        };
        self.candles.iter().map(bar).collect()
    }

    fn rules(&self) -> HistoryRules {
        HistoryRules {
            terms: terms(self.fee, self.slippage),
            opening_cash: amount(10_000.0),
            spend_rate: amount(self.spend),
            stop_loss_rate: self.stop.map(amount),
            take_profit_rate: self.target.map(amount),
            same_instant_fill: true,
        }
    }

    fn signals(&self) -> HistorySignals<'_> {
        HistorySignals {
            entry: &self.signals.entry,
            exit: &self.signals.exit,
        }
    }

    fn run(&self) -> HistoryRun {
        run_history(&self.bars(), self.signals(), &[], &self.rules()).unwrap()
    }
}

/// A purchase and the sale that ended it.
#[derive(Debug)]
struct RoundTrip {
    bought_at_ms: i64,
    bought: Booking,
    sold_at_ms: i64,
    sold: Booking,
    cause: TradeCause,
}

fn round_trips(run: &HistoryRun) -> Vec<RoundTrip> {
    let mut open = None;
    let mut found = vec![];
    for entry in run.log.iter().flat_map(|(_, entries)| entries) {
        let Entry::Traded {
            cause,
            at_ms,
            booking,
        } = entry
        else {
            continue;
        };
        if booking.side == Side::Buy {
            assert!(open.replace((*at_ms, booking.clone())).is_none());
        } else {
            let (bought_at_ms, bought) = open.take().unwrap();
            found.push(RoundTrip {
                bought_at_ms,
                bought,
                sold_at_ms: *at_ms,
                sold: booking.clone(),
                cause: *cause,
            });
        }
    }
    assert!(open.is_none());
    found
}

/// Same times, reasons, prices and result per unit of money.
fn assert_same_trades(setup: &Setup, seed: u32) -> (HistoryRun, BacktestResult) {
    let (run, present) = (setup.run(), setup.present());
    let trips = round_trips(&run);
    assert_eq!(trips.len(), present.trades.len(), "seed {seed}");
    for (new, old) in trips.iter().zip(&present.trades) {
        assert_eq!(new.bought_at_ms, old.entry_time);
        // The kernel dates a stop at the end of its bar, and so the last sale.
        let (cause, late) = match old.reason.unwrap() {
            ExitReason::StopLoss => (TradeCause::StopLoss, HOUR),
            ExitReason::TakeProfit => (TradeCause::TakeProfit, HOUR),
            ExitReason::Signal => (TradeCause::Order, 0),
            ExitReason::Eod => (TradeCause::Order, HOUR),
            ExitReason::Reverse => unreachable!("long only"),
        };
        assert_eq!((new.cause, new.sold_at_ms), (cause, old.exit_time + late));
        assert!(near(number(new.bought.price), old.entry_price));
        assert!(near(number(new.sold.price), old.exit_price));
        assert_eq!(new.bought.quantity, new.sold.quantity);
        let result = number(new.sold.realized) / number(new.bought.notional);
        assert!(near(result, old.pnl_pct), "{result} {}", old.pnl_pct);
    }
    (run, present)
}

#[test]
fn without_gaps_every_bar_is_worth_what_the_present_engine_says() {
    let mut trades = 0;
    for seed in 0..24 {
        let setup = Setup::random(seed, false);
        let (run, present) = assert_same_trades(&setup, seed);
        trades += present.trades.len();
        assert_eq!(run.equity.len(), present.equity.len());
        for (new, old) in run.equity.iter().zip(&present.equity) {
            assert!(near(number(*new), old.equity), "seed {seed}: {new} {old:?}");
        }
        assert_eq!(run.equity.last(), Some(&run.state.account.cash));
        assert_eq!(run.unaffordable, 0);
    }
    assert!(trades > 500, "{trades}");
}

/// The size is known before the opening, so a lower opening leaves cash over.
/// A higher one is cut to the same size that the present engine buys.
#[test]
fn a_gap_changes_only_the_size() {
    let (mut cut, mut left_over) = (0, 0);
    for seed in (0..24).map(|seed| seed * 2) {
        let setup = Setup::random(seed, true);
        let (run, _) = assert_same_trades(&setup, seed);
        let bars = setup.bars();
        let mut cash = 10_000.0;
        for trip in round_trips(&run) {
            let index = ((trip.bought_at_ms - START) / HOUR) as usize;
            let (last, open) = (number(bars[index - 1].close), number(bars[index].open));
            let costs = (1.0 + setup.slippage) * (1.0 + setup.fee);
            let expected = cash / (last.max(open) * costs);
            assert!(near(number(trip.bought.quantity), expected), "seed {seed}");
            cut += usize::from(open > last);
            left_over += usize::from(open < last);
            cash += number(trip.bought.cash_delta) + number(trip.sold.cash_delta);
        }
    }
    assert!(cut > 100 && left_over > 100, "{cut} {left_over}");
}

/// Selling and buying at one opening needs its price twice. Without
/// `same_instant_fill` the purchase waits for a new signal.
#[test]
fn both_signals_at_once_sell_and_buy_again() {
    let mut setup = Setup::random(3, false);
    setup.candles.truncate(8);
    (setup.stop, setup.target) = (None, None);
    let on = |bars: &[usize]| (0..8).map(|index| bars.contains(&index)).collect();
    setup.signals = Signals {
        entry: on(&[0, 3, 5]),
        exit: on(&[0, 3]),
    };
    let opening = |bar: i64| START + bar * HOUR;
    let (run, _) = assert_same_trades(&setup, 3);
    let times = |run: &HistoryRun| -> Vec<_> {
        let trips = round_trips(run);
        trips.iter().map(|trip| trip.bought_at_ms).collect()
    };
    assert_eq!(times(&run), [opening(1), opening(4)]);

    let mut bars = setup.bars();
    for bar in &mut bars {
        bar.close_at_ms -= 1;
    }
    let mut rules = setup.rules();
    rules.same_instant_fill = false;
    let run = run_history(&bars, setup.signals(), &[], &rules).unwrap();
    assert_eq!(times(&run), [opening(1), opening(6)]);
    // The order of the second purchase was decided when the bar closed.
    rules.same_instant_fill = true;
    let run = run_history(&bars, setup.signals(), &[], &rules).unwrap();
    let decided = |(event, _): &(Event, Vec<Entry>)| match event.action {
        Action::SubmitOrder { decided_at_ms, .. } => Some((decided_at_ms, event.observed_at_ms)),
        _ => None,
    };
    let orders: Vec<_> = run.log.iter().filter_map(decided).collect();
    assert_eq!(orders[2], (opening(4) - 1, opening(4)));
}

/// The price halves, so the position is worth less than the venue accepts.
#[test]
fn a_position_that_cannot_be_sold_stays() {
    let mut setup = Setup::random(3, false);
    setup.candles.truncate(5);
    for (candle, price) in setup
        .candles
        .iter_mut()
        .zip([100.0, 100.0, 50.0, 50.0, 50.0])
    {
        (candle.open, candle.high, candle.low, candle.close) = (price, price, price, price);
    }
    (setup.stop, setup.target, setup.fee, setup.slippage) = (None, None, 0.0, 0.0);
    setup.spend = 0.6;
    setup.signals = Signals {
        entry: vec![true; 5],
        exit: vec![true; 5],
    };
    let mut rules = setup.rules();
    rules.terms.minimum_notional = amount(4_000.0);
    let run = run_history(&setup.bars(), setup.signals(), &[], &rules).unwrap();
    assert_eq!(run.state.account.quantity, amount(60.0));
    assert_eq!((run.equity[4], run.unaffordable), (amount(7_000.0), 0));
}

#[test]
fn later_bars_do_not_change_what_happened_before() {
    for seed in 0..6 {
        let setup = Setup::random(seed, true);
        let run = setup.run();
        for changed in [50, 200, 399] {
            let mut other = Setup::random(seed, true);
            for candle in &mut other.candles[changed..] {
                for price in [
                    &mut candle.open,
                    &mut candle.high,
                    &mut candle.low,
                    &mut candle.close,
                ] {
                    *price = (*price * 200.0).round() / 100.0;
                }
            }
            let before = START + changed as i64 * HOUR;
            let past = |run: &HistoryRun| -> Vec<_> {
                let mut log = run.log.clone();
                log.retain(|(event, _)| {
                    event.observed_at_ms < before || matches!(event.action, Action::Bar { .. })
                });
                log.retain(|(event, _)| event.observed_at_ms <= before);
                log
            };
            assert!(past(&run).len() >= changed);
            assert_eq!(past(&run), past(&other.run()));
        }
    }
}

#[test]
fn the_log_alone_gives_the_same_account() {
    let setup = Setup::random(5, true);
    let run = setup.run();
    let rules = setup.rules();
    let mut state = State::open(rules.terms, rules.opening_cash, true, START).unwrap();
    for (event, entries) in &run.log {
        let Ok(Applied::New {
            state: next,
            entries: found,
        }) = state.apply(event)
        else {
            panic!("{event:?}");
        };
        assert_eq!(&found, entries);
        state = *next;
    }
    assert_eq!(state.checkpoint(), run.state.checkpoint());
}

/// Five trading days with a night between them: the shares split 4:1 on the
/// third and carry a dividend of 1 on the fourth, which is paid on the fifth.
mod etf {
    use super::*;

    const DAY: i64 = 24 * HOUR;
    const SESSION: i64 = 6 * HOUR;

    fn candles() -> Vec<Candle> {
        [
            (100.0, 100.0),
            (100.0, 100.0),
            (25.0, 25.0),
            (24.0, 24.0),
            (24.0, 24.0),
        ]
        .iter()
        .zip(0..)
        .map(|((open, close), day)| Candle {
            timestamp: START + day * DAY,
            open: *open,
            high: *open,
            low: *open,
            close: *close,
            volume: 1.0,
        })
        .collect()
    }

    fn setup() -> Setup {
        Setup {
            candles: candles(),
            signals: Signals {
                entry: vec![true, false, false, false, false],
                exit: vec![false; 5],
            },
            spend: 1.0,
            stop: Some(0.1),
            target: None,
            fee: 0.0,
            slippage: 0.0,
        }
    }

    fn bars() -> Vec<HistoryBar> {
        let mut bars = setup().bars();
        for bar in &mut bars {
            bar.close_at_ms = bar.open_at_ms + SESSION;
        }
        bars
    }

    fn split() -> Action {
        Action::Split {
            action_id: "split".into(),
            at_ms: START + 2 * DAY,
            new_shares: 4,
            old_shares: 1,
            fraction_price: None,
        }
    }

    fn dividend(payable_at_ms: Option<i64>) -> Action {
        Action::Dividend {
            action_id: "dividend".into(),
            at_ms: START + 3 * DAY,
            amount_per_share: Amount::ONE,
            payable_at_ms,
            counted: None,
        }
    }

    fn run(actions: &[Action]) -> Result<HistoryRun, HistoryError> {
        let setup = setup();
        let mut rules = setup.rules();
        rules.same_instant_fill = false;
        run_history(&bars(), setup.signals(), actions, &rules)
    }

    fn kinds(run: &HistoryRun) -> Vec<&'static str> {
        let kind = |(event, _): &(Event, Vec<Entry>)| match event.action {
            Action::SubmitOrder { .. } => "order",
            Action::Fill { .. } => "fill",
            Action::Bar { .. } => "bar",
            Action::Dividend { .. } => "dividend",
            Action::PayDividend { .. } => "pay",
            Action::Split { .. } => "split",
            _ => "other",
        };
        run.log.iter().map(kind).collect()
    }

    #[test]
    fn a_split_and_a_dividend_are_no_loss() {
        // The present engine sees the split as a fall below the stop.
        let present = setup().present();
        assert_eq!(present.trades[0].reason, Some(ExitReason::StopLoss));
        assert!(near(present.equity[4].equity, 2_500.0));
        assert_eq!(run(&[]).unwrap().equity[4], amount(2_500.0));

        let paid = run(&[split(), dividend(Some(START + 4 * DAY))]).unwrap();
        assert_eq!(paid.equity, vec![amount(10_000.0); 5]);
        assert_eq!(paid.state.account.cash, amount(10_000.0));
        assert_eq!(paid.state.account.dividends, amount(400.0));
        assert_eq!(
            kinds(&paid),
            [
                "bar", "order", "fill", "bar", "split", "bar", "dividend", "bar", "pay", "order",
                "bar", "fill"
            ]
        );
    }

    #[test]
    fn a_dividend_without_a_known_date_stays_owed() {
        let owed = run(&[split(), dividend(None)]).unwrap();
        assert_eq!(owed.state.account.cash, amount(9_600.0));
        assert_eq!(owed.equity[4], amount(10_000.0));
        assert_eq!(owed.state.receivables.len(), 1);
        // The closing time of the last bar still counts; later does not.
        let close = START + 4 * DAY + SESSION;
        for (payable, cash) in [(close, 10_000.0), (close + 1, 9_600.0)] {
            let run = run(&[split(), dividend(Some(payable))]).unwrap();
            assert_eq!(run.state.account.cash, amount(cash));
        }
    }

    /// Two dividends, a split and a dividend on the new shares, all before one
    /// opening. The first dividend is paid last, at the moment of the split.
    #[test]
    fn a_night_with_many_events_keeps_their_order() {
        let open = START + 2 * DAY;
        let dividend = |id: &str, at_ms, each, payable_at_ms, counted| Action::Dividend {
            action_id: id.into(),
            at_ms,
            amount_per_share: amount(each),
            payable_at_ms: Some(payable_at_ms),
            counted,
        };
        let actions = [
            dividend("a", open - 4 * HOUR, 1.0, open - HOUR, None),
            dividend("b", open - 3 * HOUR, 1.0, open - 2 * HOUR, None),
            Action::Split {
                action_id: "split".into(),
                at_ms: open - HOUR,
                new_shares: 4,
                old_shares: 1,
                fraction_price: None,
            },
            dividend("c", open - HOUR, 0.5, open, Some(CountedShares::AfterSplit)),
        ];
        let mut bars = bars();
        for bar in &mut bars[2..] {
            (bar.open, bar.high, bar.low, bar.close) =
                (amount(24.0), amount(24.0), amount(24.0), amount(24.0));
        }
        let setup = setup();
        let run = run_history(&bars, setup.signals(), &actions, &setup.rules()).unwrap();
        assert_eq!(run.equity, vec![amount(10_000.0); 5]);
        assert_eq!(
            kinds(&run)[4..11],
            ["dividend", "dividend", "pay", "split", "dividend", "pay", "pay"]
        );
        let paid: Vec<_> = run
            .log
            .iter()
            .flat_map(|(_, entries)| entries)
            .filter_map(|entry| match entry {
                Entry::DividendPaid { dividend, .. } => Some(*dividend),
                _ => None,
            })
            .collect();
        assert_eq!(paid, [6, 5, 9]);
    }

    #[test]
    fn the_first_and_the_last_opening_belong_to_the_run() {
        let Action::Split { action_id, .. } = split() else {
            unreachable!()
        };
        let first = Action::Split {
            action_id,
            at_ms: START,
            new_shares: 4,
            old_shares: 1,
            fraction_price: None,
        };
        let last = Action::Dividend {
            action_id: "last".into(),
            at_ms: START + 4 * DAY,
            amount_per_share: Amount::ONE,
            payable_at_ms: None,
            counted: None,
        };
        let run = run(&[first, last]).unwrap();
        assert_eq!(run.log[0].1.len() + run.state.actions.len(), 3);
    }

    #[test]
    fn input_that_does_not_fit_is_refused() {
        let at = |at_ms: i64| {
            let mut action = split();
            if let Action::Split { at_ms: time, .. } = &mut action {
                *time = at_ms;
            }
            action
        };
        let input = |actions: &[Action]| match run(actions).unwrap_err() {
            HistoryError::Input(what) => what,
            other => panic!("{other:?}"),
        };
        let outside = "a dividend or split outside the bars";
        assert_eq!(input(&[at(START - 1)]), outside);
        assert_eq!(input(&[at(START + 4 * DAY + 1)]), outside);
        assert_eq!(input(&[dividend(None), split()]), "actions in order");
        assert_eq!(input(&[Action::ReduceOnly {}]), "only dividends and splits");
        // During a session nobody can say which trades came first.
        let inside = run(&[at(START + 2 * DAY + 1)]).unwrap_err();
        assert!(
            matches!(
                inside,
                HistoryError::Refused {
                    refusal: Refusal::Time,
                    ..
                }
            ),
            "{inside:?}"
        );
        assert_eq!(
            run(&[split(), dividend(Some(START + 3 * DAY + 1))]).unwrap_err(),
            HistoryError::Refused {
                at_ms: START + 3 * DAY + 1,
                refusal: Refusal::Time
            }
        );

        let setup = setup();
        let refused = |bars: &[HistoryBar], rules: &HistoryRules| {
            run_history(bars, setup.signals(), &[], rules).unwrap_err()
        };
        assert_eq!(refused(&[], &setup.rules()), HistoryError::Input("no bars"));
        for (entry, exit) in [(4, 5), (5, 4), (6, 5), (5, 6)] {
            let signals = HistorySignals {
                entry: &[false; 6][..entry],
                exit: &[false; 6][..exit],
            };
            assert_eq!(
                run_history(&bars(), signals, &[], &setup.rules()).unwrap_err(),
                HistoryError::Input("one signal per bar")
            );
        }
        for rate in [-0.1, 1.1] {
            let rules = HistoryRules {
                spend_rate: amount(rate),
                ..setup.rules()
            };
            assert_eq!(refused(&bars(), &rules), HistoryError::Input("spend rate"));
        }
        // Bars that follow without a break need the mark of an optimistic fill.
        let rules = HistoryRules {
            same_instant_fill: false,
            ..setup.rules()
        };
        let mut joined = bars();
        joined[0].close_at_ms = joined[1].open_at_ms;
        assert_eq!(
            refused(&joined, &rules),
            HistoryError::Refused {
                at_ms: START + DAY,
                refusal: Refusal::Time
            }
        );
    }

    #[test]
    fn a_purchase_below_one_lot_or_the_minimum_is_counted() {
        let setup = setup();
        let changes: [fn(&mut TradingTerms); 2] = [
            |terms| terms.lot_size = amount(1_000.0),
            |terms| terms.minimum_notional = amount(10_001.0),
        ];
        for change in changes {
            let mut rules = setup.rules();
            change(&mut rules.terms);
            let run = run_history(&bars(), setup.signals(), &[], &rules).unwrap();
            assert_eq!((run.unaffordable, run.log.len()), (1, 5));
            assert_eq!(run.equity, vec![amount(10_000.0); 5]);
        }
    }

    /// Half of 10,001 is 5,000.5, and only whole units can be spent.
    #[test]
    fn a_part_of_the_cash_is_rounded_down() {
        let setup = setup();
        let mut rules = setup.rules();
        rules.opening_cash = amount(10_001.0);
        rules.spend_rate = amount(0.5);
        rules.terms.money_step = Amount::ONE;
        rules.terms.lot_size = amount(0.01);
        let run = run_history(&bars(), setup.signals(), &[], &rules).unwrap();
        assert_eq!(round_trips(&run)[0].bought.quantity, amount(50.0));
    }
}

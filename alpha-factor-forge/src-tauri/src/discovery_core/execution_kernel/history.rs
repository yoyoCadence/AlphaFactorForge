//! Runs signals over historical bars through the kernel. It only decides which
//! event comes next; every price, cost and quantity rule stays in `State`.

use super::{
    affordable_quantity, Action, Amount, Applied, Entry, Event, Refusal, Rounding, Side, State,
    TradingTerms,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryBar {
    pub open_at_ms: i64,
    pub close_at_ms: i64,
    pub open: Amount,
    pub high: Amount,
    pub low: Amount,
    pub close: Amount,
}

/// What the strategy wants at the close of each bar.
#[derive(Clone, Copy, Debug)]
pub struct HistorySignals<'a> {
    pub entry: &'a [bool],
    pub exit: &'a [bool],
}

#[derive(Clone, Debug)]
pub struct HistoryRules {
    pub terms: TradingTerms,
    pub opening_cash: Amount,
    /// Part of the cash that a purchase may spend, costs included.
    pub spend_rate: Amount,
    pub stop_loss_rate: Option<Amount>,
    pub take_profit_rate: Option<Amount>,
    /// Needed when a bar opens at the very moment the one before it closes. It
    /// also lets an opening sell and buy again, if both signals asked for it.
    pub same_instant_fill: bool,
}

#[derive(Clone, Debug)]
pub struct HistoryRun {
    pub state: State,
    /// Every event with what came of it. Applying the events to an account with
    /// the same terms gives `state` again.
    pub log: Vec<(Event, Vec<Entry>)>,
    /// Worth of the account at the close of each bar.
    pub equity: Vec<Amount>,
    /// Purchases that were too small for one lot or for the venue's minimum.
    pub unaffordable: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HistoryError {
    /// The input does not fit together.
    Input(&'static str),
    Refused {
        at_ms: i64,
        refusal: Refusal,
    },
}

/// Long only. A signal at the close of a bar becomes an order for the next
/// opening; the last bar's signals have none. Both signals at once sell a
/// position and, with `same_instant_fill`, buy again at the same opening. A position that is left is sold at
/// the last close, by an order that waits since the last opening.
///
/// `actions` are the dividends and splits from the first to the last opening,
/// in the order in which they happened. Dividends are paid when they are due.
pub fn run_history(
    bars: &[HistoryBar],
    signals: HistorySignals<'_>,
    actions: &[Action],
    rules: &HistoryRules,
) -> Result<HistoryRun, HistoryError> {
    let need = |ok: bool, what| {
        if ok {
            Ok(())
        } else {
            Err(HistoryError::Input(what))
        }
    };
    let (Some(first), Some(last)) = (bars.first(), bars.last()) else {
        return Err(HistoryError::Input("no bars"));
    };
    need(
        signals.entry.len() == bars.len() && signals.exit.len() == bars.len(),
        "one signal per bar",
    )?;
    need(
        !rules.spend_rate.is_negative() && rules.spend_rate <= Amount::ONE,
        "spend rate",
    )?;
    let mut times = Vec::new();
    for action in actions {
        let (Action::Dividend { at_ms, .. } | Action::Split { at_ms, .. }) = action else {
            return Err(HistoryError::Input("only dividends and splits"));
        };
        need(
            (first.open_at_ms..=last.open_at_ms).contains(at_ms),
            "a dividend or split outside the bars",
        )?;
        need(
            times.last().map_or(true, |t| t <= at_ms),
            "actions in order",
        )?;
        times.push(*at_ms);
    }

    let mut run = HistoryRun {
        state: State::open(
            rules.terms.clone(),
            rules.opening_cash,
            rules.same_instant_fill,
            first.open_at_ms,
        )
        .map_err(|refusal| refused(first.open_at_ms, refusal))?,
        log: Vec::new(),
        equity: Vec::with_capacity(bars.len()),
        unaffordable: 0,
    };
    let mut actions = times.into_iter().zip(actions).peekable();
    let mut buy_again = false;
    for (index, bar) in bars.iter().enumerate() {
        while let Some((at_ms, action)) = actions.next_if(|(at_ms, _)| *at_ms <= bar.open_at_ms) {
            run.pay_until(at_ms, false)?;
            run.apply(at_ms, action.clone())?;
        }
        run.pay_until(bar.open_at_ms, true)?;
        let last_close = run.state.last_price;
        run.fill(bar.open_at_ms, bar.open)?;
        // A sale below the venue's minimum fails, and then nothing is bought.
        if let (true, false, Some(close)) = (buy_again, run.holds(), last_close) {
            run.buy(
                bars[index - 1].close_at_ms,
                bar.open_at_ms,
                bar.open_at_ms,
                close,
                rules,
            )?;
            run.fill(bar.open_at_ms, bar.open)?;
        }
        let next = bars.get(index + 1);
        if next.is_none() {
            run.sell(bar.open_at_ms, bar.close_at_ms)?;
        }
        run.apply(
            bar.close_at_ms,
            Action::Bar {
                open_at_ms: bar.open_at_ms,
                close_at_ms: bar.close_at_ms,
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
            },
        )?;
        if let Some(next) = next {
            let (entry, exit) = (signals.entry[index], signals.exit[index]);
            buy_again = false;
            if run.holds() && exit {
                run.sell(bar.close_at_ms, next.open_at_ms)?;
                buy_again = entry && rules.same_instant_fill;
            } else if !run.holds() && entry {
                run.buy(
                    bar.close_at_ms,
                    bar.close_at_ms,
                    next.open_at_ms,
                    bar.close,
                    rules,
                )?;
            }
        } else {
            run.fill(bar.close_at_ms, bar.close)?;
            run.pay_until(bar.close_at_ms, true)?;
        }
        let value = run.state.value();
        run.equity.push(
            value
                .map_err(|refusal| refused(bar.close_at_ms, refusal))?
                .equity,
        );
    }
    Ok(run)
}

fn refused(at_ms: i64, refusal: Refusal) -> HistoryError {
    HistoryError::Refused { at_ms, refusal }
}

impl HistoryRun {
    fn apply(&mut self, at_ms: i64, action: Action) -> Result<(), HistoryError> {
        let event = Event {
            seq: self.state.seq + 1,
            observed_at_ms: at_ms,
            action,
        };
        match self.state.apply(&event) {
            Ok(Applied::New { state, entries }) => {
                self.state = *state;
                self.log.push((event, entries));
                Ok(())
            }
            Ok(Applied::Repeated) => unreachable!("every number is used once"),
            Err(refusal) => Err(refused(at_ms, refusal)),
        }
    }

    fn holds(&self) -> bool {
        self.state.account.quantity.is_positive()
    }

    /// Pays what is due before `until`, or also at it.
    fn pay_until(&mut self, until: i64, inclusive: bool) -> Result<(), HistoryError> {
        loop {
            let due = self
                .state
                .receivables
                .iter()
                .filter_map(|item| Some((item.payable_at_ms?, item.dividend)))
                .min()
                .filter(|(at_ms, _)| *at_ms < until || (inclusive && *at_ms == until));
            let Some((at_ms, dividend)) = due else {
                return Ok(());
            };
            self.apply(at_ms, Action::PayDividend { dividend, at_ms })?;
        }
    }

    fn fill(&mut self, at_ms: i64, price: Amount) -> Result<(), HistoryError> {
        let Some(order) = self.state.order.as_ref().map(|order| order.order) else {
            return Ok(());
        };
        self.apply(
            at_ms,
            Action::Fill {
                order,
                at_ms,
                price,
            },
        )
    }

    fn sell(&mut self, at_ms: i64, target_open_ms: i64) -> Result<(), HistoryError> {
        if !self.holds() {
            return Ok(());
        }
        let quantity = self.state.account.quantity;
        self.apply(
            at_ms,
            Action::SubmitOrder {
                side: Side::Sell,
                quantity,
                decided_at_ms: at_ms,
                target_open_ms,
                stop_loss_rate: None,
                take_profit_rate: None,
            },
        )
    }

    fn buy(
        &mut self,
        decided_at_ms: i64,
        at_ms: i64,
        target_open_ms: i64,
        close: Amount,
        rules: &HistoryRules,
    ) -> Result<(), HistoryError> {
        let funds = self
            .state
            .account
            .cash
            .times(rules.spend_rate, rules.terms.money_step, Rounding::Down)
            .map_err(|error| refused(at_ms, error.into()))?;
        match affordable_quantity(&rules.terms, funds, close) {
            Ok(quantity) => self.apply(
                at_ms,
                Action::SubmitOrder {
                    side: Side::Buy,
                    quantity,
                    decided_at_ms,
                    target_open_ms,
                    stop_loss_rate: rules.stop_loss_rate,
                    take_profit_rate: rules.take_profit_rate,
                },
            ),
            Err(Refusal::Cash | Refusal::BelowMinimum) => {
                self.unaffordable += 1;
                Ok(())
            }
            Err(refusal) => Err(refused(at_ms, refusal)),
        }
    }
}

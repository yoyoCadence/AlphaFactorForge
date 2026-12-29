//! The account as one value that takes one event after another.
//!
//! The value is also its own checkpoint: storing it as JSON, reading it back
//! and going on gives the same bytes as never having stopped.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::actions::valid_id;
use super::event::{Action, CloseReason, Entry, Event, OrderEnd, TradeCause};
use super::refusal::require;
use super::{
    buy, mark, sell, Account, Amount, Refusal, Rounding, Side, TradingTerms, Valuation,
    EXECUTION_KERNEL_VERSION,
};

/// The end of the ECMAScript time range.
const MAX_TIME_MS: i64 = 8_640_000_000_000_000;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct State {
    pub version: String,
    pub terms: TradingTerms,
    /// Orders may fill at the very moment of their submission. Nobody can do
    /// that; it is for historical bars that offer no later price.
    pub same_instant_fill: bool,
    pub account: Account,
    /// The last applied event.
    pub seq: u64,
    /// Hash of everything up to `seq`, and up to the event before.
    pub chain: String,
    pub previous_chain: Option<String>,
    /// Latest time at which something was observed, and at which the market did
    /// something that was applied.
    pub observed_at_ms: i64,
    pub market_at_ms: i64,
    pub reduce_only: bool,
    pub order: Option<OpenOrder>,
    pub levels: Option<ExitLevels>,
    /// Close of the last bar, or the opening price of a later fill, brought down
    /// by a later dividend or split.
    pub last_price: Option<Amount>,
    pub receivables: Vec<Receivable>,
    pub last_fill_at_ms: Option<i64>,
    pub last_split_at_ms: Option<i64>,
    /// The last dividend that did not say which shares count.
    pub open_count_at_ms: Option<i64>,
    /// Every dividend and split that was applied.
    pub actions: Vec<String>,
}

/// A dividend that is not paid yet.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receivable {
    pub dividend: u64,
    pub ex_at_ms: i64,
    pub payable_at_ms: Option<i64>,
    pub amount: Amount,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenOrder {
    pub order: u64,
    pub side: Side,
    pub quantity: Amount,
    pub submitted_at_ms: i64,
    pub target_open_ms: i64,
    pub stop_loss_rate: Option<Amount>,
    pub take_profit_rate: Option<Amount>,
}

/// Prices at which the whole position is sold.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExitLevels {
    pub stop_loss: Option<Amount>,
    pub take_profit: Option<Amount>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Applied {
    New {
        state: Box<State>,
        entries: Vec<Entry>,
    },
    /// The last event was sent again. Nothing changed.
    Repeated,
}

fn hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
    }
    format!("{:x}", hasher.finalize())
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("kernel values are plain JSON")
}

fn valid_time(time: i64) -> bool {
    (0..=MAX_TIME_MS).contains(&time)
}

impl State {
    pub fn open(
        terms: TradingTerms,
        opening_cash: Amount,
        same_instant_fill: bool,
        opened_at_ms: i64,
    ) -> Result<Self, Refusal> {
        let account = Account::open(&terms, opening_cash)?;
        require(valid_time(opened_at_ms), Refusal::Time)?;
        let mut state = Self {
            version: EXECUTION_KERNEL_VERSION.into(),
            terms,
            same_instant_fill,
            account,
            seq: 0,
            chain: String::new(),
            previous_chain: None,
            observed_at_ms: opened_at_ms,
            market_at_ms: opened_at_ms,
            reduce_only: false,
            order: None,
            levels: None,
            last_price: None,
            receivables: Vec::new(),
            last_fill_at_ms: None,
            last_split_at_ms: None,
            open_count_at_ms: None,
            actions: Vec::new(),
        };
        // The chain starts from the opened account, its terms included.
        state.chain = hash(&[&json(&state)]);
        Ok(state)
    }

    /// Reads a checkpoint.
    pub fn restore(text: &str) -> Result<Self, Refusal> {
        let state: Self = serde_json::from_str(text).map_err(|_| Refusal::State)?;
        state.check()?;
        Ok(state)
    }

    pub fn checkpoint(&self) -> String {
        json(self)
    }

    /// Worth of the account at the last known price.
    pub fn value(&self) -> Result<Valuation, Refusal> {
        // Without a price nothing was ever bought.
        mark(
            &self.account,
            &self.terms,
            self.last_price.unwrap_or(Amount::ONE),
            self.receivable()?,
        )
    }

    fn receivable(&self) -> Result<Amount, Refusal> {
        self.receivables
            .iter()
            .try_fold(Amount::ZERO, |sum, item| Ok(sum.plus(item.amount)?))
    }

    /// What every state that came from `open` and `apply` fulfils.
    fn check(&self) -> Result<(), Refusal> {
        self.terms.validate()?;
        let account = &self.account;
        let holds = account.quantity.is_positive();
        let chain = |text: &String| {
            text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        let order = self.order.as_ref().map_or(true, |order| {
            order.order <= self.seq
                && order.quantity.is_positive()
                && order.submitted_at_ms <= self.observed_at_ms
                && order.target_open_ms >= order.submitted_at_ms
                && match order.side {
                    Side::Buy => !self.reduce_only,
                    Side::Sell => order.quantity <= account.quantity,
                }
        });
        require(
            self.version == EXECUTION_KERNEL_VERSION
                && !account.cash.is_negative()
                && !account.quantity.is_negative()
                && account.quantity.is_multiple_of(self.terms.lot_size)
                && !account.cost_basis.is_negative()
                && (holds || account.cost_basis == Amount::ZERO)
                && (holds || self.levels.is_none())
                && (!holds || self.last_price.is_some_and(Amount::is_positive))
                && account
                    .cash
                    .plus(account.cost_basis)?
                    .plus(self.receivable()?)?
                    == account
                        .opening_cash
                        .plus(account.realized)?
                        .plus(account.dividends)?
                && self.receivables.iter().all(|item| {
                    item.dividend <= self.seq
                        && item.amount.is_positive()
                        && item.ex_at_ms <= self.market_at_ms
                })
                && self
                    .receivables
                    .windows(2)
                    .all(|pair| pair[0].dividend < pair[1].dividend)
                && [
                    self.last_fill_at_ms,
                    self.last_split_at_ms,
                    self.open_count_at_ms,
                ]
                .iter()
                .all(|time| time.map_or(true, |time| time <= self.market_at_ms))
                && self.actions.iter().all(|id| valid_id(id))
                && valid_time(self.market_at_ms)
                && valid_time(self.observed_at_ms)
                && self.market_at_ms <= self.observed_at_ms
                && chain(&self.chain)
                && self
                    .previous_chain
                    .as_ref()
                    .map_or(self.seq == 0, |text| self.seq > 0 && chain(text))
                && order,
            Refusal::State,
        )
    }

    /// Applies the next event. A refusal leaves nothing behind: the caller
    /// still holds the old state.
    pub fn apply(&self, event: &Event) -> Result<Applied, Refusal> {
        self.check()?;
        let text = json(event);
        if event.seq == self.seq {
            let previous = self.previous_chain.as_deref().ok_or(Refusal::OldEvent)?;
            require(
                hash(&[previous, &text]) == self.chain,
                Refusal::ConflictingEvent,
            )?;
            return Ok(Applied::Repeated);
        }
        require(event.seq > self.seq, Refusal::OldEvent)?;
        require(event.seq == self.seq + 1, Refusal::MissingEvent)?;
        require(
            valid_time(event.observed_at_ms) && event.observed_at_ms >= self.observed_at_ms,
            Refusal::Time,
        )?;

        let mut next = self.clone();
        next.seq = event.seq;
        next.observed_at_ms = event.observed_at_ms;
        next.previous_chain = Some(self.chain.clone());
        next.chain = hash(&[&self.chain, &text]);
        let mut entries = Vec::new();
        match &event.action {
            Action::SubmitOrder {
                side,
                quantity,
                decided_at_ms,
                target_open_ms,
                stop_loss_rate,
                take_profit_rate,
            } => {
                require(
                    valid_time(*decided_at_ms) && *decided_at_ms <= event.observed_at_ms,
                    Refusal::Time,
                )?;
                next.submit(OpenOrder {
                    order: event.seq,
                    side: *side,
                    quantity: *quantity,
                    submitted_at_ms: event.observed_at_ms,
                    target_open_ms: *target_open_ms,
                    stop_loss_rate: *stop_loss_rate,
                    take_profit_rate: *take_profit_rate,
                })?;
            }
            Action::Fill {
                order,
                at_ms,
                price,
            } => next.fill(*order, *at_ms, *price, &mut entries)?,
            Action::CloseOrder { order, reason } => {
                let open = next.take_order(*order)?;
                let reached = event.observed_at_ms >= open.target_open_ms;
                let end = match reason {
                    CloseReason::Cancelled => OrderEnd::Cancelled,
                    CloseReason::Expired => OrderEnd::Expired,
                };
                // Once the target time is there, only a missing price ends an
                // order. Otherwise bad fills could be cancelled in hindsight.
                require(reached == (end == OrderEnd::Expired), Refusal::Time)?;
                entries.push(ended(&open, end, open.quantity));
            }
            Action::Bar {
                open_at_ms,
                close_at_ms,
                open,
                high,
                low,
                close,
            } => next.bar(
                (*open_at_ms, *close_at_ms),
                [*open, *high, *low, *close],
                &mut entries,
            )?,
            Action::Dividend {
                action_id,
                at_ms,
                amount_per_share,
                payable_at_ms,
                counted,
            } => next.dividend(
                action_id,
                *at_ms,
                *amount_per_share,
                *payable_at_ms,
                *counted,
                &mut entries,
            )?,
            Action::PayDividend { dividend, at_ms } => {
                next.pay_dividend(*dividend, *at_ms, &mut entries)?;
            }
            Action::Split {
                action_id,
                at_ms,
                new_shares,
                old_shares,
                fraction_price,
            } => next.split(
                action_id,
                *at_ms,
                (*new_shares, *old_shares),
                *fraction_price,
                &mut entries,
            )?,
            Action::ReduceOnly {} => {
                next.reduce_only = true;
                if let Some(order) = next.order.take_if(|order| order.side == Side::Buy) {
                    entries.push(ended(&order, OrderEnd::ReduceOnly, order.quantity));
                }
            }
        }
        Ok(Applied::New {
            state: Box::new(next),
            entries,
        })
    }

    fn submit(&mut self, order: OpenOrder) -> Result<(), Refusal> {
        require(self.order.is_none(), Refusal::OrderOpen)?;
        require(
            order.quantity.is_positive() && order.quantity.is_multiple_of(self.terms.lot_size),
            Refusal::Quantity,
        )?;
        let earliest = order.submitted_at_ms + i64::from(!self.same_instant_fill);
        require(
            valid_time(order.target_open_ms) && order.target_open_ms >= earliest,
            Refusal::Time,
        )?;
        let (stop, target) = (order.stop_loss_rate, order.take_profit_rate);
        match order.side {
            Side::Buy => {
                require(!self.reduce_only, Refusal::ReduceOnly)?;
                require(
                    stop.map_or(true, |rate| rate.is_positive() && rate < Amount::ONE)
                        && target.map_or(true, Amount::is_positive),
                    Refusal::Level,
                )?;
            }
            Side::Sell => {
                require(stop.is_none() && target.is_none(), Refusal::Level)?;
                require(order.quantity <= self.account.quantity, Refusal::Holdings)?;
            }
        }
        self.order = Some(order);
        Ok(())
    }

    fn take_order(&mut self, number: u64) -> Result<OpenOrder, Refusal> {
        self.order
            .take_if(|order| order.order == number)
            .ok_or(Refusal::UnknownOrder)
    }

    pub(super) fn require_no_order_before(&self, at_ms: i64) -> Result<(), Refusal> {
        require(
            self.order
                .as_ref()
                .map_or(true, |order| order.target_open_ms >= at_ms),
            Refusal::OrderDue,
        )
    }

    /// The market moved on to `at_ms`, and the program knows.
    pub(super) fn advance(&mut self, at_ms: i64) -> Result<(), Refusal> {
        require(
            at_ms >= self.market_at_ms && at_ms <= self.observed_at_ms,
            Refusal::Time,
        )?;
        self.market_at_ms = at_ms;
        Ok(())
    }

    fn fill(
        &mut self,
        number: u64,
        at_ms: i64,
        price: Amount,
        entries: &mut Vec<Entry>,
    ) -> Result<(), Refusal> {
        let order = self.take_order(number)?;
        require(at_ms == order.target_open_ms, Refusal::WrongOpen)?;
        self.advance(at_ms)?;
        self.last_price = Some(price);
        self.last_fill_at_ms = Some(at_ms);
        let traded = match order.side {
            Side::Buy => buy(&self.account, &self.terms, order.quantity, price),
            Side::Sell => sell(&self.account, &self.terms, order.quantity, price),
        };
        let (account, booking) = match traded {
            Ok(traded) => traded,
            Err(Refusal::Cash) => {
                entries.push(ended(&order, OrderEnd::Cash, order.quantity));
                return Ok(());
            }
            Err(Refusal::BelowMinimum) => {
                entries.push(ended(&order, OrderEnd::BelowMinimum, order.quantity));
                return Ok(());
            }
            Err(refusal) => return Err(refusal),
        };
        self.account = account;
        if order.side == Side::Buy {
            self.levels = self.levels_from(&order, booking.price)?;
        } else if !self.account.quantity.is_positive() {
            self.levels = None;
        }
        let unfilled = order.quantity.minus(booking.quantity)?;
        let end = if unfilled.is_positive() {
            OrderEnd::Cash
        } else {
            OrderEnd::Filled
        };
        entries.push(Entry::Traded {
            cause: TradeCause::Order,
            at_ms,
            booking,
        });
        entries.push(ended(&order, end, unfilled));
        Ok(())
    }

    /// The stop is rounded down and the target up: both are a little worse for
    /// the account than the exact fraction.
    fn levels_from(&self, order: &OpenOrder, paid: Amount) -> Result<Option<ExitLevels>, Refusal> {
        let step = self.terms.price_step;
        let level = |rate: Option<Amount>, stop: bool| -> Result<Option<Amount>, Refusal> {
            let Some(rate) = rate else { return Ok(None) };
            Ok(Some(if stop {
                paid.times(Amount::ONE.minus(rate)?, step, Rounding::Down)?
                    .max(step)
            } else {
                paid.times(Amount::ONE.plus(rate)?, step, Rounding::Up)?
            }))
        };
        let levels = ExitLevels {
            stop_loss: level(order.stop_loss_rate, true)?,
            take_profit: level(order.take_profit_rate, false)?,
        };
        Ok((levels.stop_loss.is_some() || levels.take_profit.is_some()).then_some(levels))
    }

    fn bar(
        &mut self,
        (open_at_ms, close_at_ms): (i64, i64),
        [open, high, low, close]: [Amount; 4],
        entries: &mut Vec<Entry>,
    ) -> Result<(), Refusal> {
        require(
            low.is_positive() && low <= open.min(close) && high >= open.max(close),
            Refusal::Bar,
        )?;
        require(open_at_ms < close_at_ms, Refusal::Bar)?;
        // What happened inside an earlier bar is over.
        require(open_at_ms >= self.market_at_ms, Refusal::Time)?;
        self.require_no_order_before(close_at_ms)?;
        self.advance(close_at_ms)?;
        self.last_price = Some(close);
        let Some(levels) = &self.levels else {
            return Ok(());
        };
        // The order inside the bar is unknown, so the stop comes first. A gap
        // beyond a level trades at the opening price.
        let (cause, base) = match (levels.stop_loss, levels.take_profit) {
            (Some(stop), _) if low <= stop => (TradeCause::StopLoss, open.min(stop)),
            (_, Some(target)) if high >= target => (TradeCause::TakeProfit, open.max(target)),
            _ => return Ok(()),
        };
        match sell(&self.account, &self.terms, self.account.quantity, base) {
            Ok((account, booking)) => {
                self.account = account;
                self.levels = None;
                entries.push(Entry::Traded {
                    cause,
                    at_ms: close_at_ms,
                    booking,
                });
                if let Some(order) = self.order.take_if(|order| order.side == Side::Sell) {
                    entries.push(ended(&order, OrderEnd::PositionClosed, order.quantity));
                }
                Ok(())
            }
            Err(refusal @ (Refusal::Cash | Refusal::BelowMinimum | Refusal::Price)) => {
                entries.push(Entry::ExitFailed {
                    cause,
                    reason: refusal.code().into(),
                });
                Ok(())
            }
            Err(refusal) => Err(refusal),
        }
    }
}

pub(super) fn ended(order: &OpenOrder, end: OrderEnd, unfilled: Amount) -> Entry {
    Entry::OrderEnded {
        order: order.order,
        end,
        unfilled,
    }
}

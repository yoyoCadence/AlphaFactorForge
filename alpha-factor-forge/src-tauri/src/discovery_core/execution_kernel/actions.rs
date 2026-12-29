//! Dividends and splits. Both change the price without changing what the
//! account is worth, so everything that is measured in the price follows.

use super::event::{CountedShares, Entry, OrderEnd};
use super::refusal::require;
use super::state::{ended, Receivable, State};
use super::{Amount, Refusal, Rounding};

pub(super) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

impl State {
    /// Each counts once, before the opening trade of its moment.
    fn before_the_opening(&mut self, action_id: &str, at_ms: i64) -> Result<(), Refusal> {
        require(valid_id(action_id), Refusal::ActionId)?;
        require(
            self.actions.iter().all(|id| id != action_id),
            Refusal::DuplicateAction,
        )?;
        self.actions.push(action_id.into());
        require(self.last_fill_at_ms != Some(at_ms), Refusal::LateAction)?;
        self.require_no_order_before(at_ms)?;
        self.advance(at_ms)
    }

    pub(super) fn dividend(
        &mut self,
        action_id: &str,
        at_ms: i64,
        amount_per_share: Amount,
        payable_at_ms: Option<i64>,
        counted: Option<CountedShares>,
        entries: &mut Vec<Entry>,
    ) -> Result<(), Refusal> {
        require(
            amount_per_share.is_positive()
                && self
                    .last_price
                    .map_or(true, |price| amount_per_share < price)
                && payable_at_ms.map_or(true, |time| time >= at_ms),
            Refusal::Dividend,
        )?;
        self.before_the_opening(action_id, at_ms)?;
        let split_done = self.last_split_at_ms == Some(at_ms);
        require(
            split_done == (counted == Some(CountedShares::AfterSplit)),
            Refusal::CountedShares,
        )?;
        if counted.is_none() {
            self.open_count_at_ms = Some(at_ms);
        }
        let amount =
            self.account
                .quantity
                .times(amount_per_share, self.terms.money_step, Rounding::Down)?;
        if amount.is_positive() {
            self.account.dividends = self.account.dividends.plus(amount)?;
            self.receivables.push(Receivable {
                dividend: self.seq,
                ex_at_ms: at_ms,
                payable_at_ms,
                amount,
            });
        }
        if let Some(price) = &mut self.last_price {
            *price = price.minus(amount_per_share)?;
        }
        // The price falls by the dividend, which is no loss, so the stop goes
        // down with it. The target stays: it is only harder to reach.
        let step = self.terms.price_step;
        if let Some(stop) = self.levels.as_mut().and_then(|l| l.stop_loss.as_mut()) {
            let lower = stop.minus(amount_per_share)?;
            *stop = lower.times(Amount::ONE, step, Rounding::Down)?.max(step);
        }
        entries.push(Entry::DividendAccrued {
            dividend: self.seq,
            amount,
        });
        Ok(())
    }

    pub(super) fn pay_dividend(
        &mut self,
        dividend: u64,
        at_ms: i64,
        entries: &mut Vec<Entry>,
    ) -> Result<(), Refusal> {
        let index = self
            .receivables
            .iter()
            .position(|item| item.dividend == dividend)
            .ok_or(Refusal::UnknownDividend)?;
        let item = self.receivables.remove(index);
        require(
            item.payable_at_ms.map_or(true, |time| time == at_ms),
            Refusal::Time,
        )?;
        self.advance(at_ms)?;
        self.account.cash = self.account.cash.plus(item.amount)?;
        entries.push(Entry::DividendPaid {
            dividend,
            amount: item.amount,
        });
        Ok(())
    }

    pub(super) fn split(
        &mut self,
        action_id: &str,
        at_ms: i64,
        (new, old): (u32, u32),
        fraction_price: Option<Amount>,
        entries: &mut Vec<Entry>,
    ) -> Result<(), Refusal> {
        require(new > 0 && old > 0, Refusal::Split)?;
        require(
            fraction_price.map_or(true, Amount::is_positive),
            Refusal::Price,
        )?;
        self.before_the_opening(action_id, at_ms)?;
        require(self.open_count_at_ms != Some(at_ms), Refusal::CountedShares)?;
        self.last_split_at_ms = Some(at_ms);

        let (lot, money, tick) = (
            self.terms.lot_size,
            self.terms.money_step,
            self.terms.price_step,
        );
        let before = self.account.quantity;
        let all = before.scaled(new, old, Amount::UNIT, Rounding::Down)?;
        let after = all.times(Amount::ONE, lot, Rounding::Down)?;
        let fraction = all.minus(after)?;
        let (mut cash_delta, mut realized) = (Amount::ZERO, Amount::ZERO);
        if fraction.is_positive() {
            let price = fraction_price.ok_or(Refusal::FractionPrice)?;
            cash_delta = fraction.times(price, money, Rounding::Down)?;
            let released = self.account.cost_basis.share(fraction, all, money)?;
            realized = cash_delta.minus(released)?;
            self.account.cash = self.account.cash.plus(cash_delta)?;
            self.account.cost_basis = self.account.cost_basis.minus(released)?;
            self.account.realized = self.account.realized.plus(realized)?;
        }
        self.account.quantity = after;

        if let Some(price) = &mut self.last_price {
            *price = price.scaled(old, new, Amount::UNIT, Rounding::Down)?;
            require(price.is_positive(), Refusal::Split)?;
        }
        if !after.is_positive() {
            self.levels = None;
        }
        if let Some(levels) = &mut self.levels {
            for (level, rounding) in [
                (&mut levels.stop_loss, Rounding::Down),
                (&mut levels.take_profit, Rounding::Up),
            ] {
                if let Some(price) = level {
                    *price = price.scaled(old, new, tick, rounding)?.max(tick);
                }
            }
        }
        entries.push(Entry::Split {
            quantity_before: before,
            quantity_after: after,
            cash_delta,
            realized,
        });
        if let Some(mut order) = self.order.take() {
            let quantity = order.quantity.scaled(new, old, lot, Rounding::Down)?;
            if quantity.is_positive() {
                order.quantity = quantity;
                self.order = Some(order);
            } else {
                entries.push(ended(&order, OrderEnd::BelowMinimum, order.quantity));
            }
        }
        Ok(())
    }
}

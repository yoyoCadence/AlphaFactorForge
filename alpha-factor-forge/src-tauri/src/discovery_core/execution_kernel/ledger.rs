//! One cash account that holds one instrument: buying, selling and valuing.
//!
//! Every booking is rounded once, against the account: what it pays goes up to
//! the next money step, what it receives goes down. The books then match
//! exactly, without a tolerance:
//!
//! - cash = opening cash + the cash deltas of all bookings;
//! - equity - opening cash = realized + unrealized + dividends.

use serde::{Deserialize, Serialize};

use super::refusal::require;
use super::{Amount, Refusal, Rounding, TradingTerms};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Account {
    pub opening_cash: Amount,
    pub cash: Amount,
    pub quantity: Amount,
    /// What the held quantity cost, commission and tax included.
    pub cost_basis: Amount,
    pub realized: Amount,
    /// All dividends the account became entitled to, paid or not.
    pub dividends: Amount,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Booking {
    pub side: Side,
    /// Less than asked for when a purchase was cut to what the cash can pay.
    pub quantity: Amount,
    /// The observed price with slippage, rounded to the price step.
    pub price: Amount,
    pub notional: Amount,
    pub commission: Amount,
    pub tax: Amount,
    pub cash_delta: Amount,
    /// Zero for a purchase.
    pub realized: Amount,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Valuation {
    pub market_value: Amount,
    /// Dividends that are not paid yet.
    pub receivable: Amount,
    pub equity: Amount,
    pub unrealized: Amount,
}

impl Account {
    pub fn open(terms: &TradingTerms, opening_cash: Amount) -> Result<Self, Refusal> {
        terms.validate()?;
        require(
            opening_cash.is_positive() && opening_cash.is_multiple_of(terms.money_step),
            Refusal::OpeningCash,
        )?;
        Ok(Self {
            opening_cash,
            cash: opening_cash,
            quantity: Amount::ZERO,
            cost_basis: Amount::ZERO,
            realized: Amount::ZERO,
            dividends: Amount::ZERO,
        })
    }
}

/// The price a trade really gets: slippage is against the trader, and so is the
/// rounding to the price step.
fn fill_price(terms: &TradingTerms, side: Side, observed: Amount) -> Result<Amount, Refusal> {
    require(observed.is_positive(), Refusal::Price)?;
    let slippage = terms.costs.slippage_rate;
    let (factor, rounding) = match side {
        Side::Buy => (Amount::ONE.plus(slippage)?, Rounding::Up),
        Side::Sell => (Amount::ONE.minus(slippage)?, Rounding::Down),
    };
    let price = observed.times(factor, terms.price_step, rounding)?;
    require(price.is_positive(), Refusal::Price)?;
    Ok(price)
}

/// A booking without its realized result.
fn settle(
    terms: &TradingTerms,
    side: Side,
    quantity: Amount,
    price: Amount,
) -> Result<Booking, Refusal> {
    let (costs, step) = (&terms.costs, terms.money_step);
    let (rounding, tax_rate) = match side {
        Side::Buy => (Rounding::Up, costs.buy_tax_rate),
        Side::Sell => (Rounding::Down, costs.sell_tax_rate),
    };
    let notional = quantity.times(price, step, rounding)?;
    let commission = notional
        .times(costs.commission_rate, step, Rounding::Up)?
        .max(costs.minimum_commission);
    let tax = notional.times(tax_rate, step, Rounding::Up)?;
    let charges = commission.plus(tax)?;
    let cash_delta = match side {
        Side::Buy => Amount::ZERO.minus(notional.plus(charges)?)?,
        Side::Sell => notional.minus(charges)?,
    };
    Ok(Booking {
        side,
        quantity,
        price,
        notional,
        commission,
        tax,
        cash_delta,
        realized: Amount::ZERO,
    })
}

fn require_lots(terms: &TradingTerms, quantity: Amount) -> Result<(), Refusal> {
    require(
        quantity.is_positive() && quantity.is_multiple_of(terms.lot_size),
        Refusal::Quantity,
    )
}

/// The purchase of at most `quantity` that `funds` pay for, costs included.
fn largest_purchase(
    terms: &TradingTerms,
    funds: Amount,
    quantity: Amount,
    observed: Amount,
) -> Result<Booking, Refusal> {
    let price = fill_price(terms, Side::Buy, observed)?;
    let affordable = |lots: i128| -> Option<Booking> {
        // A purchase too large to express is too large to pay.
        let quantity = Amount::from_steps(lots, terms.lot_size).ok()?;
        let booking = settle(terms, Side::Buy, quantity, price).ok()?;
        let left = funds.plus(booking.cash_delta).ok()?;
        (!left.is_negative()).then_some(booking)
    };
    // The total grows with every lot, so the largest affordable number of lots
    // can be found by halving.
    let (mut paid, mut refused) = (0, quantity.steps(terms.lot_size) + 1);
    let mut booking = None;
    let mut lots = refused - 1;
    while refused - paid > 1 {
        match affordable(lots) {
            Some(found) => (paid, booking) = (lots, Some(found)),
            None => refused = lots,
        }
        lots = paid + (refused - paid) / 2;
    }
    let booking = booking.ok_or(Refusal::Cash)?;
    require(
        booking.notional >= terms.minimum_notional,
        Refusal::BelowMinimum,
    )?;
    Ok(booking)
}

/// The size of an order that spends at most `funds`, judged by the last
/// completed close. The price at the fill can still make it smaller.
pub fn affordable_quantity(
    terms: &TradingTerms,
    funds: Amount,
    last_close: Amount,
) -> Result<Amount, Refusal> {
    terms.validate()?;
    Ok(largest_purchase(terms, funds, Amount::MAX, last_close)?.quantity)
}

/// Buys `quantity` at `observed`, or the largest whole number of lots that the
/// cash pays for, costs included.
pub fn buy(
    account: &Account,
    terms: &TradingTerms,
    quantity: Amount,
    observed: Amount,
) -> Result<(Account, Booking), Refusal> {
    terms.validate()?;
    require_lots(terms, quantity)?;
    let booking = largest_purchase(terms, account.cash, quantity, observed)?;
    let next = Account {
        cash: account.cash.plus(booking.cash_delta)?,
        quantity: account.quantity.plus(booking.quantity)?,
        cost_basis: account.cost_basis.minus(booking.cash_delta)?,
        ..account.clone()
    };
    Ok((next, booking))
}

/// Sells exactly `quantity` at `observed`. The sold part takes its share of the
/// cost with it, rounded down; the last sale takes all that is left.
pub fn sell(
    account: &Account,
    terms: &TradingTerms,
    quantity: Amount,
    observed: Amount,
) -> Result<(Account, Booking), Refusal> {
    terms.validate()?;
    require_lots(terms, quantity)?;
    require(quantity <= account.quantity, Refusal::Holdings)?;
    let price = fill_price(terms, Side::Sell, observed)?;
    let mut booking = settle(terms, Side::Sell, quantity, price)?;
    require(
        booking.notional >= terms.minimum_notional,
        Refusal::BelowMinimum,
    )?;
    let cash = account.cash.plus(booking.cash_delta)?;
    require(!cash.is_negative(), Refusal::Cash)?;
    // The basis is a whole number of money steps, so the last sale takes all of it.
    let released = account
        .cost_basis
        .share(quantity, account.quantity, terms.money_step)?;
    booking.realized = booking.cash_delta.minus(released)?;
    let next = Account {
        cash,
        quantity: account.quantity.minus(quantity)?,
        cost_basis: account.cost_basis.minus(released)?,
        realized: account.realized.plus(booking.realized)?,
        ..account.clone()
    };
    Ok((next, booking))
}

/// What the account is worth at a raw price, before the costs of selling.
pub fn mark(
    account: &Account,
    terms: &TradingTerms,
    price: Amount,
    receivable: Amount,
) -> Result<Valuation, Refusal> {
    terms.validate()?;
    require(price.is_positive(), Refusal::Price)?;
    let market_value = account
        .quantity
        .times(price, terms.money_step, Rounding::Down)?;
    Ok(Valuation {
        market_value,
        receivable,
        equity: account.cash.plus(market_value)?.plus(receivable)?,
        unrealized: market_value.minus(account.cost_basis)?,
    })
}

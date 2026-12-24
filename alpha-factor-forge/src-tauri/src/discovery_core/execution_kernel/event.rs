//! What can happen to an account, and what came of it.

use serde::{Deserialize, Serialize};

use super::{Amount, Booking, Side};

/// `seq` counts from 1 without gaps. An event is stored and hashed as its JSON
/// text, so the order of the fields is part of the contract.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Event {
    pub seq: u64,
    /// When the program learned of it.
    pub observed_at_ms: i64,
    pub action: Action,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    /// An order for one opening price. Its number is the event's `seq`.
    SubmitOrder {
        side: Side,
        quantity: Amount,
        decided_at_ms: i64,
        target_open_ms: i64,
        /// Distance from the fill price, as a fraction. Purchases only.
        stop_loss_rate: Option<Amount>,
        take_profit_rate: Option<Amount>,
    },
    /// The price at which the market opened at the order's target time.
    Fill {
        order: u64,
        at_ms: i64,
        price: Amount,
    },
    CloseOrder {
        order: u64,
        reason: CloseReason,
    },
    /// A completed bar: it can reach the stop or the target, and its close
    /// values the account.
    Bar {
        open_at_ms: i64,
        close_at_ms: i64,
        open: Amount,
        high: Amount,
        low: Amount,
        close: Amount,
    },
    /// From now on the account only sells.
    ReduceOnly {},
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CloseReason {
    /// Withdrawn before the target time.
    Cancelled,
    /// The target time passed and no price is known for it.
    Expired,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Entry {
    Traded {
        cause: TradeCause,
        /// For a stop or a target the end of its bar: when it was known.
        at_ms: i64,
        booking: Booking,
    },
    /// Every order ends exactly once.
    OrderEnded {
        order: u64,
        end: OrderEnd,
        unfilled: Amount,
    },
    /// The stop or the target was reached but the sale is not possible. The
    /// position and its levels stay.
    ExitFailed { cause: TradeCause, reason: String },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TradeCause {
    Order,
    StopLoss,
    TakeProfit,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderEnd {
    Filled,
    /// The cash did not pay for all of it, or for any of it.
    Cash,
    BelowMinimum,
    Cancelled,
    Expired,
    /// A stop or target sold the position that the order was to sell.
    PositionClosed,
    ReduceOnly,
}

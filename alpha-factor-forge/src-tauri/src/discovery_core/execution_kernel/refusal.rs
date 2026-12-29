//! Why the kernel refused something. A refusal never changes an account.

use super::{AmountError, TermsError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Terms(TermsError),
    /// The opening cash is not positive or not a whole number of money steps.
    OpeningCash,
    /// Not a positive whole number of lots.
    Quantity,
    /// Not positive, or nothing is left of it after slippage.
    Price,
    /// The cash does not even pay for one lot, or not for the costs of a sale.
    Cash,
    /// Worth less than the venue's minimum.
    BelowMinimum,
    /// More than the account holds. Nothing can be sold short.
    Holdings,
    OutOfRange,
    /// The checkpoint does not fit together, or is of another version.
    State,
    /// Already applied, but not the last event.
    OldEvent,
    /// Not the next event: something in between is missing.
    MissingEvent,
    /// The number of the last event with other content.
    ConflictingEvent,
    /// Out of order, from the future, or an order for the past.
    Time,
    /// One order at a time.
    OrderOpen,
    UnknownOrder,
    /// The account only sells.
    ReduceOnly,
    /// A stop or target rate that makes no sense, or one on a sale.
    Level,
    /// The price belongs to another time than the order's.
    WrongOpen,
    Bar,
    /// This goes beyond the order's target time: fill or close it first.
    OrderDue,
    /// Not positive, not less than the price, or payable before the ex-date.
    Dividend,
    UnknownDividend,
    /// A split at the same moment, and it is not said which shares count.
    CountedShares,
    /// Zero shares, or so many that the price can no longer be written.
    Split,
    /// A fraction of a lot is left over and no price is given for it.
    FractionPrice,
    /// The opening trade of that moment is already booked.
    LateAction,
    /// Not 1 to 64 letters, digits and `.`, `_`, `:`, `-`.
    ActionId,
    /// This dividend or split is already applied.
    DuplicateAction,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::Terms(error) => error.code(),
            Self::OpeningCash => "invalid_opening_cash",
            Self::Quantity => "invalid_quantity",
            Self::Price => "invalid_price",
            Self::Cash => "insufficient_cash",
            Self::BelowMinimum => "below_minimum",
            Self::Holdings => "insufficient_holdings",
            Self::OutOfRange => "out_of_range",
            Self::State => "invalid_state",
            Self::OldEvent => "old_event",
            Self::MissingEvent => "missing_event",
            Self::ConflictingEvent => "conflicting_event",
            Self::Time => "invalid_time",
            Self::OrderOpen => "order_open",
            Self::UnknownOrder => "unknown_order",
            Self::ReduceOnly => "reduce_only",
            Self::Level => "invalid_level",
            Self::WrongOpen => "wrong_open",
            Self::Bar => "invalid_bar",
            Self::OrderDue => "order_due",
            Self::Dividend => "invalid_dividend",
            Self::UnknownDividend => "unknown_dividend",
            Self::CountedShares => "ambiguous_dividend",
            Self::Split => "invalid_split",
            Self::FractionPrice => "missing_fraction_price",
            Self::LateAction => "late_action",
            Self::ActionId => "invalid_action_id",
            Self::DuplicateAction => "duplicate_action",
        }
    }
}

impl From<AmountError> for Refusal {
    fn from(_: AmountError) -> Self {
        Self::OutOfRange
    }
}

impl From<TermsError> for Refusal {
    fn from(error: TermsError) -> Self {
        Self::Terms(error)
    }
}

pub(super) fn require(ok: bool, refusal: Refusal) -> Result<(), Refusal> {
    if ok {
        Ok(())
    } else {
        Err(refusal)
    }
}

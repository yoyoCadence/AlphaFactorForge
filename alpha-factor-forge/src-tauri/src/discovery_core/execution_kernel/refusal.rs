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

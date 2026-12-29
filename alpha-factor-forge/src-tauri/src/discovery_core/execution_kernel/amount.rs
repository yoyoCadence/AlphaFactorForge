//! Exact numbers with eight decimals.
//!
//! Prices, quantities, rates and money are whole numbers of 0.00000001.
//! Floating point cannot count lots: `(0.3 / 0.1).floor()` is 2.

use std::fmt;
use std::str::FromStr;

use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

const DECIMALS: usize = 8;
const SCALE: i128 = 100_000_000;
/// 100 billion. The product of two amounts within it fits an `i128`.
const MAX_UNITS: i128 = 10_000_000_000_000_000_000;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Amount(i128);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AmountError {
    /// Not the one canonical text of a number with at most eight decimals.
    Malformed,
    /// Beyond 100 billion in either direction.
    OutOfRange,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Rounding {
    Down,
    Up,
}

impl Amount {
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(SCALE);
    pub const MAX: Self = Self(MAX_UNITS);
    /// The smallest positive amount.
    pub const UNIT: Self = Self(1);

    fn checked(units: i128) -> Result<Self, AmountError> {
        if units.abs() <= MAX_UNITS {
            Ok(Self(units))
        } else {
            Err(AmountError::OutOfRange)
        }
    }

    pub fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn is_multiple_of(self, step: Self) -> bool {
        step.0 > 0 && self.0 % step.0 == 0
    }

    pub fn plus(self, other: Self) -> Result<Self, AmountError> {
        Self::checked(self.0 + other.0)
    }

    pub fn minus(self, other: Self) -> Result<Self, AmountError> {
        Self::checked(self.0 - other.0)
    }

    /// The exact product, rounded once to a multiple of `step`. `Down` is
    /// towards minus infinity, `Up` towards plus infinity. `step` is positive.
    pub(super) fn times(
        self,
        other: Self,
        step: Self,
        rounding: Rounding,
    ) -> Result<Self, AmountError> {
        Self::ratio(self.0 * other.0, step.0 * SCALE, step, rounding)
    }

    /// `self * part / whole` without rounding in between. `whole` is positive.
    pub(super) fn share(self, part: Self, whole: Self, step: Self) -> Result<Self, AmountError> {
        // self * part is at most 10^38, so the step cannot be multiplied in.
        // Rounding down twice equals rounding down once.
        let units = (self.0 * part.0).div_euclid(whole.0);
        Self::ratio(units, step.0, step, Rounding::Down)
    }

    /// `self * numerator / denominator`, rounded once. `denominator` is positive.
    pub(super) fn scaled(
        self,
        numerator: u32,
        denominator: u32,
        step: Self,
        rounding: Rounding,
    ) -> Result<Self, AmountError> {
        Self::ratio(
            self.0 * i128::from(numerator),
            step.0 * i128::from(denominator),
            step,
            rounding,
        )
    }

    /// The number of whole steps in it, as an amount of steps.
    pub(super) fn steps(self, step: Self) -> i128 {
        self.0.div_euclid(step.0)
    }

    pub(super) fn from_steps(count: i128, step: Self) -> Result<Self, AmountError> {
        Self::checked(count.checked_mul(step.0).ok_or(AmountError::OutOfRange)?)
    }

    fn ratio(
        numerator: i128,
        divisor: i128,
        step: Self,
        rounding: Rounding,
    ) -> Result<Self, AmountError> {
        let down = numerator.div_euclid(divisor);
        let up = rounding == Rounding::Up && numerator.rem_euclid(divisor) != 0;
        Self::from_steps(down + i128::from(up), step)
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let units = self.0.unsigned_abs();
        let (whole, rest) = (units / SCALE as u128, units % SCALE as u128);
        if self.0 < 0 {
            f.write_str("-")?;
        }
        write!(f, "{whole}")?;
        if rest > 0 {
            let decimals = format!("{rest:0DECIMALS$}");
            write!(f, ".{}", decimals.trim_end_matches('0'))?;
        }
        Ok(())
    }
}

impl FromStr for Amount {
    type Err = AmountError;

    /// Accepts exactly what `Display` writes, so equal numbers have equal text.
    fn from_str(text: &str) -> Result<Self, AmountError> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (whole, decimals) = digits.split_once('.').unwrap_or((digits, ""));
        let plain = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.is_empty() || !plain(whole) || !plain(decimals) || decimals.len() > DECIMALS {
            return Err(AmountError::Malformed);
        }
        if whole.len() > 12 {
            return Err(AmountError::OutOfRange);
        }
        let units: i128 = format!("{whole}{decimals:0<DECIMALS$}")
            .parse()
            .map_err(|_| AmountError::Malformed)?;
        let amount = Self::checked(if text.starts_with('-') { -units } else { units })?;
        if amount.to_string() == text {
            Ok(amount)
        } else {
            Err(AmountError::Malformed)
        }
    }
}

impl Serialize for Amount {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(|error| match error {
            AmountError::Malformed => D::Error::custom(format!(
                "{text:?} is not a plain decimal number with at most 8 decimals"
            )),
            AmountError::OutOfRange => D::Error::custom(format!("{text:?} is beyond 100000000000")),
        })
    }
}

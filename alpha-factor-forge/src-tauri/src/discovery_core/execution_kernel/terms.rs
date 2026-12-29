//! What a venue and a broker ask: units, steps and costs. The caller supplies
//! every number; the kernel neither has defaults nor judges whether a profile
//! was confirmed.

use serde::{Deserialize, Serialize};

use super::Amount;
use crate::discovery_core::etf::NativeCurrency;

/// The fields of P08's `EtfCostProfile` with exact numbers. Rates are fractions
/// of the traded amount (0.001425 is 0.1425%).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CostProfile {
    pub version: String,
    pub commission_rate: Amount,
    pub minimum_commission: Amount,
    pub slippage_rate: Amount,
    pub buy_tax_rate: Amount,
    pub sell_tax_rate: Amount,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TradingTerms {
    pub currency: NativeCurrency,
    /// Smallest amount of money that is booked.
    pub money_step: Amount,
    /// Orders are whole multiples of it.
    pub lot_size: Amount,
    /// Fill prices are whole multiples of it.
    pub price_step: Amount,
    /// Smallest value of a fill. Zero when the venue has none.
    pub minimum_notional: Amount,
    pub costs: CostProfile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TermsError {
    Step,
    Minimum,
    Rate,
    CostVersion,
}

impl TermsError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Step => "invalid_step",
            Self::Minimum => "invalid_minimum",
            Self::Rate => "invalid_rate",
            Self::CostVersion => "missing_cost_version",
        }
    }
}

impl TradingTerms {
    pub fn validate(&self) -> Result<(), TermsError> {
        let check = |ok: bool, error| if ok { Ok(()) } else { Err(error) };
        check(
            [self.money_step, self.lot_size, self.price_step]
                .iter()
                .all(|step| step.is_positive()),
            TermsError::Step,
        )?;
        check(
            !self.minimum_notional.is_negative()
                && !self.costs.minimum_commission.is_negative()
                && self
                    .costs
                    .minimum_commission
                    .is_multiple_of(self.money_step),
            TermsError::Minimum,
        )?;
        let costs = &self.costs;
        check(
            [
                costs.commission_rate,
                costs.slippage_rate,
                costs.buy_tax_rate,
                costs.sell_tax_rate,
            ]
            .iter()
            .all(|rate| !rate.is_negative() && *rate < Amount::ONE),
            TermsError::Rate,
        )?;
        check(!costs.version.trim().is_empty(), TermsError::CostVersion)
    }
}

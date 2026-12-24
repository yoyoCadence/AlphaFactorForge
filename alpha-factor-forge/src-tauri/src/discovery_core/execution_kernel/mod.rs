//! `execution-kernel-v1` (P18): the fill and accounting rules that paper
//! accounts and historical runs share. docs/execution-kernel-v1.md is the
//! contract, docs/plans/execution-kernel-v1.md the design.
//!
//! Everything here is pure: a function takes an account and returns a new one,
//! or a refusal that leaves the caller's account as it was. No strategy, price
//! source, clock, database or default cost lives here. Nothing uses this module
//! yet; `backtest-execution-v1` stays the engine of every existing run.

mod amount;
mod ledger;
mod refusal;
mod terms;
#[cfg(test)]
mod tests;

use amount::Rounding;
pub use amount::{Amount, AmountError};
pub use ledger::{buy, mark, sell, Account, Booking, Side, Valuation};
pub use refusal::Refusal;
pub use terms::{CostProfile, TermsError, TradingTerms};

pub const EXECUTION_KERNEL_VERSION: &str = "execution-kernel-v1";

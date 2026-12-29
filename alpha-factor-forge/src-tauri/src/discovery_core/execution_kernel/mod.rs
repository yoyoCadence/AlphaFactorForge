//! `execution-kernel-v1` (P18): the fill and accounting rules that paper
//! accounts and historical runs share. docs/execution-kernel-v1.md is the
//! contract, docs/plans/execution-kernel-v1.md the design.
//!
//! Everything here is pure: a function takes an account and returns a new one,
//! or a refusal that leaves the caller's account as it was. No strategy, price
//! source, clock, database or default cost lives here. Nothing uses this module
//! yet; `backtest-execution-v1` stays the engine of every existing run.

mod actions;
mod amount;
#[cfg(test)]
mod etf_comparison_tests;
mod event;
#[cfg(test)]
mod event_tests;
mod history;
#[cfg(test)]
mod history_tests;
mod ledger;
mod refusal;
mod state;
mod terms;
#[cfg(test)]
mod tests;

use amount::Rounding;
pub use amount::{Amount, AmountError};
pub use event::{Action, CloseReason, CountedShares, Entry, Event, OrderEnd, TradeCause};
pub use history::{
    run_history, HistoryBar, HistoryError, HistoryRules, HistoryRun, HistorySignals,
};
pub use ledger::{affordable_quantity, buy, mark, sell, Account, Booking, Side, Valuation};
pub use refusal::Refusal;
pub use state::{Applied, ExitLevels, OpenOrder, Receivable, State};
pub use terms::{CostProfile, TermsError, TradingTerms};

pub const EXECUTION_KERNEL_VERSION: &str = "execution-kernel-v1";

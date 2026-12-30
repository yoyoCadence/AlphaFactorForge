//! Pure computation modules for Strategy Discovery.

pub mod alpha_allocation;
pub mod alpha_reservations;
pub mod backtest;
pub mod benchmarks;
pub mod campaign;
pub mod config;
pub mod confirmation;
pub mod confirmation_candidates;
pub mod confirmation_contracts;
pub mod confirmation_history;
pub mod confirmation_v2;
pub mod dsl;
pub mod embargo;
pub mod enumerate;
pub mod etf;
pub mod etf_metrics;
pub mod execution_kernel;
pub mod gate;
pub mod identity;
pub mod indicators;
pub mod judge;
pub mod market_data;
pub mod market_foundation;
pub mod metrics;
pub mod noise_simulation;
pub mod noise_simulation_v2;
pub mod precision;
pub mod price_jump;
pub mod prng;
pub mod random_entry;
pub mod random_entry_v2;
pub mod score;
pub mod seed;
pub mod signals;
pub mod split;
pub mod train_context;
pub mod types;
pub mod walk_forward;
pub mod yearly_acceptance;
pub mod yearly_validation;

#[cfg(test)]
mod backtest_parity_tests;
#[cfg(test)]
mod benchmark_parity_tests;
#[cfg(test)]
mod etf_parity_tests;
#[cfg(test)]
mod gate_score_parity_tests;
#[cfg(test)]
mod indicator_parity_tests;
#[cfg(test)]
mod market_data_parity_tests;
#[cfg(test)]
mod market_foundation_parity_tests;
#[cfg(test)]
mod no_lookahead_tests;
#[cfg(test)]
mod parity_support;
#[cfg(test)]
mod random_entry_v2_tests;
#[cfg(test)]
mod runner_config_parity_tests;
#[cfg(test)]
mod signals_split_parity_tests;

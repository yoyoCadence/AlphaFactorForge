//! `yearly-acceptance-v1`: how often `yearly-validation-core-v1` passes
//! strategies without skill (docs/yearly-validation-core-v1.md §6).
//!
//! `research-confirmation-statistics-v2` was accepted on up to 1,024 bars with
//! noise of constant size. Here it meets 12 to 15 years of simulated ETF
//! returns with volatility in waves and fat tails, and rules that enter at
//! random, after wild days or after falls. Every simulation runs the real
//! functions from the returns to the p-value.
//!
//! The declaration is committed before the official run and nothing in it may
//! be edited in response to a result.
//!
//! Only `+ - * /` and square roots are used, so a report is the same on every
//! machine. Pure: threads and files belong to the runner
//! (`examples/yearly_acceptance.rs`).

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::confirmation::SplitMix64;
use super::confirmation_v2::CONFIRMATION_STATISTICS_V2_VERSION;
use super::noise_simulation::stream;
use super::noise_simulation_v2::{wilson_bounds_ppm, wilson_upper_within};
use super::yearly_validation::{
    choose_rule, independent_events, join_session, reselect_yearly, single_rule_accounts,
    timing_series, timing_test, yearly_folds, Account, Costs, Fund, SessionDay, SessionReturn,
    TimingRule, YearFold, YEARLY_VALIDATION_VERSION,
};

pub const YEARLY_ACCEPTANCE_VERSION: &str = "yearly-acceptance-v1";

const DOMAIN_MARKET: u64 = 0;
const DOMAIN_FUND: u64 = 1;
const DOMAIN_ENTRIES: u64 = 2;
const DOMAIN_BOOTSTRAP: u64 = 3;

/// Sessions generated and dropped before the first one used.
const WARMUP_SESSIONS: usize = 500;
/// Weight of the last variance. The last squared return has 0.10, or 0.03 after
/// a rise and 0.17 after a fall when falls are wilder.
const GARCH: f64 = 0.89;
/// Yearly volatility 19% and drift 10%, near 0050's.
const YEAR_VARIANCE: f64 = 0.19 * 0.19;
const YEAR_DRIFT: f64 = 0.10;
/// Share of a fund's variance that both funds have in common: 0050 and 0056
/// have a correlation of 0.83 over 20 sessions.
const COMMON: f64 = 0.83;
/// Sessions a rule looks back for a wild or a falling market.
const LOOKBACK: usize = 20;
/// Years before the first fold: the first fund's first year, then four to
/// choose from, as 2004 to 2008. The second fund is listed in the last one.
const TRAINING_YEARS: usize = 5;
const RULES: usize = 20;
const HOLDS: [usize; 4] = [5, 10, 20, 60];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Procedure {
    /// One fund, one rule fixed beforehand.
    Fixed,
    /// Two funds, 20 rules, one chosen before every year.
    Yearly,
    /// One fund, 20 rules, the one that did best on the tested sessions
    /// themselves. A control: it must pass far too often.
    Hindsight,
}

/// How simulated returns move. Both have fat tails and volatility in waves.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Returns {
    /// GARCH(1, 1): rises and falls make the next days equally wild.
    Garch,
    /// GJR-GARCH(1, 1): falls make them wilder, as in real stock indices.
    GarchWilderFalls,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Entries {
    Random,
    /// After 20 sessions with a high mean squared return.
    AfterWildDays,
    /// After a fall over 20 sessions.
    AfterFalls,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Expectation {
    /// The upper Wilson bound of every level's rate is at most
    /// `boundMultiplierPpm` of the level.
    AtMost,
    /// The lower Wilson bound is at least that.
    AtLeast,
    /// Only reported.
    Report,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cell {
    pub id: String,
    pub procedure: Procedure,
    pub returns: Returns,
    pub entries: Entries,
    /// Tested sessions, in `years` equal years.
    pub sessions: u64,
    pub years: u64,
    /// Sessions a position is held. Only for `fixed`; the others use 5, 10, 20
    /// and 60.
    pub hold: Option<u64>,
    /// Yearly gain over its own spread that is added to the sessions held.
    /// Only for `fixed` with random entries.
    pub ratio_ppm: u64,
    pub simulations: u64,
    pub expectation: Expectation,
    pub bound_multiplier_ppm: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcceptanceDeclaration {
    pub contract_version: String,
    pub statistic: String,
    pub seed: u64,
    pub bootstrap_samples: u64,
    pub levels_ppm: Vec<u64>,
    /// Chance per session of a random entry signal: one rule, 20 rules.
    pub fixed_entry_ppm: u64,
    pub listed_entry_ppm: u64,
    /// Mean squared return of the lookback over its long-run mean, from which
    /// a market is wild: one rule, then the five of the 20 rules.
    pub fixed_wild_ppm: u64,
    pub listed_wild_ppm: [u64; 5],
    /// Fall over the lookback in units of its long-run spread, likewise.
    pub fixed_fall_ppm: u64,
    pub listed_fall_ppm: [u64; 5],
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcceptanceError(pub String);

impl std::fmt::Display for AcceptanceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for AcceptanceError {}

fn fail<T>(message: impl std::fmt::Display) -> Result<T, AcceptanceError> {
    Err(AcceptanceError(format!(
        "{YEARLY_ACCEPTANCE_VERSION}: {message}"
    )))
}

impl AcceptanceDeclaration {
    /// Strict: unknown fields, floats and values outside the domain are errors.
    pub fn parse(text: &str) -> Result<Self, AcceptanceError> {
        let declaration: Self = match serde_json::from_str(text) {
            Ok(declaration) => declaration,
            Err(error) => return fail(error),
        };
        declaration.validate()?;
        Ok(declaration)
    }

    fn validate(&self) -> Result<(), AcceptanceError> {
        if self.contract_version != YEARLY_ACCEPTANCE_VERSION
            || self.statistic != CONFIRMATION_STATISTICS_V2_VERSION
        {
            return fail("wrong contractVersion or statistic");
        }
        let share = |ppm: u64| (1..1_000_000).contains(&ppm);
        let threshold = |ppm: u64| (1..=10_000_000).contains(&ppm);
        if self.seed > 9_007_199_254_740_991
            || !(1..=1_000_000).contains(&self.bootstrap_samples)
            || self.levels_ppm.is_empty()
            || !self.levels_ppm.iter().copied().all(share)
            || !share(self.fixed_entry_ppm)
            || !share(self.listed_entry_ppm)
            || !threshold(self.fixed_wild_ppm)
            || !threshold(self.fixed_fall_ppm)
            || !self.listed_wild_ppm.iter().copied().all(threshold)
            || !self.listed_fall_ppm.iter().copied().all(threshold)
        {
            return fail("a value is outside its domain");
        }
        for (index, cell) in self.cells.iter().enumerate() {
            let fixed = cell.procedure == Procedure::Fixed;
            let year = cell.sessions.checked_div(cell.years).unwrap_or(0);
            let sound = (1..=60).contains(&cell.years)
                && year * cell.years == cell.sessions
                && (61..=336).contains(&year)
                && cell.hold.is_some() == fixed
                && cell.hold.is_none_or(|hold| (1..=250).contains(&hold))
                && cell.ratio_ppm <= 10_000_000
                && (cell.ratio_ppm == 0 || (fixed && cell.entries == Entries::Random))
                && (1..=1_000_000).contains(&cell.simulations)
                && cell.bound_multiplier_ppm <= 1_000_000_000
                && self.cells[..index].iter().all(|other| other.id != cell.id);
            if !sound {
                return fail(format!("cell {:?} is outside its domain", cell.id));
            }
        }
        if self.cells.is_empty() {
            return fail("no cells");
        }
        Ok(())
    }
}

/// Uniform in `[0, 1)` from the top 53 bits.
fn uniform(rng: &mut SplitMix64) -> f64 {
    (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

/// Nearly standard normal: twelve uniforms minus six.
fn normal(rng: &mut SplitMix64) -> f64 {
    (0..12).map(|_| uniform(rng)).sum::<f64>() - 6.0
}

/// Nearly Student's t with 5 degrees of freedom, scaled to variance one.
fn fat_tailed(rng: &mut SplitMix64) -> f64 {
    let numerator = normal(rng);
    let squares: f64 = (0..5).map(|_| normal(rng)).map(|value| value * value).sum();
    // t = z / sqrt(squares / 5), and t has variance 5/3.
    numerator / (squares / 3.0).sqrt()
}

/// Returns with long-run variance one.
fn waves(rng: &mut SplitMix64, model: Returns, sessions: usize) -> Vec<f64> {
    let (after_rise, after_fall) = match model {
        Returns::Garch => (0.10, 0.10),
        Returns::GarchWilderFalls => (0.03, 0.17),
    };
    let mut variance = 1.0f64;
    let mut series = Vec::with_capacity(sessions);
    for session in 0..WARMUP_SESSIONS + sessions {
        let value = variance.sqrt() * fat_tailed(rng);
        let last = if value < 0.0 { after_fall } else { after_rise };
        variance = (1.0 - 0.10 - GARCH) + last * value * value + GARCH * variance;
        if session >= WARMUP_SESSIONS {
            series.push(value);
        }
    }
    series
}

/// What a simulated rule reads: which entry signals are on at this close.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Signals(u32);

/// Enters after signal `signal`, leaves after `hold` sessions.
#[derive(Clone, Copy, Debug)]
struct SignalRule {
    signal: usize,
    hold: usize,
}

impl TimingRule<Signals> for SignalRule {
    fn holds(&self, past: &[Signals], entered: Option<usize>) -> bool {
        match entered {
            Some(entered) => past.len() - entered < self.hold,
            None => past
                .last()
                .is_some_and(|signals| signals.0 >> self.signal & 1 == 1),
        }
    }
}

/// The entry thresholds of one cell, as many as it has distinct signals.
fn thresholds(declaration: &AcceptanceDeclaration, cell: &Cell) -> Vec<f64> {
    let (one, five) = match cell.entries {
        Entries::Random => {
            let (ppm, count) = match cell.procedure {
                Procedure::Fixed => (declaration.fixed_entry_ppm, 1),
                _ => (declaration.listed_entry_ppm, RULES),
            };
            return vec![ppm as f64 / 1e6; count];
        }
        Entries::AfterWildDays => (declaration.fixed_wild_ppm, declaration.listed_wild_ppm),
        Entries::AfterFalls => (declaration.fixed_fall_ppm, declaration.listed_fall_ppm),
    };
    match cell.procedure {
        Procedure::Fixed => vec![one as f64 / 1e6],
        _ => five.iter().map(|&ppm| ppm as f64 / 1e6).collect(),
    }
}

/// Signals that depend on nothing: the same for every fund.
fn random_signals(rng: &mut SplitMix64, chances: &[f64], sessions: usize) -> Vec<Signals> {
    (0..sessions)
        .map(|_| {
            Signals(chances.iter().enumerate().fold(0, |bits, (bit, &chance)| {
                bits | u32::from(uniform(rng) < chance) << bit
            }))
        })
        .collect()
}

/// Signals from the fund's own unit-variance returns up to each close.
fn market_signals(series: &[f64], limits: &[f64], wild: bool) -> Vec<Signals> {
    let spread = (LOOKBACK as f64).sqrt();
    (0..series.len())
        .map(|session| {
            if session + 1 < LOOKBACK {
                return Signals(0);
            }
            let past = &series[session + 1 - LOOKBACK..=session];
            let reading = if wild {
                past.iter().map(|value| value * value).sum::<f64>() / LOOKBACK as f64
            } else {
                -past.iter().sum::<f64>() / spread
            };
            Signals(limits.iter().enumerate().fold(0, |bits, (bit, &limit)| {
                bits | u32::from(reading >= limit) << bit
            }))
        })
        .collect()
}

fn rules(cell: &Cell, signals: usize) -> Vec<SignalRule> {
    match cell.hold {
        Some(hold) => vec![SignalRule {
            signal: 0,
            hold: hold as usize,
        }],
        None => (0..RULES)
            .map(|index| SignalRule {
                signal: (index / HOLDS.len() + index % HOLDS.len() * 5) % signals,
                hold: HOLDS[index % HOLDS.len()],
            })
            .collect(),
    }
}

/// A made-up calendar: equal years of numbered days, 28 to a month.
fn calendar(years: usize, year: usize) -> Vec<SessionDay> {
    (0..years * year)
        .map(|session| SessionDay {
            year: 2004 + (session / year) as i32,
            month: (session % year / 28 + 1) as u8,
            day: (session % year % 28 + 1) as u8,
        })
        .collect()
}

/// Totals over simulations. Integers, so the order of adding does not matter.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub simulations: u64,
    /// Simulations whose p-value is at most each level.
    pub passed: Vec<u64>,
    /// Independent events in the tested sessions.
    pub events: u64,
    /// Fund-sessions held.
    pub held: u64,
    /// Folds left empty because no rule was eligible.
    pub empty_folds: u64,
    /// Folds that start with another rule than the one before.
    pub changed_folds: u64,
}

impl Tally {
    pub fn add(&mut self, other: &Self) {
        self.simulations += other.simulations;
        self.passed
            .resize(other.passed.len().max(self.passed.len()), 0);
        for (total, part) in self.passed.iter_mut().zip(&other.passed) {
            *total += part;
        }
        self.events += other.events;
        self.held += other.held;
        self.empty_folds += other.empty_folds;
        self.changed_folds += other.changed_folds;
    }
}

struct Simulated {
    accounts: Vec<Account>,
    passed: Vec<bool>,
    window: Range<usize>,
    chosen: Vec<Option<usize>>,
}

fn returns_of(series: &[f64], year: f64) -> Vec<SessionReturn> {
    let spread = (YEAR_VARIANCE / year).sqrt();
    series
        .iter()
        .map(|value| SessionReturn {
            overnight: 0.0,
            // A loss of everything is out of reach for real funds as well.
            intraday: (spread * value + YEAR_DRIFT / year).max(-0.95),
        })
        .collect()
}

fn simulate(
    declaration: &AcceptanceDeclaration,
    cell: &Cell,
    simulation: u64,
) -> Result<Simulated, AcceptanceError> {
    let seed = declaration.seed;
    // A cell's stream depends on its own name, not on its place in the list.
    let name = cell
        .id
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    let part = |domain: u64, index: u64| stream(seed, &[name, domain, simulation, index]);
    let years = cell.years as usize;
    let year = (cell.sessions / cell.years) as usize;
    let yearly = cell.procedure == Procedure::Yearly;
    let training = if yearly { TRAINING_YEARS } else { 1 };
    let sessions = (training + years) * year;
    let days = calendar(training + years, year);
    let folds = yearly_folds(&days, days[training * year].year, days[sessions - 1].year)
        .map_err(|error| AcceptanceError(error.0))?;

    let limits = thresholds(declaration, cell);
    let rules = rules(cell, limits.len());
    let shared = (cell.entries == Entries::Random)
        .then(|| random_signals(&mut part(DOMAIN_ENTRIES, 0), &limits, sessions));
    let market = waves(&mut part(DOMAIN_MARKET, 0), cell.returns, sessions);
    let first_sessions: &[usize] = if yearly {
        &[0, (TRAINING_YEARS - 1) * year]
    } else {
        &[0]
    };
    let mut rows = Vec::new();
    let mut returns = Vec::new();
    for (index, &first) in first_sessions.iter().enumerate() {
        let series: Vec<f64> = if yearly {
            let own = waves(&mut part(DOMAIN_FUND, index as u64), cell.returns, sessions);
            let (common, rest) = (COMMON.sqrt(), (1.0 - COMMON).sqrt());
            market
                .iter()
                .zip(&own)
                .map(|(market, own)| common * market + rest * own)
                .collect()
        } else {
            market.clone()
        };
        let signals = match &shared {
            Some(signals) => signals.clone(),
            None => market_signals(&series, &limits, cell.entries == Entries::AfterWildDays),
        };
        rows.push(signals[first..].to_vec());
        returns.push(returns_of(&series[first..], year as f64));
    }
    let run = |returns: &[Vec<SessionReturn>]| -> Result<Simulated, AcceptanceError> {
        let funds: Vec<Fund<'_, Signals>> = first_sessions
            .iter()
            .zip(rows.iter().zip(returns))
            .map(|(&first, (rows, returns))| Fund {
                first,
                join: join_session(&days, days[first]).unwrap_or(sessions),
                rows,
                returns,
            })
            .collect();
        procedure(
            declaration,
            cell,
            &funds,
            &rules,
            &folds,
            part(DOMAIN_BOOTSTRAP, 0),
        )
        .map_err(|error| AcceptanceError(error.0))
    };
    let mut result = run(&returns)?;
    if cell.ratio_ppm > 0 {
        // Random entries do not see the returns, so the same sessions are held
        // again once a gain is added to them.
        let held: Vec<bool> = result.accounts[0]
            .holder
            .iter()
            .map(Option::is_some)
            .collect();
        let count = held.iter().filter(|held| **held).count();
        let share = count as f64 / cell.sessions as f64;
        if count > 0 && share < 1.0 {
            let spread = (YEAR_VARIANCE / (share * (1.0 - share))).sqrt();
            let gain = cell.ratio_ppm as f64 / 1e6 * spread / year as f64;
            for (part, _) in returns[0].iter_mut().zip(&held).filter(|(_, held)| **held) {
                part.intraday += gain;
            }
            result = run(&returns)?;
        }
    }
    Ok(result)
}

fn procedure(
    declaration: &AcceptanceDeclaration,
    cell: &Cell,
    funds: &[Fund<'_, Signals>],
    rules: &[SignalRule],
    folds: &[YearFold],
    mut seeds: SplitMix64,
) -> Result<Simulated, super::yearly_validation::YearlyValidationError> {
    let free = Costs {
        buy: 0.0,
        sell: 0.0,
    };
    let end = folds.last().map_or(0, |fold| fold.sessions.end);
    let window = folds[0].sessions.start..end;
    let (accounts, chosen) = match cell.procedure {
        Procedure::Fixed => (single_rule_accounts(funds, &rules[0], free)?, Vec::new()),
        Procedure::Yearly => {
            let result = reselect_yearly(funds, rules, free, folds)?;
            let chosen = result.choices.iter().map(|choice| choice.rule).collect();
            (result.accounts, chosen)
        }
        Procedure::Hindsight => {
            let mut alone = rules
                .iter()
                .map(|rule| single_rule_accounts(funds, rule, free))
                .collect::<Result<Vec<_>, _>>()?;
            let best = choose_rule(funds, &alone, end)?.rule.unwrap_or(0);
            (alone.swap_remove(best), Vec::new())
        }
    };
    let series = timing_series(funds, &accounts, window.clone())?;
    let test = timing_test(
        &series,
        declaration.bootstrap_samples,
        seeds.next_u64() >> 11,
    )?;
    Ok(Simulated {
        accounts,
        passed: declaration
            .levels_ppm
            .iter()
            .map(|&level| test.passes(level))
            .collect(),
        window,
        chosen,
    })
}

/// Runs some of a cell's simulations. Each depends only on the declaration, the
/// cell and its own number, so any split over threads gives the same totals.
pub fn simulate_cell(
    declaration: &AcceptanceDeclaration,
    cell: &Cell,
    simulations: Range<u64>,
) -> Result<Tally, AcceptanceError> {
    let mut tally = Tally {
        passed: vec![0; declaration.levels_ppm.len()],
        ..Tally::default()
    };
    for simulation in simulations {
        let result = simulate(declaration, cell, simulation)?;
        let held = |account: &Account| {
            account.holder[result.window.clone()]
                .iter()
                .flatten()
                .count() as u64
        };
        tally.add(&Tally {
            simulations: 1,
            passed: result.passed.iter().map(|&passed| passed.into()).collect(),
            events: independent_events(&result.accounts, result.window.clone()).len() as u64,
            held: result.accounts.iter().map(held).sum(),
            empty_folds: result.chosen.iter().filter(|rule| rule.is_none()).count() as u64,
            changed_folds: result
                .chosen
                .windows(2)
                .filter(|pair| pair[0] != pair[1])
                .count() as u64,
        });
    }
    Ok(tally)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelReport {
    pub level_ppm: u64,
    pub passed: u64,
    pub rate_ppm: u64,
    pub wilson_lower_ppm: u64,
    pub wilson_upper_ppm: u64,
    pub bound_ppm: Option<u64>,
    /// `None` for a cell that is only reported.
    pub accepted: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellReport {
    pub id: String,
    pub core: &'static str,
    pub simulations: u64,
    pub levels: Vec<LevelReport>,
    pub accepted: Option<bool>,
    pub mean_events: f64,
    /// Mean share of the tested sessions held, over all funds.
    pub mean_share_held: f64,
    pub mean_empty_folds: f64,
    pub mean_changed_folds: f64,
}

/// The verdict on a finished cell.
pub fn cell_report(
    declaration: &AcceptanceDeclaration,
    cell: &Cell,
    tally: &Tally,
) -> Result<CellReport, AcceptanceError> {
    if tally.simulations != cell.simulations {
        return fail(format!("cell {:?} is not finished", cell.id));
    }
    let n = tally.simulations;
    let levels: Vec<LevelReport> = declaration
        .levels_ppm
        .iter()
        .zip(&tally.passed)
        .map(|(&level_ppm, &passed)| {
            let (lower, upper) = wilson_bounds_ppm(passed, n);
            let bound = level_ppm * cell.bound_multiplier_ppm / 1_000_000;
            let accepted = match cell.expectation {
                Expectation::AtMost => Some(wilson_upper_within(passed, n, bound)),
                Expectation::AtLeast => Some(lower >= bound),
                Expectation::Report => None,
            };
            LevelReport {
                level_ppm,
                passed,
                rate_ppm: passed * 1_000_000 / n,
                wilson_lower_ppm: lower,
                wilson_upper_ppm: upper,
                bound_ppm: accepted.map(|_| bound),
                accepted,
            }
        })
        .collect();
    let mean = |total: u64| total as f64 / n as f64;
    let funds = if cell.procedure == Procedure::Yearly {
        2
    } else {
        1
    };
    Ok(CellReport {
        id: cell.id.clone(),
        core: YEARLY_VALIDATION_VERSION,
        simulations: n,
        accepted: (cell.expectation != Expectation::Report)
            .then(|| levels.iter().all(|level| level.accepted == Some(true))),
        levels,
        mean_events: mean(tally.events),
        mean_share_held: mean(tally.held) / (cell.sessions * funds) as f64,
        mean_empty_folds: mean(tally.empty_folds),
        mean_changed_folds: mean(tally.changed_folds),
    })
}

#[cfg(test)]
mod tests;

//! `yearly-validation-core-v1`: slice V1 of the rules for validating Taiwan
//! ETF strategies (docs/yearly-validation-core-v1.md,
//! docs/plans/tw-etf-validation-v1.md).
//!
//! Five pure steps: calendar-year folds, choosing a rule again every year from
//! earlier data only, independent entry events, the daily timing return, and
//! its test with the frozen `research-confirmation-statistics-v2`.
//!
//! Two mistakes are ruled out by the types. A [`TimingRule`] receives only the
//! rows before the session it decides about, so it cannot look ahead. It is not
//! told which fund it trades, so it cannot treat one fund differently.
//!
//! Pure: no Tauri, rusqlite, threads, events, UI, clock or IO. No runtime path
//! calls it, and nothing here decides whether a strategy qualifies: thresholds,
//! shares of alpha and the ledger belong to later slices.

use std::ops::Range;

use super::confirmation::{CandidateSeries, ConfirmationDeclaration, ConfirmationTest};
use super::confirmation_v2::{evaluate_confirmation_v2, r3_block_length};
use super::precision::Ratio;

pub const YEARLY_VALIDATION_VERSION: &str = "yearly-validation-core-v1";
/// Entries of any fund within this many sessions of the first are one event.
pub const EVENT_WINDOW_SESSIONS: usize = 20;
/// A rule with fewer independent events before a year cannot be chosen for it.
pub const MIN_EVENTS_TO_CHOOSE: usize = 10;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YearlyValidationError(pub String);

impl std::fmt::Display for YearlyValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for YearlyValidationError {}

type Checked<T> = Result<T, YearlyValidationError>;

fn fail<T>(message: impl Into<String>) -> Checked<T> {
    Err(YearlyValidationError(format!(
        "{YEARLY_VALIDATION_VERSION}: {}",
        message.into()
    )))
}

/// A trading day in the exchange's own calendar. Orders by date.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SessionDay {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// One calendar year of sessions, as positions in the shared calendar.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YearFold {
    pub year: i32,
    pub sessions: Range<usize>,
}

/// One fold for every year from `first_year` to `last_year`. The calendar must
/// ascend and have sessions before the first fold and in every year. Whether a
/// year is complete is for the calendar's own checks: this cannot see it.
pub fn yearly_folds(
    calendar: &[SessionDay],
    first_year: i32,
    last_year: i32,
) -> Checked<Vec<YearFold>> {
    if first_year > last_year {
        return fail("the first year is after the last");
    }
    if calendar.windows(2).any(|pair| pair[0] >= pair[1]) {
        return fail("the calendar does not ascend");
    }
    let folds: Vec<YearFold> = (first_year..=last_year)
        .map(|year| YearFold {
            year,
            sessions: calendar.partition_point(|day| day.year < year)
                ..calendar.partition_point(|day| day.year <= year),
        })
        .collect();
    if folds[0].sessions.start == 0 {
        return fail(format!("no session before {first_year} to choose from"));
    }
    if let Some(empty) = folds.iter().find(|fold| fold.sessions.is_empty()) {
        return fail(format!("no session in {}", empty.year));
    }
    Ok(folds)
}

/// The first session in which a fund may be held: a year after its listing, or
/// the next session. `None` if the calendar ends before that.
pub fn join_session(calendar: &[SessionDay], listed: SessionDay) -> Option<usize> {
    let anniversary = SessionDay {
        year: listed.year + 1,
        ..listed
    };
    let session = calendar.partition_point(|day| *day < anniversary);
    (session < calendar.len()).then_some(session)
}

/// A fund's total return in one session, in the two parts that an order at the
/// open separates. Both are known at that session's close.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionReturn {
    /// From the previous close to the open.
    pub overnight: f64,
    /// From the open to the close.
    pub intraday: f64,
}

impl SessionReturn {
    fn whole(self) -> f64 {
        (1.0 + self.overnight) * (1.0 + self.intraday) - 1.0
    }
}

/// One fund on the shared calendar, from its first session to the last.
#[derive(Clone, Copy, Debug)]
pub struct Fund<'a, Row> {
    /// The session of `rows[0]`.
    pub first: usize,
    /// The first session in which it may be held ([`join_session`]).
    pub join: usize,
    /// What a rule may read of each session, known at that session's close.
    pub rows: &'a [Row],
    pub returns: &'a [SessionReturn],
}

/// Shares of the traded value, charged when a position is opened and closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs {
    pub buy: f64,
    pub sell: f64,
}

/// A candidate: in the market or not, decided once per session.
pub trait TimingRule<Row> {
    /// Whether to hold the fund in the session after the last of `past`.
    /// `entered` is the row of the open position's first session, `None` when
    /// flat; `past.len()` is the row of the session decided about.
    fn holds(&self, past: &[Row], entered: Option<usize>) -> bool;
}

/// One fund's account, wholly in the fund or wholly in cash. One value per
/// session of the calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    /// The rule whose position is held in each session.
    pub holder: Vec<Option<usize>>,
    /// Sessions in which a position was opened.
    pub entries: Vec<usize>,
    /// Return of each session after costs, zero when flat.
    pub net: Vec<f64>,
}

/// Runs one fund's account. Orders fill at the open. An open position belongs
/// to the rule that opened it until that rule leaves; the account then stays
/// flat for that session, and the rule active on a later one may enter.
fn trade<Row, R: TimingRule<Row>>(
    fund: &Fund<'_, Row>,
    rules: &[R],
    costs: Costs,
    active: impl Fn(usize) -> Option<usize>,
) -> Account {
    let sessions = fund.first + fund.rows.len();
    let mut account = Account {
        holder: vec![None; sessions],
        entries: Vec::new(),
        net: vec![0.0; sessions],
    };
    let mut open: Option<(usize, usize)> = None;
    for session in fund.join..sessions {
        let row = session - fund.first;
        let past = &fund.rows[..row];
        let before = open;
        open = match before {
            Some((rule, entered)) => before.filter(|_| rules[rule].holds(past, Some(entered))),
            None => active(session)
                .filter(|&rule| rules[rule].holds(past, None))
                .map(|rule| (rule, row)),
        };
        let part = fund.returns[row];
        let mut growth = 1.0f64;
        match (before.is_some(), open.is_some()) {
            (true, true) => growth *= (1.0 + part.overnight) * (1.0 + part.intraday),
            (true, false) => growth *= (1.0 + part.overnight) * (1.0 - costs.sell),
            (false, true) => {
                growth *= (1.0 - costs.buy) * (1.0 + part.intraday);
                account.entries.push(session);
            }
            (false, false) => {}
        }
        account.net[session] = growth - 1.0;
        account.holder[session] = open.map(|(rule, _)| rule);
    }
    account
}

fn check<Row>(funds: &[Fund<'_, Row>], costs: Costs) -> Checked<usize> {
    let Some(sessions) = funds.first().map(|fund| fund.first + fund.rows.len()) else {
        return fail("no funds");
    };
    for (index, fund) in funds.iter().enumerate() {
        if fund.first + fund.rows.len() != sessions || fund.returns.len() != fund.rows.len() {
            return fail(format!(
                "fund {index} does not have one row and one return for every session to the last"
            ));
        }
        if fund.join <= fund.first || fund.join >= sessions {
            return fail(format!(
                "fund {index} does not join between its second and the last session"
            ));
        }
        let usable = |value: f64| value.is_finite() && value > -1.0;
        if !fund
            .returns
            .iter()
            .all(|part| usable(part.overnight) && usable(part.intraday))
        {
            return fail(format!("fund {index} has a return that is not above -1"));
        }
    }
    if ![costs.buy, costs.sell]
        .iter()
        .all(|cost| (0.0..1.0).contains(cost))
    {
        return fail("a cost is not between 0 and 1");
    }
    Ok(sessions)
}

/// The account of one rule in every fund, over all sessions.
pub fn single_rule_accounts<Row, R: TimingRule<Row>>(
    funds: &[Fund<'_, Row>],
    rule: &R,
    costs: Costs,
) -> Checked<Vec<Account>> {
    check(funds, costs)?;
    Ok(funds
        .iter()
        .map(|fund| trade(fund, std::slice::from_ref(rule), costs, |_| Some(0)))
        .collect())
}

/// The first session of every independent event among the entries in `window`.
/// An event takes in every entry of any fund less than
/// [`EVENT_WINDOW_SESSIONS`] sessions after its first.
pub fn independent_events(accounts: &[Account], window: Range<usize>) -> Vec<usize> {
    let mut entries: Vec<usize> = accounts
        .iter()
        .flat_map(|account| account.entries.iter().copied())
        .filter(|entry| window.contains(entry))
        .collect();
    entries.sort_unstable();
    let mut events: Vec<usize> = Vec::new();
    for entry in entries {
        if events
            .last()
            .is_none_or(|event| entry - event >= EVENT_WINDOW_SESSIONS)
        {
            events.push(entry);
        }
    }
    events
}

/// The daily timing return over a window, kept as the two series whose
/// difference it is, so the frozen statistic can take it as a benchmark excess.
#[derive(Clone, Debug, PartialEq)]
pub struct TimingSeries {
    /// The session of the first value: the first one with a joined fund.
    pub first: usize,
    /// Mean over the joined funds of the account's return after costs.
    pub net: Vec<f64>,
    /// Mean over the joined funds of `share x the fund's return`.
    pub benchmark: Vec<f64>,
    /// Per fund: the share of its sessions in the window that were held.
    /// `None` if it joins later.
    pub shares: Vec<Option<f64>>,
}

impl TimingSeries {
    /// What timing added in each session, over holding the same share always.
    pub fn gains(&self) -> impl Iterator<Item = f64> + '_ {
        self.net
            .iter()
            .zip(&self.benchmark)
            .map(|(net, benchmark)| net - benchmark)
    }

    /// Mean gain over its standard error, as if sessions were independent.
    /// Only ranks candidates; the test is [`timing_test`]. `None` if the gains
    /// do not vary.
    fn t_value(&self) -> Option<f64> {
        let n = self.net.len() as f64;
        let mean = self.gains().sum::<f64>() / n;
        let squares: f64 = self.gains().map(|gain| (gain - mean) * (gain - mean)).sum();
        let t = mean / (squares / (n - 1.0) / n).sqrt();
        t.is_finite().then_some(t)
    }
}

/// Averages over the funds within each session first, so funds that move
/// together count once. The running mean makes copies of one fund change
/// nothing, bit for bit.
pub fn timing_series<Row>(
    funds: &[Fund<'_, Row>],
    accounts: &[Account],
    window: Range<usize>,
) -> Checked<TimingSeries> {
    let sessions = check(
        funds,
        Costs {
            buy: 0.0,
            sell: 0.0,
        },
    )?;
    if accounts.len() != funds.len()
        || accounts
            .iter()
            .any(|account| account.net.len() != sessions || account.holder.len() != sessions)
    {
        return fail("the accounts do not match the funds");
    }
    let first = funds.iter().map(|fund| fund.join).min().unwrap_or(sessions);
    let first = first.max(window.start);
    if window.end > sessions || first + 2 > window.end {
        return fail("the window has fewer than two sessions with a joined fund");
    }
    let shares: Vec<Option<f64>> = funds
        .iter()
        .zip(accounts)
        .map(|(fund, account)| {
            let from = fund.join.max(first);
            (from < window.end).then(|| {
                let held = account.holder[from..window.end].iter().flatten().count();
                held as f64 / (window.end - from) as f64
            })
        })
        .collect();
    let mut series = TimingSeries {
        first,
        net: Vec::with_capacity(window.end - first),
        benchmark: Vec::with_capacity(window.end - first),
        shares,
    };
    for session in first..window.end {
        let (mut net, mut benchmark, mut joined) = (0.0f64, 0.0f64, 0.0f64);
        for ((fund, account), share) in funds.iter().zip(accounts).zip(&series.shares) {
            let Some(share) = share.filter(|_| fund.join <= session) else {
                continue;
            };
            joined += 1.0;
            net += (account.net[session] - net) / joined;
            let same_share = share * fund.returns[session - fund.first].whole();
            benchmark += (same_share - benchmark) / joined;
        }
        series.net.push(net);
        series.benchmark.push(benchmark);
    }
    Ok(series)
}

/// How one rule looked before a year.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuleScore {
    pub events: usize,
    /// `None` with too few events or gains that do not vary: not eligible.
    pub t_value: Option<f64>,
}

/// The rule for the sessions from `from` on, chosen from the sessions before.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub from: usize,
    /// `None`: no rule was eligible, stay flat.
    pub rule: Option<usize>,
    pub scores: Vec<RuleScore>,
}

/// The eligible rule with the highest t value before `from`; the earlier rule
/// wins a tie. `accounts[rule]` are its accounts in every fund.
pub fn choose_rule<Row>(
    funds: &[Fund<'_, Row>],
    accounts: &[Vec<Account>],
    from: usize,
) -> Checked<Choice> {
    let mut scores = Vec::with_capacity(accounts.len());
    for of_rule in accounts {
        let events = independent_events(of_rule, 0..from).len();
        let t_value = if events < MIN_EVENTS_TO_CHOOSE {
            None
        } else {
            timing_series(funds, of_rule, 0..from)?.t_value()
        };
        scores.push(RuleScore { events, t_value });
    }
    let mut rule: Option<(usize, f64)> = None;
    for (index, score) in scores.iter().enumerate() {
        if let Some(t) = score.t_value {
            if rule.is_none_or(|(_, best)| t > best) {
                rule = Some((index, t));
            }
        }
    }
    Ok(Choice {
        from,
        rule: rule.map(|(index, _)| index),
        scores,
    })
}

/// The whole procedure, which counts as one trial.
#[derive(Clone, Debug, PartialEq)]
pub struct YearlyReselection {
    /// One per fold.
    pub choices: Vec<Choice>,
    /// The accounts that follow the choices, per fund. Flat before the folds.
    pub accounts: Vec<Account>,
    /// The same choice made once more from all sessions: what would be traded.
    pub final_choice: Choice,
}

/// Chooses a rule before every fold and trades it. Refuses sessions after the
/// last fold: they would be the hidden test.
pub fn reselect_yearly<Row, R: TimingRule<Row>>(
    funds: &[Fund<'_, Row>],
    rules: &[R],
    costs: Costs,
    folds: &[YearFold],
) -> Checked<YearlyReselection> {
    let sessions = check(funds, costs)?;
    if rules.is_empty() {
        return fail("no rules");
    }
    let contiguous = folds
        .windows(2)
        .all(|pair| pair[0].sessions.end == pair[1].sessions.start);
    if !contiguous || folds.iter().any(|fold| fold.sessions.is_empty()) {
        return fail("the folds do not follow each other");
    }
    if folds.last().map(|fold| fold.sessions.end) != Some(sessions) {
        return fail("the last fold does not end with the last session");
    }
    let alone = rules
        .iter()
        .map(|rule| single_rule_accounts(funds, rule, costs))
        .collect::<Checked<Vec<_>>>()?;
    let choices = folds
        .iter()
        .map(|fold| choose_rule(funds, &alone, fold.sessions.start))
        .collect::<Checked<Vec<_>>>()?;
    let active = |session: usize| {
        let started = choices.partition_point(|choice| choice.from <= session);
        started.checked_sub(1).and_then(|last| choices[last].rule)
    };
    let accounts = funds
        .iter()
        .map(|fund| trade(fund, rules, costs, active))
        .collect();
    let final_choice = choose_rule(funds, &alone, sessions)?;
    Ok(YearlyReselection {
        choices,
        accounts,
        final_choice,
    })
}

/// What timing added in one fold. A later slice sets the thresholds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldEffect {
    pub year: i32,
    /// Sum of the fold's daily gains.
    pub gain: f64,
    /// Entries of all funds. A fold without any counts neither for nor against.
    pub entries: usize,
}

pub fn fold_effects(
    series: &TimingSeries,
    accounts: &[Account],
    folds: &[YearFold],
) -> Checked<Vec<FoldEffect>> {
    let gains: Vec<f64> = series.gains().collect();
    folds
        .iter()
        .map(|fold| {
            let Range { start, end } = fold.sessions;
            if start < series.first || end > series.first + gains.len() || start > end {
                return fail(format!("{} is not inside the series", fold.year));
            }
            Ok(FoldEffect {
                year: fold.year,
                gain: gains[start - series.first..end - series.first].iter().sum(),
                entries: accounts
                    .iter()
                    .flat_map(|account| &account.entries)
                    .filter(|entry| fold.sessions.contains(entry))
                    .count(),
            })
        })
        .collect()
}

/// The main test: H0, the mean daily timing return is not above zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimingTest {
    pub observations: u64,
    pub mean_gain: f64,
    pub p: Ratio,
}

impl TimingTest {
    /// Whether `p` is at most `level_ppm`, in exact integers.
    pub fn passes(&self, level_ppm: u64) -> bool {
        u128::from(self.p.numerator) * 1_000_000
            <= u128::from(level_ppm) * u128::from(self.p.denominator)
    }
}

/// The benchmark-excess test of `research-confirmation-statistics-v2` on the
/// timing series, with its block rule. That contract always tests the net
/// return as well and corrects for both; here a trial has one test, so its
/// correction and verdict are not used.
pub fn timing_test(
    series: &TimingSeries,
    bootstrap_samples: u64,
    seed: u64,
) -> Checked<TimingTest> {
    let declaration = ConfirmationDeclaration {
        alpha_ppm: 1,
        block_length: r3_block_length(series.net.len() as u64),
        bootstrap_samples,
        seed,
        block_length_rationale: "R3".into(),
    };
    let candidate = CandidateSeries {
        candidate_index: 0,
        returns: &series.net,
        benchmark_returns: &series.benchmark,
    };
    let report = evaluate_confirmation_v2(&declaration, 2, &[candidate])
        .map_err(|error| YearlyValidationError(error.0))?;
    let Some(excess) = report
        .tests
        .iter()
        .find(|result| result.test == ConfirmationTest::BenchmarkExcess)
    else {
        return fail("the statistic returned no benchmark-excess test");
    };
    Ok(TimingTest {
        observations: excess.observations,
        mean_gain: excess.observed_mean,
        p: excess.raw_p,
    })
}

#[cfg(test)]
mod tests;

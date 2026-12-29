//! `random-entry-v2`: pure Rust parity port of `src/services/randomEntryV2.ts`.
//!
//! Is the candidate's timing better than chance? Each simulated run places the
//! candidate's OWN trades at other times of the same segment: the same number,
//! each with its side and its holding time, and the candidate's position size
//! and costs. A candidate whose timing has nothing to do with the price reaches
//! the 95th percentile about 5% of the time, whatever its side, size or time in
//! the market (`docs/plans/gate-v2-v1.md`).
//!
//! One `mulberry32` stream in a fixed order per run: k - 1 draws that shuffle
//! the trades, then k draws for their positions. `random-entry-v1` stays for
//! runs that pinned it.

use super::backtest::{settle_planned_trades, BacktestError, CostModel, PlannedTrade};
use super::benchmarks::BenchmarkCosts;
use super::metrics::TradeSide;
use super::prng::Mulberry32;
use super::random_entry::{
    RandomEntryBenchmark, RandomEntryCandidate, DEFAULT_RANDOM_ENTRY_RUNS, JS_MAX_SAFE_INTEGER,
    MAX_RANDOM_ENTRY_RUNS,
};
use super::types::Candle;

pub const RANDOM_ENTRY_V2_CONTRACT_VERSION: &str = "random-entry-v2";

/// Returns this close are equal. Trades that fill the whole segment earn the
/// same in every order, and rounding must not decide who wins.
const TIE_TOLERANCE: f64 = 1e-12;

pub struct RandomEntryV2Args<'a> {
    pub candles: &'a [Candle],
    pub costs: BenchmarkCosts,
    /// The candidate's position size in percent, as its strategy states it.
    pub size_pct: f64,
    /// The candidate's result over the SAME candles x segment.
    pub candidate: &'a RandomEntryCandidate,
    pub seed: i64,
    pub runs: Option<i64>,
    pub start_equity: Option<f64>,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

/// A trade without its time: what a simulated run moves around.
#[derive(Clone, Copy, Debug)]
pub(super) struct HeldTrade {
    pub side: TradeSide,
    pub bars: i64,
}

/// An integer in `[0, count)`.
fn draw(rng: &mut Mulberry32, count: i64) -> i64 {
    (rng.next_f64() * count as f64).floor() as i64
}

/// Place every trade of `pool` once inside `[from, to]` (inclusive), in random
/// order and at random positions. A trade may start on the bar where the one
/// before it ends, as in the engine.
pub(super) fn place_trades(
    rng: &mut Mulberry32,
    from: i64,
    to: i64,
    pool: &[HeldTrade],
) -> Vec<PlannedTrade> {
    let mut order = pool.to_vec();
    for index in (1..order.len()).rev() {
        order.swap(index, draw(rng, index as i64 + 1) as usize);
    }
    let held: i64 = order.iter().map(|trade| trade.bars).sum();
    // One bar too many is possible: a trade that opened on the last bar has
    // held for 0 bars and counts as 1. The last trade is then cut at `to`.
    let free = (to - from - held).max(0);
    let mut starts: Vec<i64> = order.iter().map(|_| draw(rng, free + 1)).collect();
    starts.sort_unstable();
    let mut before = 0;
    order
        .iter()
        .zip(starts)
        .map(|(trade, start)| {
            let entry_idx = from + start + before;
            before += trade.bars;
            PlannedTrade {
                side: trade.side,
                entry_idx,
                exit_idx: to.min(entry_idx + trade.bars),
            }
        })
        .collect()
}

/// Run the benchmark, or return `None` when the candidate closed no trades:
/// there is no timing to judge, and `gate-v2` rejects such a candidate. Fails
/// closed on an empty series or segment, invalid runs or seed, and trades that
/// cannot come from this segment.
pub fn run_random_entry_v2(
    args: &RandomEntryV2Args<'_>,
) -> Result<Option<RandomEntryBenchmark>, BacktestError> {
    let runs = args.runs.unwrap_or(DEFAULT_RANDOM_ENTRY_RUNS);
    if !(1..=MAX_RANDOM_ENTRY_RUNS).contains(&runs) {
        return Err(BacktestError(format!(
            "runs must be an integer in [1, {MAX_RANDOM_ENTRY_RUNS}]"
        )));
    }
    if !(0..=JS_MAX_SAFE_INTEGER).contains(&args.seed) {
        return Err(BacktestError(
            "seed must be a non-negative safe integer".into(),
        ));
    }
    if args.candles.is_empty() {
        return Err(BacktestError(
            "random entry benchmark needs a non-empty candle series".into(),
        ));
    }
    let last_index = args.candles.len() as i64 - 1;
    let from = args.from.unwrap_or(0).max(0);
    let to = args.to.unwrap_or(last_index).min(last_index);
    if to < from {
        return Err(BacktestError(
            "random entry benchmark needs a non-empty [from, to] segment".into(),
        ));
    }
    if args.candidate.trades.is_empty() {
        return Ok(None);
    }

    // A trade that opened and closed on one bar counts as one bar: a trade
    // that fills at the close cannot be shorter.
    let pool: Vec<HeldTrade> = args
        .candidate
        .trades
        .iter()
        .map(|trade| HeldTrade {
            side: trade.side,
            bars: trade.bars.max(1),
        })
        .collect();
    if pool.iter().map(|trade| trade.bars).sum::<i64>() > to - from + 1 {
        return Err(BacktestError(
            "the candidate trades do not fit the [from, to] segment".into(),
        ));
    }

    let cost = CostModel {
        fee_pct: args.costs.fee_pct.max(0.0) / 100.0,
        slippage_pct: args.costs.slip_pct.max(0.0) / 100.0,
    };
    // Mirrors `toExecCostFractions`: a size of zero means all the money.
    let size_pct = if args.size_pct == 0.0 || args.size_pct.is_nan() {
        100.0
    } else {
        args.size_pct
    };
    let sizing_pct = (size_pct / 100.0).clamp(0.01, 1.0);

    let mut rng = Mulberry32::from_truncated(args.seed);
    let mut net_returns = Vec::with_capacity(runs as usize);
    for _ in 0..runs {
        let placed = place_trades(&mut rng, from, to, &pool);
        net_returns.push(settle_planned_trades(
            args.candles,
            &placed,
            sizing_pct,
            &cost,
            args.start_equity,
        )?);
    }

    let candidate_net_return = args.candidate.net_return;
    let tie = TIE_TOLERANCE * candidate_net_return.abs().max(1.0);
    let beaten = net_returns
        .iter()
        .filter(|value| candidate_net_return - **value > tie)
        .count() as f64;
    Ok(Some(RandomEntryBenchmark {
        runs,
        seed: args.seed,
        net_returns,
        candidate_net_return,
        candidate_percentile: beaten / runs as f64 * 100.0,
    }))
}

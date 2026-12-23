//! `random-entry-v2` and `gate-v2` against the TypeScript reference
//! (`fixtures/rs-core/random-entry-v2.json`, `npm run fixtures:random-entry-v2`).

use std::collections::BTreeMap;

use serde::Deserialize;

use super::backtest::{
    run_backtest, settle_planned_trades, BacktestConfig, CostModel, Direction, ExecutionModel,
    FillMode, PlannedTrade, Signals,
};
use super::benchmarks::BenchmarkCosts;
use super::gate::{
    evaluate_gate, EvaluateGateArgs, GateBenchmarkView, GateCandidateView, GateCriterionId,
    GATE_V2_CONTRACT_VERSION,
};
use super::metrics::{ClosedTrade, EquityPoint, TradeSide};
use super::parity_support::{assert_close, NumericTolerance};
use super::prng::Mulberry32;
use super::random_entry::{RandomEntryBenchmark, RandomEntryCandidate};
use super::random_entry_v2::{
    place_trades, run_random_entry_v2, HeldTrade, RandomEntryV2Args,
    RANDOM_ENTRY_V2_CONTRACT_VERSION,
};
use super::types::Candle;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    contracts: BTreeMap<String, String>,
    tolerance: Tolerance,
    series: BTreeMap<String, Vec<f64>>,
    placement_cases: Vec<PlacementCase>,
    benchmark_cases: Vec<BenchmarkCase>,
    no_trades: Input,
    error_cases: Vec<ErrorCase>,
    gate_without_trades: GateCase,
}

#[derive(Deserialize)]
struct Tolerance {
    default: NumericTolerance,
}

#[derive(Clone, Copy, Deserialize)]
struct Held {
    side: TradeSide,
    bars: i64,
}

#[derive(Deserialize)]
struct PlacementCase {
    id: String,
    input: PlacementInput,
    expected: Placed,
}

#[derive(Deserialize)]
struct PlacementInput {
    seed: i64,
    rounds: usize,
    from: i64,
    to: i64,
    pool: Vec<Held>,
}

#[derive(Deserialize)]
struct Placed {
    placed: Vec<Vec<PlannedTrade>>,
}

#[derive(Deserialize)]
struct BenchmarkCase {
    id: String,
    input: Input,
    expected: Expected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    series: String,
    costs: BenchmarkCosts,
    size_pct: f64,
    candidate: Candidate,
    seed: i64,
    runs: Option<i64>,
    start_equity: Option<f64>,
    from: Option<i64>,
    to: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    trades: Vec<Held>,
    net_return: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    runs: i64,
    seed: i64,
    net_returns: Vec<f64>,
    candidate_net_return: f64,
    candidate_percentile: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ErrorCase {
    id: String,
    input: Input,
    expected_error_includes: String,
}

#[derive(Deserialize)]
struct GateCase {
    input: GateInput,
    expected: ExpectedVerdict,
}

#[derive(Deserialize)]
struct GateInput {
    equity: Vec<f64>,
    benchmarks: Vec<GateBenchmark>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GateBenchmark {
    id: String,
    net_return: f64,
}

#[derive(Deserialize)]
struct ExpectedVerdict {
    pass: bool,
    criteria: Vec<ExpectedCriterion>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct ExpectedCriterion {
    id: GateCriterionId,
    pass: bool,
    value: Option<f64>,
    threshold: f64,
    detail: Option<String>,
}

fn fixture() -> Fixture {
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../fixtures/rs-core/random-entry-v2.json"
    ))
    .expect("parse the random-entry-v2 fixture");
    assert_eq!(
        fixture.contracts["randomEntry"],
        RANDOM_ENTRY_V2_CONTRACT_VERSION
    );
    assert_eq!(fixture.contracts["gate"], GATE_V2_CONTRACT_VERSION);
    fixture
}

fn candles(closes: &[f64]) -> Vec<Candle> {
    closes
        .iter()
        .zip(0..)
        .map(|(&close, timestamp)| Candle {
            timestamp,
            open: close,
            high: close,
            low: close,
            close,
            volume: 1.0,
        })
        .collect()
}

fn run(fixture: &Fixture, input: &Input) -> Result<Option<RandomEntryBenchmark>, String> {
    let trade = |held: &Held| ClosedTrade {
        entry_time: 0,
        exit_time: 0,
        side: held.side,
        entry_price: 0.0,
        exit_price: 0.0,
        pnl: 0.0,
        pnl_pct: 0.0,
        bars: held.bars,
        reason: None,
    };
    run_random_entry_v2(&RandomEntryV2Args {
        candles: &candles(&fixture.series[&input.series]),
        costs: input.costs,
        size_pct: input.size_pct,
        candidate: &RandomEntryCandidate {
            trades: input.candidate.trades.iter().map(trade).collect(),
            net_return: input.candidate.net_return,
        },
        seed: input.seed,
        runs: input.runs,
        start_equity: input.start_equity,
        from: input.from,
        to: input.to,
    })
    .map_err(|error| error.to_string())
}

#[test]
fn placements_match_the_typescript_fixture_exactly() {
    for case in fixture().placement_cases {
        let mut rng = Mulberry32::from_truncated(case.input.seed);
        let pool: Vec<HeldTrade> = case
            .input
            .pool
            .iter()
            .map(|&Held { side, bars }| HeldTrade { side, bars })
            .collect();
        let placed: Vec<_> = (0..case.input.rounds)
            .map(|_| place_trades(&mut rng, case.input.from, case.input.to, &pool))
            .collect();
        assert_eq!(placed, case.expected.placed, "{}", case.id);
    }
}

#[test]
fn distributions_match_the_typescript_fixture() {
    let fixture = fixture();
    let tolerance = fixture.tolerance.default;
    assert_eq!(fixture.benchmark_cases.len(), 9);
    for case in &fixture.benchmark_cases {
        let actual = run(&fixture, &case.input)
            .unwrap_or_else(|error| panic!("{}: {error}", case.id))
            .unwrap_or_else(|| panic!("{}: the candidate has trades", case.id));
        let expected = &case.expected;
        assert_eq!(
            (actual.runs, actual.seed),
            (expected.runs, expected.seed),
            "{}",
            case.id
        );
        assert_eq!(
            actual.net_returns.len(),
            expected.net_returns.len(),
            "{}",
            case.id
        );
        for (index, (value, expected)) in actual
            .net_returns
            .iter()
            .zip(&expected.net_returns)
            .enumerate()
        {
            assert_close(
                &format!("{}[{index}]", case.id),
                *value,
                *expected,
                tolerance,
            );
        }
        assert_eq!(
            actual.candidate_net_return, expected.candidate_net_return,
            "{}",
            case.id
        );
        assert_eq!(
            actual.candidate_percentile, expected.candidate_percentile,
            "{}",
            case.id
        );
    }
}

#[test]
fn a_candidate_without_trades_has_no_evidence_and_bad_input_is_an_error() {
    let fixture = fixture();
    assert!(run(&fixture, &fixture.no_trades)
        .expect("valid input")
        .is_none());
    assert_eq!(fixture.error_cases.len(), 8);
    for case in &fixture.error_cases {
        let error = run(&fixture, &case.input)
            .err()
            .unwrap_or_else(|| panic!("{} must fail closed", case.id));
        assert!(
            error.contains(&case.expected_error_includes),
            "{}: {error}",
            case.id
        );
    }
}

#[test]
fn the_gate_rejects_a_candidate_without_trades() {
    let GateCase { input, expected } = fixture().gate_without_trades;
    let equity: Vec<EquityPoint> = input
        .equity
        .iter()
        .zip(0..)
        .map(|(&equity, time)| EquityPoint { time, equity })
        .collect();
    let benchmarks: Vec<GateBenchmarkView<'_>> = input
        .benchmarks
        .iter()
        .map(|benchmark| GateBenchmarkView {
            id: &benchmark.id,
            net_return: benchmark.net_return,
        })
        .collect();
    let verdict = evaluate_gate(&EvaluateGateArgs {
        candidate: GateCandidateView {
            trades: Vec::new(),
            equity: &equity,
            net_return: 0.0,
            trade_count: 0.0,
            avg_trade_return: 0.0,
            max_drawdown: 0.0,
        },
        benchmarks: &benchmarks,
        random_entry: None,
        config: None,
    })
    .expect("a candidate without trades can be judged");
    assert_eq!(verdict.pass, expected.pass);
    let criteria: Vec<_> = verdict
        .criteria
        .into_iter()
        .map(|criterion| ExpectedCriterion {
            id: criterion.id,
            pass: criterion.pass,
            value: criterion.value,
            threshold: criterion.threshold,
            detail: criterion.detail,
        })
        .collect();
    assert_eq!(criteria, expected.criteria);
}

/// The benchmark does not run the engine; its trades must still earn exactly
/// what the engine would have paid for them.
#[test]
fn planned_trades_earn_exactly_what_the_engine_earns() {
    let series = candles(&fixture().series["sampleDaily"]);
    let mut rng = Mulberry32::from_truncated(3);
    let cost = CostModel {
        fee_pct: 0.001,
        slippage_pct: 0.0005,
    };
    for (direction, side) in [
        (Direction::Long, TradeSide::Long),
        (Direction::Short, TradeSide::Short),
    ] {
        let pool = [1, 7, 40, 40, 60].map(|bars| HeldTrade { side, bars });
        for _ in 0..30 {
            let placed = place_trades(&mut rng, 20, 179, &pool);
            let mut signals = Signals {
                entry: vec![false; series.len()],
                exit: vec![false; series.len()],
            };
            for trade in &placed {
                signals.entry[trade.entry_idx as usize] = true;
                signals.exit[trade.exit_idx as usize] = true;
            }
            let engine = run_backtest(
                &series,
                &signals,
                &BacktestConfig {
                    exec: ExecutionModel {
                        direction,
                        sizing_pct: 0.4,
                        fill_mode: FillMode::Close,
                    },
                    cost: cost.clone(),
                    risk: None,
                    start_equity: Some(777.0),
                    bars_per_year: 365.0,
                    from: Some(20),
                    to: None,
                },
            )
            .expect("run the engine");
            assert_eq!(engine.trades.len(), 5);
            let settled = settle_planned_trades(&series, &placed, 0.4, &cost, Some(777.0))
                .expect("settle the placed trades");
            assert_eq!(settled, engine.metrics.net_return);
        }
    }
}

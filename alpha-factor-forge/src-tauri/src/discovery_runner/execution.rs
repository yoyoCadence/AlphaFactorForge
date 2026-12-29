//! Pure execution boundary for one discovery candidate.
//!
//! This module deliberately owns no threads, SQLite connection, Tauri state,
//! or event emitter. A coordinator supplies one already-admitted candidate and
//! immutable candle slice; the result is the complete owned persistence bundle
//! that `db::discovery::commit_candidate_assessment` can commit atomically.
//!
//! The hidden Test segment is planned for audit lineage but never executed.

use std::fmt;

use alpha_factor_forge::discovery_core::config::WalkForwardInput;
use alpha_factor_forge::discovery_core::{
    backtest::{
        run_backtest, BacktestConfig, BacktestResult, CostModel, Direction, ExecutionModel,
        FillMode, RiskModel, EXECUTION_CONTRACT_VERSION,
    },
    benchmarks::{
        bars_per_year, run_deterministic_benchmarks, BenchmarkCosts, BenchmarkRun,
        RunBenchmarksArgs, BENCHMARK_CONTRACT_VERSION, DETERMINISTIC_BENCHMARK_IDS,
    },
    config::ResolvedDiscoveryConfig,
    dsl::{build_dsl_signals, validate_strategy_dsl, DslValidationReport},
    embargo::{derive_embargo_bars, EmbargoDerivation},
    enumerate::EnumeratedCandidate,
    gate::{
        benchmark_views, encode_gate_verdict, evaluate_gate, EvaluateGateArgs, GateCandidateView,
        GateConfig, GateConfigOverrides, GateRandomEntryView, GateVerdict,
    },
    identity::strategy_hash,
    judge::{JudgeVersions, JUDGE_V1},
    metrics::{ClosedTrade, Metrics, TradeSide, METRICS_CONTRACT_VERSION},
    random_entry::{
        run_random_entry_benchmark, RandomEntryArgs, RandomEntryBenchmark, RandomEntryCandidate,
    },
    random_entry_v2::{run_random_entry_v2, RandomEntryV2Args},
    score::{
        score_candidate, score_candidate_with_complexity, ComplexityUnits,
        ParamsStrategyProjection, ScoreBreakdown, ScoreCandidateArgs, ScoreCandidateView,
        ScoreCapsOverride, ScoreConfig, ScoreConfigOverride, ScoreWeightsOverride,
        SCORE_FORMULA_VERSION,
    },
    signals::{build_params_signals, ParamsSignalConfig},
    split::{plan_validation_split, ValidationSplitPlan},
    types::Candle,
    walk_forward::{
        evaluate_walk_forward_plan, WalkForwardFold, WalkForwardPlan, WalkForwardReport,
        WalkForwardStatus, WALK_FORWARD_EVIDENCE_VERSION,
    },
};
use chrono::{TimeZone, Utc};
use serde::Serialize;
use serde_json::{Map, Number, Value};

use crate::db::repositories::{BacktestSummary, TradeRow, ValidationRecordRow};
const JS_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// P05: everything about the ENGINE a candidate ran on, frozen into its
/// research attempt: this package's version and every contract version the
/// run's config declared plus the ones this binary implements. Two attempts
/// with equal input fingerprints but different engine fingerprints are
/// different experiments.
pub fn engine_fingerprint(config: &ResolvedDiscoveryConfig) -> Value {
    let judge = config.judge();
    serde_json::json!({
        "package": env!("CARGO_PKG_VERSION"),
        "configContracts": config.contracts,
        "execution": EXECUTION_CONTRACT_VERSION,
        "metrics": METRICS_CONTRACT_VERSION,
        "benchmarks": BENCHMARK_CONTRACT_VERSION,
        "gate": judge.gate,
        "score": SCORE_FORMULA_VERSION,
        "validationRecord": judge.validation_record,
        "benchmarkRecord": judge.benchmark_record,
    })
}

/// Durable dataset metadata already revalidated by the coordinator at start.
///
/// It is repeated here so a candidate cannot accidentally be composed against
/// a different run config while sharing the same candle allocation.
#[derive(Clone, Copy, Debug)]
pub struct ExecutionDataset<'a> {
    pub id: i64,
    pub content_hash: &'a str,
    pub interval: &'a str,
}

/// Everything needed to execute one candidate assessment.
///
/// `tested_combinations` is the candidate plan's lineage-final unique count.
/// It is explicit because neither `ResolvedDiscoveryConfig` nor one
/// `EnumeratedCandidate` carries that plan-level value; recomputing the whole
/// enumeration inside every worker would turn a run into O(N²) admission work.
pub struct ExecuteCandidateArgs<'a> {
    pub config: &'a ResolvedDiscoveryConfig,
    pub candidate: &'a EnumeratedCandidate,
    pub tested_combinations: i64,
    pub strategy_id: i64,
    pub dataset: ExecutionDataset<'a>,
    pub candles: &'a [Candle],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CandidateResultDigest {
    pub gate_passed: bool,
    pub score: Option<f64>,
}

/// Owned output ready for the runner store's one-candidate transaction.
pub struct CandidateExecutionOutput {
    pub train_summary: BacktestSummary,
    pub train_trades: Vec<TradeRow>,
    pub validation_summary: BacktestSummary,
    pub validation_trades: Vec<TradeRow>,
    pub record: ValidationRecordRow,
    pub digest: CandidateResultDigest,
    pub walk_forward: Option<WalkForwardExecutionEvidence>,
}

/// An unqualified observation from a single inner segment. Neither a metric
/// nor a trade count here is a Gate verdict or a confirmation result.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalkForwardSegmentEvidence {
    pub metrics: Value,
    pub trades: Vec<TradeRow>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalkForwardFoldEvidence {
    pub window: WalkForwardFold,
    pub train: WalkForwardSegmentEvidence,
    pub validation: WalkForwardSegmentEvidence,
}

/// Serializable, content-bound material for P12c-2b's future immutable
/// artifact. It does not contain outer Validation/Test observations.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalkForwardExecutionEvidence {
    pub version: &'static str,
    pub execution_contract: &'static str,
    pub metrics_contract: &'static str,
    pub candidate_index: i64,
    pub strategy_id: i64,
    pub strategy_hash: String,
    pub dataset_id: i64,
    pub dataset_hash: String,
    pub interval: String,
    pub embargo: EmbargoDerivation,
    pub start_equity: f64,
    pub fee_pct: f64,
    pub slip_pct: f64,
    pub plan: WalkForwardReport,
    pub folds: Vec<WalkForwardFoldEvidence>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateExecutionError(pub String);

impl fmt::Display for CandidateExecutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CandidateExecutionError {}

fn fail<T>(message: impl Into<String>) -> Result<T, CandidateExecutionError> {
    Err(CandidateExecutionError(message.into()))
}

fn context(error: impl fmt::Display, label: &str) -> CandidateExecutionError {
    CandidateExecutionError(format!("{label}: {error}"))
}

/// Protect the still-infallible `metrics::monthly_returns` implementation.
///
/// Every evaluated equity/trade timestamp originates from a candle, so
/// validating the Train-through-Validation slice before signal or backtest
/// work proves the later UTC conversion cannot reach its historical
/// `.expect()` panic. Hidden Test candles are deliberately outside this slice.
fn validate_timestamps(candles: &[Candle]) -> Result<(), CandidateExecutionError> {
    for (index, candle) in candles.iter().enumerate() {
        if Utc
            .timestamp_millis_opt(candle.timestamp)
            .single()
            .is_none()
        {
            return fail(format!(
                "candles[{index}].timestamp {} is outside chrono's UTC millisecond range",
                candle.timestamp
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
enum CandidateSignals {
    Params(ParamsSignalConfig),
    Dsl {
        dsl: Value,
        validation: DslValidationReport,
    },
}

#[derive(Clone, Debug)]
struct CandidateStrategy {
    signals: CandidateSignals,
    sl_pct: f64,
    tp_pct: f64,
    fee_pct: f64,
    slip_pct: f64,
    size_pct: f64,
    fill_mode: FillMode,
    direction: Direction,
}

impl CandidateStrategy {
    fn parse(value: &Value) -> Result<Self, CandidateExecutionError> {
        let object = value.as_object().ok_or_else(|| {
            CandidateExecutionError("candidate strategy must be an object".into())
        })?;
        let mode = string_field(object, "mode")?;
        let signals = match mode {
            "params" => CandidateSignals::Params(ParamsSignalConfig {
                fast_ma: period_field(object, "fastMA")?,
                slow_ma: period_field(object, "slowMA")?,
                ema_period: period_field(object, "emaPeriod")?,
                rsi_period: period_field(object, "rsiPeriod")?,
                rsi_buy: number_field(object, "rsiBuy")?,
                rsi_sell: number_field(object, "rsiSell")?,
                macd_fast: period_field(object, "macdFast")?,
                macd_slow: period_field(object, "macdSlow")?,
                macd_signal: period_field(object, "macdSignal")?,
                bb_period: period_field(object, "bbPeriod")?,
                bb_mult: number_field(object, "bbMult")?,
                entry_sig: string_field(object, "entrySig")?.to_string(),
                exit_sig: string_field(object, "exitSig")?.to_string(),
            }),
            "dsl" => {
                let dsl = object.get("dsl").cloned().ok_or_else(|| {
                    CandidateExecutionError("candidate strategy.dsl is required".into())
                })?;
                let validation = validate_strategy_dsl(&dsl);
                if !validation.ok {
                    return fail(format!(
                        "candidate strategy.dsl is invalid: {}",
                        validation.errors.join("; ")
                    ));
                }
                CandidateSignals::Dsl { dsl, validation }
            }
            other => {
                return fail(format!(
                    "candidate strategy mode must be params or dsl (received {other})"
                ))
            }
        };

        let fill_mode = match string_field(object, "fillMode")? {
            "close" => FillMode::Close,
            "nextOpen" => FillMode::NextOpen,
            other => return fail(format!("unsupported candidate fillMode \"{other}\"")),
        };
        let direction = match string_field(object, "direction")? {
            "long" => Direction::Long,
            "short" => Direction::Short,
            "both" => Direction::Both,
            other => return fail(format!("unsupported candidate direction \"{other}\"")),
        };

        Ok(Self {
            signals,
            sl_pct: number_field(object, "slPct")?,
            tp_pct: number_field(object, "tpPct")?,
            fee_pct: number_field(object, "feePct")?,
            slip_pct: number_field(object, "slipPct")?,
            size_pct: number_field(object, "sizePct")?,
            fill_mode,
            direction,
        })
    }

    fn backtest_config(
        &self,
        interval: &str,
        start_equity: f64,
        from: i64,
        to: i64,
    ) -> Result<BacktestConfig, CandidateExecutionError> {
        Ok(BacktestConfig {
            exec: ExecutionModel {
                direction: self.direction,
                sizing_pct: self.size_pct / 100.0,
                fill_mode: self.fill_mode,
            },
            cost: CostModel {
                fee_pct: self.fee_pct / 100.0,
                slippage_pct: self.slip_pct / 100.0,
            },
            risk: Some(RiskModel {
                stop_loss_pct: (self.sl_pct > 0.0).then_some(self.sl_pct / 100.0),
                take_profit_pct: (self.tp_pct > 0.0).then_some(self.tp_pct / 100.0),
            }),
            start_equity: Some(start_equity),
            bars_per_year: bars_per_year(interval)
                .map_err(|error| CandidateExecutionError(error.to_string()))?,
            from: Some(from),
            to: Some(to),
        })
    }

    fn score_projection(&self) -> ParamsStrategyProjection {
        let (entry_sig, exit_sig) = match &self.signals {
            CandidateSignals::Params(signal) => (signal.entry_sig.clone(), signal.exit_sig.clone()),
            // `score_candidate_with_complexity` ignores this legacy projection;
            // it remains in the args shape so score-v1 params callers do not
            // change. Both ids are valid if an invariant regresses.
            CandidateSignals::Dsl { .. } => ("priceAboveSlow".into(), "priceBelowSlow".into()),
        };
        ParamsStrategyProjection {
            entry_sig,
            exit_sig,
            sl_pct: self.sl_pct,
            tp_pct: self.tp_pct,
        }
    }

    fn embargo(
        &self,
        holding_allowance_bars: i64,
    ) -> Result<EmbargoDerivation, CandidateExecutionError> {
        match &self.signals {
            CandidateSignals::Params(signal) => derive_embargo_bars(signal, holding_allowance_bars)
                .map_err(|error| context(error, "derive embargo")),
            CandidateSignals::Dsl { validation, .. } => {
                if !(0..=JS_MAX_SAFE_INTEGER).contains(&holding_allowance_bars) {
                    return fail("holdingAllowanceBars must be a non-negative safe integer");
                }
                let embargo_bars = validation
                    .max_lookback_bars
                    .checked_add(holding_allowance_bars)
                    .ok_or_else(|| {
                        CandidateExecutionError(
                            "derived embargoBars exceeds the safe integer range".into(),
                        )
                    })?;
                if embargo_bars > JS_MAX_SAFE_INTEGER {
                    return fail("derived embargoBars exceeds the safe integer range");
                }
                Ok(EmbargoDerivation {
                    embargo_bars,
                    max_signal_lookback_bars: validation.max_lookback_bars,
                    holding_allowance_bars,
                })
            }
        }
    }

    fn build_signals(
        &self,
        candles: &[Candle],
    ) -> Result<alpha_factor_forge::discovery_core::backtest::Signals, CandidateExecutionError>
    {
        match &self.signals {
            CandidateSignals::Params(signal) => build_params_signals(candles, signal)
                .map_err(|error| context(error, "build candidate signals")),
            CandidateSignals::Dsl { dsl, .. } => build_dsl_signals(candles, dsl)
                .map_err(|error| context(error, "build candidate DSL signals")),
        }
    }

    fn dsl_complexity(&self) -> Option<ComplexityUnits> {
        let CandidateSignals::Dsl { validation, .. } = &self.signals else {
            return None;
        };
        let risk_rules = usize::from(self.sl_pct > 0.0) + usize::from(self.tp_pct > 0.0);
        Some(ComplexityUnits {
            units: validation.node_count + validation.parameter_count + risk_rules,
            decision_nodes: validation.node_count,
            indicator_params: validation.parameter_count,
            risk_rules,
        })
    }
}

fn string_field<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, CandidateExecutionError> {
    object.get(key).and_then(Value::as_str).ok_or_else(|| {
        CandidateExecutionError(format!("candidate strategy.{key} must be a string"))
    })
}

fn number_field(object: &Map<String, Value>, key: &str) -> Result<f64, CandidateExecutionError> {
    let value = object.get(key).and_then(Value::as_f64).ok_or_else(|| {
        CandidateExecutionError(format!("candidate strategy.{key} must be a number"))
    })?;
    if !value.is_finite() {
        return fail(format!("candidate strategy.{key} must be finite"));
    }
    Ok(value)
}

fn period_field(object: &Map<String, Value>, key: &str) -> Result<usize, CandidateExecutionError> {
    let value = number_field(object, key)?;
    if value < 1.0 || value.fract() != 0.0 || value > usize::MAX as f64 {
        return fail(format!(
            "candidate strategy.{key} must be a positive integer representable as usize"
        ));
    }
    Ok(value as usize)
}

fn gate_overrides(config: GateConfig) -> GateConfigOverrides {
    GateConfigOverrides {
        min_trades: Some(config.min_trades as f64),
        min_avg_trade_return: Some(config.min_avg_trade_return),
        rolling_window_bars: Some(config.rolling_window_bars as f64),
        min_rolling_positive_ratio: Some(config.min_rolling_positive_ratio),
        max_drawdown: Some(config.max_drawdown),
        max_monthly_contribution: Some(config.max_monthly_contribution),
        max_single_trade_contribution: Some(config.max_single_trade_contribution),
        min_random_entry_percentile: Some(config.min_random_entry_percentile),
    }
}

fn score_overrides(config: ScoreConfig) -> ScoreConfigOverride {
    ScoreConfigOverride {
        caps: Some(ScoreCapsOverride {
            cagr: Some(config.caps.cagr),
            sortino: Some(config.caps.sortino),
            calmar: Some(config.caps.calmar),
            profit_factor: Some(config.caps.profit_factor),
            consistency_sigma_scale: Some(config.caps.consistency_sigma_scale),
            complexity_units: Some(config.caps.complexity_units),
            turnover: Some(config.caps.turnover),
            data_mining_log10: Some(config.caps.data_mining_log10),
        }),
        weights: Some(ScoreWeightsOverride {
            cagr: Some(config.weights.cagr),
            sortino: Some(config.weights.sortino),
            calmar: Some(config.weights.calmar),
            regime: Some(config.weights.regime),
            profit_factor: Some(config.weights.profit_factor),
            consistency: Some(config.weights.consistency),
            complexity: Some(config.weights.complexity),
            turnover: Some(config.weights.turnover),
            data_mining: Some(config.weights.data_mining),
        }),
    }
}

fn finite_number(value: f64, path: &str) -> Result<Value, CandidateExecutionError> {
    if !value.is_finite() {
        return fail(format!("{path} must be finite for JSON persistence"));
    }
    Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| CandidateExecutionError(format!("{path} is not JSON-safe")))
}

fn metric_status(value: f64) -> &'static str {
    if value.is_nan() {
        "nan"
    } else if value.is_sign_positive() {
        "positive_infinity"
    } else {
        "negative_infinity"
    }
}

fn insert_metric(
    values: &mut Map<String, Value>,
    statuses: &mut Map<String, Value>,
    key: &str,
    value: f64,
) {
    if value.is_finite() {
        // `from_f64` cannot fail after the finite check.
        values.insert(
            key.to_string(),
            Value::Number(Number::from_f64(value).expect("finite metric")),
        );
    } else {
        values.insert(key.to_string(), Value::Null);
        statuses.insert(
            key.to_string(),
            Value::String(metric_status(value).to_string()),
        );
    }
}

/// Rust mirror of `services/metricsCodec.ts::encodeMetrics`.
fn encode_metrics(metrics: &Metrics) -> Result<Value, CandidateExecutionError> {
    let mut values = Map::new();
    let mut statuses = Map::new();
    insert_metric(&mut values, &mut statuses, "netReturn", metrics.net_return);
    insert_metric(&mut values, &mut statuses, "cagr", metrics.cagr);
    insert_metric(
        &mut values,
        &mut statuses,
        "maxDrawdown",
        metrics.max_drawdown,
    );
    insert_metric(&mut values, &mut statuses, "sharpe", metrics.sharpe);
    insert_metric(&mut values, &mut statuses, "sortino", metrics.sortino);
    insert_metric(&mut values, &mut statuses, "calmar", metrics.calmar);
    insert_metric(&mut values, &mut statuses, "winRate", metrics.win_rate);
    values.insert(
        "tradeCount".into(),
        Value::Number(Number::from(metrics.trade_count)),
    );
    insert_metric(
        &mut values,
        &mut statuses,
        "profitFactor",
        metrics.profit_factor,
    );
    insert_metric(
        &mut values,
        &mut statuses,
        "avgTradeReturn",
        metrics.avg_trade_return,
    );
    insert_metric(
        &mut values,
        &mut statuses,
        "medianTradeReturn",
        metrics.median_trade_return,
    );
    insert_metric(
        &mut values,
        &mut statuses,
        "avgHoldingBars",
        metrics.avg_holding_bars,
    );
    insert_metric(&mut values, &mut statuses, "exposure", metrics.exposure);
    insert_metric(&mut values, &mut statuses, "turnover", metrics.turnover);
    insert_metric(
        &mut values,
        &mut statuses,
        "largestWin",
        metrics.largest_win,
    );
    insert_metric(
        &mut values,
        &mut statuses,
        "largestLoss",
        metrics.largest_loss,
    );
    values.insert(
        "consecutiveLosses".into(),
        Value::Number(Number::from(metrics.consecutive_losses)),
    );

    // The TypeScript codec clones monthlyReturns without a second status
    // channel, then its recursive JSON guard rejects a non-finite leaf.
    let mut monthly = Map::new();
    for (month, value) in &metrics.monthly_returns {
        monthly.insert(
            month.clone(),
            finite_number(*value, &format!("metrics.monthlyReturns.{month}"))?,
        );
    }
    values.insert("monthlyReturns".into(), Value::Object(monthly));

    let mut encoded = Map::new();
    encoded.insert("values".into(), Value::Object(values));
    encoded.insert("nonFinite".into(), Value::Object(statuses));
    Ok(Value::Object(encoded))
}

fn encode_random_entry(benchmark: &RandomEntryBenchmark) -> Result<Value, CandidateExecutionError> {
    let mut net_returns = Vec::with_capacity(benchmark.net_returns.len());
    for (index, value) in benchmark.net_returns.iter().enumerate() {
        net_returns.push(finite_number(
            *value,
            &format!("benchmark.randomEntry.netReturns[{index}]"),
        )?);
    }
    let mut record = Map::new();
    record.insert("runs".into(), Value::Number(Number::from(benchmark.runs)));
    record.insert("seed".into(), Value::Number(Number::from(benchmark.seed)));
    record.insert("netReturns".into(), Value::Array(net_returns));
    record.insert(
        "candidateNetReturn".into(),
        finite_number(
            benchmark.candidate_net_return,
            "benchmark.randomEntry.candidateNetReturn",
        )?,
    );
    record.insert(
        "candidatePercentile".into(),
        finite_number(
            benchmark.candidate_percentile,
            "benchmark.randomEntry.candidatePercentile",
        )?,
    );
    Ok(Value::Object(record))
}

fn to_json_value(value: &impl Serialize, label: &str) -> Result<Value, CandidateExecutionError> {
    serde_json::to_value(value).map_err(|error| context(error, label))
}

fn build_benchmark_record(
    config: &ResolvedDiscoveryConfig,
    dataset: ExecutionDataset<'_>,
    plan: &ValidationSplitPlan,
    benchmarks: &[BenchmarkRun],
    random_entry: Option<&RandomEntryBenchmark>,
) -> Result<Value, CandidateExecutionError> {
    let mut entries = Vec::with_capacity(DETERMINISTIC_BENCHMARK_IDS.len());
    for id in DETERMINISTIC_BENCHMARK_IDS {
        let run = benchmarks.iter().find(|run| run.id == id).ok_or_else(|| {
            CandidateExecutionError(format!("missing deterministic benchmark {id}"))
        })?;
        let mut entry = Map::new();
        entry.insert("id".into(), Value::String(id.to_string()));
        entry.insert(
            "strat".into(),
            match &run.strat {
                Some(strategy) => to_json_value(strategy, "benchmark strategy")?,
                None => Value::Null,
            },
        );
        entry.insert("metrics".into(), encode_metrics(&run.result.metrics)?);
        entries.push(Value::Object(entry));
    }

    let mut range = Map::new();
    range.insert(
        "from".into(),
        Value::Number(Number::from(plan.validation.from)),
    );
    range.insert("to".into(), Value::Number(Number::from(plan.validation.to)));

    let mut costs = Map::new();
    costs.insert(
        "feePct".into(),
        finite_number(config.benchmark_costs.fee_pct, "benchmark.costs.feePct")?,
    );
    costs.insert(
        "slipPct".into(),
        finite_number(config.benchmark_costs.slip_pct, "benchmark.costs.slipPct")?,
    );

    let mut record = Map::new();
    record.insert(
        "version".into(),
        Value::String(config.judge().benchmark_record.into()),
    );
    record.insert(
        "benchmarkContract".into(),
        Value::String(BENCHMARK_CONTRACT_VERSION.into()),
    );
    record.insert("interval".into(), Value::String(dataset.interval.into()));
    record.insert("validationRange".into(), Value::Object(range));
    record.insert(
        "startEquity".into(),
        finite_number(config.execution.start_equity, "benchmark.startEquity")?,
    );
    record.insert("costs".into(), Value::Object(costs));
    record.insert("benchmarks".into(), Value::Array(entries));
    record.insert(
        "randomEntry".into(),
        match random_entry {
            Some(random_entry) => encode_random_entry(random_entry)?,
            None => Value::Null,
        },
    );
    Ok(Value::Object(record))
}

fn summary_from_result(
    result: &BacktestResult,
    strategy_id: i64,
    dataset_id: i64,
    segment: &str,
) -> Result<BacktestSummary, CandidateExecutionError> {
    let first = result
        .equity
        .first()
        .ok_or_else(|| CandidateExecutionError(format!("{segment} equity must not be empty")))?;
    let last = result
        .equity
        .last()
        .ok_or_else(|| CandidateExecutionError(format!("{segment} equity must not be empty")))?;
    let metrics = &result.metrics;
    let finite = |value: f64| value.is_finite().then_some(value);

    Ok(BacktestSummary {
        id: None,
        strategy_id,
        dataset_id,
        segment: segment.to_string(),
        start_time: first.time,
        end_time: last.time,
        net_return: finite(metrics.net_return),
        cagr: finite(metrics.cagr),
        max_drawdown: finite(metrics.max_drawdown),
        sharpe: finite(metrics.sharpe),
        sortino: finite(metrics.sortino),
        calmar: finite(metrics.calmar),
        win_rate: finite(metrics.win_rate),
        trade_count: Some(metrics.trade_count),
        profit_factor: finite(metrics.profit_factor),
        avg_trade_return: finite(metrics.avg_trade_return),
        median_trade_return: finite(metrics.median_trade_return),
        exposure: finite(metrics.exposure),
        turnover: finite(metrics.turnover),
        largest_win: finite(metrics.largest_win),
        largest_loss: finite(metrics.largest_loss),
        consecutive_losses: Some(metrics.consecutive_losses),
        gate_passed: None,
        score: None,
        score_breakdown_json: None,
        benchmark_result_json: None,
        created_at: None,
    })
}

fn trade_rows(trades: &[ClosedTrade]) -> Vec<TradeRow> {
    trades
        .iter()
        .map(|trade| TradeRow {
            entry_time: trade.entry_time,
            exit_time: trade.exit_time,
            side: match trade.side {
                TradeSide::Long => "LONG",
                TradeSide::Short => "SHORT",
            }
            .to_string(),
            entry_price: trade.entry_price,
            exit_price: trade.exit_price,
            pnl: trade.pnl,
            pnl_pct: trade.pnl_pct,
            reason: trade.reason.map(|reason| reason.as_str().to_string()),
        })
        .collect()
}

struct RecordParts<'a> {
    judge: &'static JudgeVersions,
    strategy_id: i64,
    strategy_hash: &'a str,
    dataset: ExecutionDataset<'a>,
    embargo: &'a EmbargoDerivation,
    plan: &'a ValidationSplitPlan,
    train: &'a BacktestResult,
    validation: &'a BacktestResult,
    benchmark: &'a Value,
    gate: &'a GateVerdict,
    score: Option<&'a ScoreBreakdown>,
    tested_combinations: i64,
}

fn build_validation_record(parts: &RecordParts<'_>) -> Result<Value, CandidateExecutionError> {
    if parts.gate.pass != parts.score.is_some() {
        return fail("Gate pass state must exactly match Score presence");
    }
    if let Some(score) = parts.score {
        if score.tested_combinations.n != parts.tested_combinations as u64 {
            return fail("testedCombinations must match the Score evidence");
        }
    }

    let score_value = match parts.score {
        Some(score) => to_json_value(score, "score breakdown")?,
        None => Value::Null,
    };
    let encoded_gate = encode_gate_verdict(parts.gate, parts.judge.gate);

    let mut contracts = Map::new();
    contracts.insert(
        "execution".into(),
        Value::String(EXECUTION_CONTRACT_VERSION.into()),
    );
    contracts.insert(
        "benchmark".into(),
        Value::String(BENCHMARK_CONTRACT_VERSION.into()),
    );
    contracts.insert(
        "metrics".into(),
        Value::String(METRICS_CONTRACT_VERSION.into()),
    );
    contracts.insert("gate".into(), Value::String(parts.judge.gate.into()));
    // A v2 record has no entry for it: it always used `random-entry-v1`.
    if *parts.judge != JUDGE_V1 {
        contracts.insert(
            "randomEntry".into(),
            Value::String(parts.judge.random_entry.into()),
        );
    }
    contracts.insert(
        "score".into(),
        parts
            .score
            .map(|_| Value::String(SCORE_FORMULA_VERSION.into()))
            .unwrap_or(Value::Null),
    );

    let mut tested = Map::new();
    tested.insert(
        "n".into(),
        Value::Number(Number::from(parts.tested_combinations)),
    );
    tested.insert("basis".into(), Value::String("lineage-final-unique".into()));

    let mut record = Map::new();
    record.insert(
        "version".into(),
        Value::String(parts.judge.validation_record.into()),
    );
    record.insert("contracts".into(), Value::Object(contracts));
    record.insert(
        "strategyId".into(),
        Value::Number(Number::from(parts.strategy_id)),
    );
    record.insert(
        "strategyHash".into(),
        Value::String(parts.strategy_hash.into()),
    );
    record.insert(
        "datasetId".into(),
        Value::Number(Number::from(parts.dataset.id)),
    );
    record.insert(
        "datasetHash".into(),
        Value::String(parts.dataset.content_hash.into()),
    );
    record.insert(
        "embargo".into(),
        to_json_value(parts.embargo, "embargo record")?,
    );
    record.insert("splitPlan".into(), to_json_value(parts.plan, "split plan")?);
    record.insert("trainMetrics".into(), encode_metrics(&parts.train.metrics)?);
    record.insert(
        "validationMetrics".into(),
        encode_metrics(&parts.validation.metrics)?,
    );
    record.insert("benchmark".into(), parts.benchmark.clone());
    record.insert(
        "gate".into(),
        to_json_value(&encoded_gate, "encoded Gate verdict")?,
    );
    record.insert("gatePassed".into(), Value::Bool(parts.gate.pass));
    record.insert("score".into(), score_value);
    record.insert("testedCombinations".into(), Value::Object(tested));
    Ok(Value::Object(record))
}

/// Execute one candidate through the complete Train/Validation pipeline and
/// compose the immutable persistence bundle. No Test backtest is ever built.
pub fn execute_candidate(
    args: &ExecuteCandidateArgs<'_>,
) -> Result<CandidateExecutionOutput, CandidateExecutionError> {
    if args.strategy_id < 1 {
        return fail("strategy_id must be positive");
    }
    if args.dataset.id != args.config.dataset.id {
        return fail(format!(
            "dataset id mismatch: execution metadata has {}, config records {}",
            args.dataset.id, args.config.dataset.id
        ));
    }
    if args.dataset.content_hash != args.config.dataset.content_hash {
        return fail("dataset content hash does not match discovery config");
    }
    if !(1..=JS_MAX_SAFE_INTEGER).contains(&args.tested_combinations) {
        return fail("tested_combinations must be a positive JavaScript safe integer");
    }

    let total_bars = i64::try_from(args.candles.len())
        .map_err(|_| CandidateExecutionError("candle count exceeds i64".into()))?;
    let strategy = CandidateStrategy::parse(&args.candidate.strategy)?;
    if strategy.fee_pct != args.config.benchmark_costs.fee_pct
        || strategy.slip_pct != args.config.benchmark_costs.slip_pct
    {
        return fail("candidate costs do not match the resolved benchmark costs");
    }
    let computed_hash = strategy_hash(
        &args.candidate.strategy,
        strategy.fee_pct,
        strategy.slip_pct,
    )
    .map_err(|error| context(error, "candidate strategy identity"))?;
    if computed_hash != args.candidate.strategy_hash {
        return fail("candidate strategy content does not match its strategy_hash");
    }

    let embargo = strategy.embargo(args.config.embargo.holding_allowance_bars)?;
    let plan = plan_validation_split(total_bars, embargo.embargo_bars)
        .map_err(|error| context(error, "plan validation split"))?;
    let evaluation_len = usize::try_from(plan.validation.to)
        .ok()
        .and_then(|index| index.checked_add(1))
        .ok_or_else(|| {
            CandidateExecutionError(
                "validation range cannot be represented as a candle slice".into(),
            )
        })?;
    let evaluation_candles = args.candles.get(..evaluation_len).ok_or_else(|| {
        CandidateExecutionError("validation range exceeds the supplied candles".into())
    })?;

    // This MUST precede every evaluated path that can reach compute_metrics.
    // The hidden Test suffix is neither scanned nor passed to compute.
    validate_timestamps(evaluation_candles)?;
    let signals = strategy.build_signals(evaluation_candles)?;

    let run_segment = |from: i64, to: i64| {
        run_backtest(
            evaluation_candles,
            &signals,
            &strategy.backtest_config(
                args.dataset.interval,
                args.config.execution.start_equity,
                from,
                to,
            )?,
        )
        .map_err(|error| context(error, "run candidate backtest"))
    };
    let train = run_segment(plan.train.from, plan.train.to)?;
    let validation = run_segment(plan.validation.from, plan.validation.to)?;

    let benchmark_costs = BenchmarkCosts {
        fee_pct: args.config.benchmark_costs.fee_pct,
        slip_pct: args.config.benchmark_costs.slip_pct,
    };
    let benchmarks = run_deterministic_benchmarks(&RunBenchmarksArgs {
        candles: evaluation_candles,
        interval: args.dataset.interval,
        costs: benchmark_costs,
        start_equity: Some(args.config.execution.start_equity),
        from: Some(plan.validation.from),
        to: Some(plan.validation.to),
    })
    .map_err(|error| context(error, "run deterministic benchmarks"))?;

    // A candidate without trades has no evidence to compare. Since `gate-v2`
    // that is one more failed criterion; `random-entry-v1` refuses it, and that
    // error ends the run.
    let judge = args.config.judge();
    let random_candidate = RandomEntryCandidate {
        trades: validation.trades.clone(),
        net_return: validation.metrics.net_return,
    };
    let seed = i64::from(args.candidate.seeds.random_entry);
    let runs = Some(args.config.random_entry.runs);
    let start_equity = Some(args.config.execution.start_equity);
    let from = Some(plan.validation.from);
    let to = Some(plan.validation.to);
    let random_entry = if *judge == JUDGE_V1 {
        run_random_entry_benchmark(&RandomEntryArgs {
            candles: evaluation_candles,
            interval: args.dataset.interval,
            costs: benchmark_costs,
            candidate: &random_candidate,
            seed,
            runs,
            start_equity,
            from,
            to,
        })
        .map(Some)
    } else {
        run_random_entry_v2(&RandomEntryV2Args {
            candles: evaluation_candles,
            costs: benchmark_costs,
            size_pct: strategy.size_pct,
            candidate: &random_candidate,
            seed,
            runs,
            start_equity,
            from,
            to,
        })
    }
    .map_err(|error| context(error, "run Random Entry benchmark"))?;

    let views = benchmark_views(&benchmarks);
    let gate = evaluate_gate(&EvaluateGateArgs {
        candidate: GateCandidateView::from(&validation),
        benchmarks: &views,
        random_entry: random_entry.as_ref().map(GateRandomEntryView::from),
        config: Some(gate_overrides(args.config.gate_config)),
    })
    .map_err(|error| context(error, "evaluate Gate"))?;

    let score_config = score_overrides(args.config.score_config);
    let score_projection = strategy.score_projection();
    let score = if gate.pass {
        Some({
            let score_args = ScoreCandidateArgs {
                candidate: ScoreCandidateView::from(&validation),
                strategy: &score_projection,
                tested_combinations: args.tested_combinations as f64,
                config: Some(&score_config),
            };
            match strategy.dsl_complexity() {
                Some(complexity) => score_candidate_with_complexity(&score_args, complexity),
                None => score_candidate(&score_args),
            }
            .map_err(|error| context(error, "score candidate"))?
        })
    } else {
        None
    };

    let benchmark_record = build_benchmark_record(
        args.config,
        args.dataset,
        &plan,
        &benchmarks,
        random_entry.as_ref(),
    )?;
    let validation_record = build_validation_record(&RecordParts {
        judge,
        strategy_id: args.strategy_id,
        strategy_hash: &args.candidate.strategy_hash,
        dataset: args.dataset,
        embargo: &embargo,
        plan: &plan,
        train: &train,
        validation: &validation,
        benchmark: &benchmark_record,
        gate: &gate,
        score: score.as_ref(),
        tested_combinations: args.tested_combinations,
    })?;

    let score_value = score.as_ref().map(|breakdown| breakdown.score);
    let score_json = score
        .as_ref()
        .map(|breakdown| {
            serde_json::to_string(breakdown)
                .map_err(|error| context(error, "serialize score breakdown"))
        })
        .transpose()?;
    let benchmark_json = serde_json::to_string(&benchmark_record)
        .map_err(|error| context(error, "serialize benchmark record"))?;
    let record_json = serde_json::to_string(&validation_record)
        .map_err(|error| context(error, "serialize validation record"))?;

    let train_summary = summary_from_result(&train, args.strategy_id, args.dataset.id, "train")?;
    let mut validation_summary =
        summary_from_result(&validation, args.strategy_id, args.dataset.id, "validation")?;
    validation_summary.gate_passed = Some(gate.pass);
    validation_summary.score = score_value;
    validation_summary.score_breakdown_json = score_json;
    validation_summary.benchmark_result_json = Some(benchmark_json);

    let record = ValidationRecordRow {
        id: None,
        strategy_id: args.strategy_id,
        dataset_id: args.dataset.id,
        record_version: judge.validation_record.into(),
        gate_passed: gate.pass,
        score: score_value,
        record_json,
        created_at: None,
        discovery_run_id: None,
    };

    Ok(CandidateExecutionOutput {
        train_summary,
        train_trades: trade_rows(&train.trades),
        validation_summary,
        validation_trades: trade_rows(&validation.trades),
        record,
        digest: CandidateResultDigest {
            gate_passed: gate.pass,
            score: score_value,
        },
        walk_forward: None,
    })
}

/// Execute a fixed candidate on every declared inner Train fold. P12c-2b
/// will supply the declaration from a versioned run and persist this output;
/// this entry point has no IO, database access, ranking or admission effect.
/// It intentionally builds each training signal from only that training
/// prefix, and each inner-validation signal from only its own prefix.
pub fn execute_candidate_walk_forward(
    args: &ExecuteCandidateArgs<'_>,
    declaration: &WalkForwardPlan,
) -> Result<WalkForwardExecutionEvidence, CandidateExecutionError> {
    if args.strategy_id < 1 {
        return fail("strategy_id must be positive");
    }
    if args.dataset.id != args.config.dataset.id
        || args.dataset.content_hash != args.config.dataset.content_hash
    {
        return fail("walk-forward dataset identity does not match discovery config");
    }
    let candle_count = u64::try_from(args.candles.len())
        .map_err(|_| CandidateExecutionError("candle count exceeds u64".into()))?;
    if declaration.total_bars != candle_count {
        return fail("walk-forward totalBars does not match the supplied dataset");
    }
    let strategy = CandidateStrategy::parse(&args.candidate.strategy)?;
    if strategy.fee_pct != args.config.benchmark_costs.fee_pct
        || strategy.slip_pct != args.config.benchmark_costs.slip_pct
    {
        return fail("candidate costs do not match the resolved benchmark costs");
    }
    let computed_hash = strategy_hash(
        &args.candidate.strategy,
        strategy.fee_pct,
        strategy.slip_pct,
    )
    .map_err(|error| context(error, "candidate strategy identity"))?;
    if computed_hash != args.candidate.strategy_hash {
        return fail("candidate strategy content does not match its strategy_hash");
    }
    let embargo = strategy.embargo(args.config.embargo.holding_allowance_bars)?;
    if declaration.embargo_bars != embargo.embargo_bars as u64 {
        return fail("walk-forward embargoBars differs from the candidate's derived embargo");
    }
    if declaration.minimum_train_bars < embargo.max_signal_lookback_bars as u64 {
        return fail("walk-forward minimumTrainBars is below the candidate signal lookback");
    }
    let plan = evaluate_walk_forward_plan(declaration)
        .map_err(|error| context(error, "plan walk-forward folds"))?;
    let mut evidence = WalkForwardExecutionEvidence {
        version: WALK_FORWARD_EVIDENCE_VERSION,
        execution_contract: EXECUTION_CONTRACT_VERSION,
        metrics_contract: METRICS_CONTRACT_VERSION,
        candidate_index: args.candidate.index,
        strategy_id: args.strategy_id,
        strategy_hash: args.candidate.strategy_hash.clone(),
        dataset_id: args.dataset.id,
        dataset_hash: args.dataset.content_hash.into(),
        interval: args.dataset.interval.into(),
        embargo,
        start_equity: args.config.execution.start_equity,
        fee_pct: strategy.fee_pct,
        slip_pct: strategy.slip_pct,
        plan,
        folds: Vec::new(),
    };
    if evidence.plan.status == WalkForwardStatus::NotEligible {
        return Ok(evidence);
    }

    let outer_train = evidence
        .plan
        .outer_train
        .expect("eligible plan has outer Train");
    let outer_train_end = usize::try_from(outer_train.to)
        .ok()
        .and_then(|index| index.checked_add(1))
        .ok_or_else(|| CandidateExecutionError("outer Train cannot be sliced".into()))?;
    let train_only_candles = args.candles.get(..outer_train_end).ok_or_else(|| {
        CandidateExecutionError("outer Train exceeds the supplied candles".into())
    })?;
    validate_timestamps(train_only_candles)?;

    for window in &evidence.plan.folds {
        let train_end = usize::try_from(window.train.to)
            .ok()
            .and_then(|index| index.checked_add(1))
            .ok_or_else(|| CandidateExecutionError("inner Train cannot be sliced".into()))?;
        let validation_end = usize::try_from(window.validation.to)
            .ok()
            .and_then(|index| index.checked_add(1))
            .ok_or_else(|| CandidateExecutionError("inner validation cannot be sliced".into()))?;
        let training_candles = train_only_candles
            .get(..train_end)
            .ok_or_else(|| CandidateExecutionError("inner Train exceeds outer Train".into()))?;
        let validation_candles = train_only_candles.get(..validation_end).ok_or_else(|| {
            CandidateExecutionError("inner validation exceeds outer Train".into())
        })?;
        let training_signals = strategy.build_signals(training_candles)?;
        let validation_signals = strategy.build_signals(validation_candles)?;
        let train = run_backtest(
            training_candles,
            &training_signals,
            &strategy.backtest_config(
                args.dataset.interval,
                args.config.execution.start_equity,
                window.train.from,
                window.train.to,
            )?,
        )
        .map_err(|error| context(error, "run inner Train backtest"))?;
        let validation = run_backtest(
            validation_candles,
            &validation_signals,
            &strategy.backtest_config(
                args.dataset.interval,
                args.config.execution.start_equity,
                window.validation.from,
                window.validation.to,
            )?,
        )
        .map_err(|error| context(error, "run inner validation backtest"))?;
        evidence.folds.push(WalkForwardFoldEvidence {
            window: *window,
            train: WalkForwardSegmentEvidence {
                metrics: encode_metrics(&train.metrics)?,
                trades: trade_rows(&train.trades),
            },
            validation: WalkForwardSegmentEvidence {
                metrics: encode_metrics(&validation.metrics)?,
                trades: trade_rows(&validation.trades),
            },
        });
    }
    Ok(evidence)
}

/// Resolve the per-candidate embargo and bar count from the frozen v3 input.
/// Called before a run is written and again by the worker; an ineligible
/// candidate never enters the queue or produces a partial fold artifact.
pub fn declared_walk_forward_plan(
    config: &ResolvedDiscoveryConfig,
    candidate: &EnumeratedCandidate,
    candle_count: usize,
    input: WalkForwardInput,
) -> Result<WalkForwardPlan, CandidateExecutionError> {
    let report = candidate_walk_forward_report(config, candidate, candle_count, input)?;
    if report.status != WalkForwardStatus::Eligible {
        return fail("walk-forward plan is NOT_ELIGIBLE for this candidate");
    }
    Ok(report.plan)
}

/// The candidate's P12c report derived from its own strategy (embargo and
/// signal lookback) and the verified bar count. `Err` when no plan exists;
/// a `NOT_ELIGIBLE` report is returned rather than failed, for admission.
pub fn candidate_walk_forward_report(
    config: &ResolvedDiscoveryConfig,
    candidate: &EnumeratedCandidate,
    candle_count: usize,
    input: WalkForwardInput,
) -> Result<WalkForwardReport, CandidateExecutionError> {
    let strategy = CandidateStrategy::parse(&candidate.strategy)?;
    let embargo = strategy.embargo(config.embargo.holding_allowance_bars)?;
    if input.minimum_train_bars < embargo.max_signal_lookback_bars as u64 {
        return fail("walk-forward minimumTrainBars is below the candidate signal lookback");
    }
    let total_bars = u64::try_from(candle_count)
        .map_err(|_| CandidateExecutionError("candle count exceeds u64".into()))?;
    let plan = WalkForwardPlan {
        total_bars,
        embargo_bars: embargo.embargo_bars as u64,
        minimum_train_bars: input.minimum_train_bars,
        fold_validation_bars: input.fold_validation_bars,
        fold_count: input.fold_count,
    };
    evaluate_walk_forward_plan(&plan).map_err(|error| context(error, "plan walk-forward folds"))
}

/// The trial ledger's split identity for one candidate (`docs/trial-ledger-v1.md`
/// §4.3, §20). It commits to the frozen inputs AND the windows the executor
/// derives from them — this candidate's embargo, the outer
/// Train/Validation/Test split and, for a v3 run, the declared folds — so two
/// events with one `splitHash` were evaluated on the same bars. A derivation
/// that fails is recorded as `null` (the candidate then fails in execution);
/// the identity still changes whenever an input changes.
pub fn trial_split_identity(
    config: &ResolvedDiscoveryConfig,
    candidate: &EnumeratedCandidate,
    candle_count: usize,
) -> Value {
    let embargo = CandidateStrategy::parse(&candidate.strategy)
        .and_then(|strategy| strategy.embargo(config.embargo.holding_allowance_bars))
        .ok();
    let split = embargo.and_then(|embargo| {
        plan_validation_split(i64::try_from(candle_count).ok()?, embargo.embargo_bars).ok()
    });
    let walk_forward = config.walk_forward.map(|input| {
        let report = embargo.and_then(|embargo| {
            evaluate_walk_forward_plan(&WalkForwardPlan {
                total_bars: u64::try_from(candle_count).ok()?,
                embargo_bars: u64::try_from(embargo.embargo_bars).ok()?,
                minimum_train_bars: input.minimum_train_bars,
                fold_validation_bars: input.fold_validation_bars,
                fold_count: input.fold_count,
            })
            .ok()
        });
        serde_json::json!({ "declaration": input, "report": report })
    });
    serde_json::json!({
        "contracts": {
            "split": config.contracts.split,
            "embargo": config.contracts.embargo,
        },
        "totalBars": candle_count,
        "holdingAllowanceBars": config.embargo.holding_allowance_bars,
        "embargo": embargo,
        "split": split,
        "walkForward": walk_forward,
    })
}

#[cfg(test)]
#[path = "warmup_controls.rs"]
mod warmup_controls;

#[cfg(test)]
thread_local! {
    pub(crate) static ORIGINAL_WARMUP_ENTRIES: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    pub(crate) static DENY_ORIGINAL_WARMUP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Fixed internal reuse of execution's original parse/embargo boundary.
/// It does not accept candles or confer any historical source authority.
pub(crate) fn original_candidate_embargo(
    definition: &Value,
    holding_allowance_bars: i64,
) -> Result<EmbargoDerivation, CandidateExecutionError> {
    #[cfg(test)]
    {
        ORIGINAL_WARMUP_ENTRIES.with(|v| {
            let (all, dsl) = v.get();
            v.set((all + 1, dsl + usize::from(definition["mode"] == "dsl")));
        });
        assert!(
            !DENY_ORIGINAL_WARMUP.with(std::cell::Cell::get),
            "warmup analysis must follow complete preflight and lineage agreement"
        );
    }
    CandidateStrategy::parse(definition)?.embargo(holding_allowance_bars)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::repositories::validate_validation_bundle;
    use alpha_factor_forge::discovery_core::{
        config::parse_discovery_config, enumerate::enumerate_candidates,
    };
    use serde_json::json;

    const RUNNER_CONFIG_FIXTURE: &str =
        include_str!("../../../fixtures/rs-core/runner-config-v1.json");

    fn test_config_and_candidate() -> (ResolvedDiscoveryConfig, EnumeratedCandidate, i64) {
        let fixture: Value =
            serde_json::from_str(RUNNER_CONFIG_FIXTURE).expect("parse runner config fixture");
        let mut input = fixture["enumerationCases"][0]["input"].clone();
        input["embargo"]["holdingAllowanceBars"] = json!(0);
        input["randomEntry"]["runs"] = json!(5);
        input["gateConfig"]["maxMonthlyContribution"] = json!(1);
        input["bases"][0]["axes"] = json!([]);
        input["bases"][0]["strategy"]["fastMA"] = json!(1);
        input["bases"][0]["strategy"]["slowMA"] = json!(2);
        input["bases"][0]["strategy"]["entrySig"] = json!("priceBelowSlow");
        input["bases"][0]["strategy"]["exitSig"] = json!("priceAboveSlow");

        let config = parse_discovery_config(&input, 4.0).expect("admit test config");
        let plan = enumerate_candidates(&config).expect("enumerate test candidate");
        assert_eq!(plan.candidates.len(), 1);
        (
            config,
            plan.candidates[0].clone(),
            plan.tested_combinations.n,
        )
    }

    fn alternating_candles(count: usize) -> Vec<Candle> {
        let start = 1_577_836_800_000i64;
        (0..count)
            .map(|index| {
                let close = if index % 2 == 0 { 110.0 } else { 90.0 };
                Candle {
                    timestamp: start + index as i64 * 86_400_000,
                    open: close,
                    high: close + 1.0,
                    low: close - 1.0,
                    close,
                    volume: 1_000.0,
                }
            })
            .collect()
    }

    fn dsl_config_and_candidate() -> (ResolvedDiscoveryConfig, EnumeratedCandidate, i64) {
        let fixture: Value = serde_json::from_str(RUNNER_CONFIG_FIXTURE).unwrap();
        let mut input = fixture["enumerationCases"][0]["input"].clone();
        input["envelopeVersion"] = json!("discovery-config-v2");
        input["contracts"]["enumeration"] = json!("discovery-enumeration-v2");
        input["contracts"]["strategyDsl"] = json!("strategy-dsl-v1");
        input["embargo"]["holdingAllowanceBars"] = json!(0);
        input["randomEntry"]["runs"] = json!(5);
        input["gateConfig"]["maxMonthlyContribution"] = json!(1);
        input["bases"] = json!([{
            "id": "dsl-cross",
            "presetVersion": "discovery-dsl-preset-v1",
            "strategy": {
                "mode": "dsl",
                "dsl": {
                    "version": "strategy-dsl-v1",
                    "name": "Fixed SMA cross",
                    "params": {"fast": 2, "slow": 3},
                    "entry": {"op":"CROSS_UP","args":[
                        {"ind":"SMA","src":"CLOSE","len":"$fast"},
                        {"ind":"SMA","src":"CLOSE","len":"$slow"}
                    ]},
                    "exit": {"op":"CROSS_DOWN","args":[
                        {"ind":"SMA","src":"CLOSE","len":"$fast"},
                        {"ind":"SMA","src":"CLOSE","len":"$slow"}
                    ]}
                },
                "slPct": 2,
                "tpPct": 4,
                "feePct": 0.05,
                "slipPct": 0.02,
                "sizePct": 100,
                "fillMode": "nextOpen",
                "direction": "long"
            },
            "axes": []
        }]);
        let config = parse_discovery_config(&input, 4.0).expect("admit DSL config");
        let plan = enumerate_candidates(&config).expect("enumerate DSL candidate");
        assert_eq!(plan.candidates.len(), 1);
        (
            config,
            plan.candidates[0].clone(),
            plan.tested_combinations.n,
        )
    }

    pub(crate) fn representative_output() -> CandidateExecutionOutput {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let candles = alternating_candles(600);
        execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        })
        .expect("execute representative candidate")
    }

    #[test]
    fn fixed_candidate_folds_keep_costed_evidence_inside_outer_train() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let candles = alternating_candles(120);
        let derived = CandidateStrategy::parse(&candidate.strategy)
            .unwrap()
            .embargo(config.embargo.holding_allowance_bars)
            .unwrap();
        let declaration = WalkForwardPlan {
            total_bars: candles.len() as u64,
            embargo_bars: derived.embargo_bars as u64,
            minimum_train_bars: 20,
            fold_validation_bars: 8,
            fold_count: 3,
        };
        let args = ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        };
        let evidence = execute_candidate_walk_forward(&args, &declaration).unwrap();
        assert_eq!(evidence.version, WALK_FORWARD_EVIDENCE_VERSION);
        assert_eq!(evidence.plan.status, WalkForwardStatus::Eligible);
        assert_eq!(evidence.folds.len(), 3);
        let outer = plan_validation_split(120, derived.embargo_bars).unwrap();
        for fold in &evidence.folds {
            assert!(fold.window.validation.to < outer.validation.from);
            let first = candles[fold.window.validation.from as usize].timestamp;
            let last = candles[fold.window.validation.to as usize].timestamp;
            for trade in &fold.validation.trades {
                assert!((first..=last).contains(&trade.entry_time));
                assert!((first..=last).contains(&trade.exit_time));
            }
            assert_eq!(
                fold.validation.metrics["values"]["tradeCount"],
                json!(fold.validation.trades.len())
            );
        }
        let serialized = serde_json::to_value(&evidence).unwrap();
        assert!(serialized["plan"].get("validation").is_none());
        assert!(serialized["plan"].get("test").is_none());
    }

    #[test]
    fn outer_holdout_and_later_inner_bars_cannot_change_earlier_fold_evidence() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let candles = alternating_candles(120);
        let derived = CandidateStrategy::parse(&candidate.strategy)
            .unwrap()
            .embargo(config.embargo.holding_allowance_bars)
            .unwrap();
        let declaration = WalkForwardPlan {
            total_bars: 120,
            embargo_bars: derived.embargo_bars as u64,
            minimum_train_bars: 20,
            fold_validation_bars: 8,
            fold_count: 3,
        };
        let execute = |candles: &[Candle]| {
            execute_candidate_walk_forward(
                &ExecuteCandidateArgs {
                    config: &config,
                    candidate: &candidate,
                    tested_combinations,
                    strategy_id: 11,
                    dataset: ExecutionDataset {
                        id: config.dataset.id,
                        content_hash: &config.dataset.content_hash,
                        interval: "1d",
                    },
                    candles,
                },
                &declaration,
            )
            .unwrap()
        };
        let baseline = execute(&candles);
        let outer_train_end = baseline.plan.outer_train.unwrap().to as usize + 1;
        let mut hidden_changed = candles.clone();
        for candle in &mut hidden_changed[outer_train_end..] {
            candle.timestamp = i64::MAX;
            candle.open = 1_000_000.0;
            candle.high = 1_000_000.0;
            candle.low = 1_000_000.0;
            candle.close = 1_000_000.0;
        }
        assert_eq!(
            serde_json::to_value(execute(&candles)).unwrap(),
            serde_json::to_value(execute(&hidden_changed)).unwrap()
        );

        let mut later_changed = candles.clone();
        let first_fold_end = baseline.folds[0].window.validation.to as usize + 1;
        for candle in &mut later_changed[first_fold_end..outer_train_end] {
            candle.open = 150.0;
            candle.high = 151.0;
            candle.low = 149.0;
            candle.close = 150.0;
        }
        let changed = execute(&later_changed);
        assert_eq!(
            serde_json::to_value(&baseline.folds[0]).unwrap(),
            serde_json::to_value(&changed.folds[0]).unwrap()
        );
    }

    #[test]
    fn infeasible_folds_do_not_execute_and_mismatched_declarations_fail() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let candles = alternating_candles(96);
        let derived = CandidateStrategy::parse(&candidate.strategy)
            .unwrap()
            .embargo(config.embargo.holding_allowance_bars)
            .unwrap();
        let mut declaration = WalkForwardPlan {
            total_bars: 96,
            embargo_bars: derived.embargo_bars as u64,
            minimum_train_bars: 20,
            fold_validation_bars: 10,
            fold_count: 3,
        };
        let args = ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        };
        let report = execute_candidate_walk_forward(&args, &declaration).unwrap();
        assert_eq!(report.plan.status, WalkForwardStatus::NotEligible);
        assert!(report.folds.is_empty());

        declaration.total_bars += 1;
        assert!(execute_candidate_walk_forward(&args, &declaration)
            .unwrap_err()
            .0
            .contains("totalBars"));
        declaration.total_bars = 96;
        declaration.embargo_bars += 1;
        assert!(execute_candidate_walk_forward(&args, &declaration)
            .unwrap_err()
            .0
            .contains("embargoBars"));
        declaration.embargo_bars -= 1;
        declaration.minimum_train_bars = 1;
        assert!(execute_candidate_walk_forward(&args, &declaration)
            .unwrap_err()
            .0
            .contains("lookback"));
    }

    #[test]
    fn fixed_dsl_candidate_uses_the_same_train_only_fold_boundary() {
        let (config, candidate, tested_combinations) = dsl_config_and_candidate();
        let candles = alternating_candles(240);
        let derived = CandidateStrategy::parse(&candidate.strategy)
            .unwrap()
            .embargo(config.embargo.holding_allowance_bars)
            .unwrap();
        let declaration = WalkForwardPlan {
            total_bars: 240,
            embargo_bars: derived.embargo_bars as u64,
            minimum_train_bars: 30,
            fold_validation_bars: 12,
            fold_count: 3,
        };
        let execute = |candles: &[Candle]| {
            execute_candidate_walk_forward(
                &ExecuteCandidateArgs {
                    config: &config,
                    candidate: &candidate,
                    tested_combinations,
                    strategy_id: 12,
                    dataset: ExecutionDataset {
                        id: config.dataset.id,
                        content_hash: &config.dataset.content_hash,
                        interval: "1d",
                    },
                    candles,
                },
                &declaration,
            )
            .unwrap()
        };
        let baseline = execute(&candles);
        assert_eq!(baseline.plan.status, WalkForwardStatus::Eligible);
        assert_eq!(baseline.folds.len(), 3);
        let mut hidden_changed = candles.clone();
        let outer_train_end = baseline.plan.outer_train.unwrap().to as usize + 1;
        hidden_changed[outer_train_end].timestamp = i64::MAX;
        assert_eq!(
            serde_json::to_value(baseline).unwrap(),
            serde_json::to_value(execute(&hidden_changed)).unwrap()
        );
    }

    #[test]
    fn executable_dsl_candidate_runs_through_the_existing_pipeline() {
        let (config, candidate, tested_combinations) = dsl_config_and_candidate();
        let output = execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 12,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &alternating_candles(600),
        })
        .expect("execute DSL candidate");
        let record: Value = serde_json::from_str(&output.record.record_json).unwrap();
        assert_eq!(record["embargo"]["maxSignalLookbackBars"], 4);
        assert_eq!(
            config.contracts.strategy_dsl.as_deref(),
            Some("strategy-dsl-v1")
        );
    }

    #[test]
    fn dsl_embargo_rejects_an_invalid_allowance_at_the_execution_boundary() {
        let (_, candidate, _) = dsl_config_and_candidate();
        let strategy = CandidateStrategy::parse(&candidate.strategy).expect("parse DSL candidate");
        let error = strategy.embargo(-1).unwrap_err();
        assert!(error.to_string().contains("non-negative safe integer"));
    }

    #[test]
    fn rejects_a_chrono_invalid_timestamp_before_execution() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let mut candles = alternating_candles(600);
        candles[0].timestamp = i64::MAX;
        let result = execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 1,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        });
        let error = match result {
            Ok(_) => panic!("timestamp must fail closed"),
            Err(error) => error,
        };
        assert!(error.0.contains("outside chrono's UTC millisecond range"));
    }

    #[test]
    fn hidden_test_timestamp_is_not_read_by_candidate_execution() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let mut candles = alternating_candles(600);
        candles.last_mut().expect("hidden Test candle").timestamp = i64::MAX;

        execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        })
        .expect("hidden Test candle content must not affect Train/Validation execution");
    }

    #[test]
    fn rejects_tested_combinations_above_the_javascript_safe_integer_boundary() {
        let (config, candidate, _) = test_config_and_candidate();
        let candles = alternating_candles(600);
        let result = execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations: JS_MAX_SAFE_INTEGER + 1,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        });
        let error = match result {
            Ok(_) => panic!("unsafe testedCombinations must fail before Gate or Score"),
            Err(error) => error,
        };

        assert!(error.0.contains("positive JavaScript safe integer"));
    }

    #[test]
    fn produced_bundle_passes_the_persist_validator() {
        let (config, candidate, tested_combinations) = test_config_and_candidate();
        let candles = alternating_candles(600);
        let output = execute_candidate(&ExecuteCandidateArgs {
            config: &config,
            candidate: &candidate,
            tested_combinations,
            strategy_id: 11,
            dataset: ExecutionDataset {
                id: config.dataset.id,
                content_hash: &config.dataset.content_hash,
                interval: "1d",
            },
            candles: &candles,
        })
        .expect("execute representative candidate");

        validate_validation_bundle(
            &output.train_summary,
            &output.validation_summary,
            &output.record,
        )
        .expect("composer output must satisfy PERSIST-001");
        assert_eq!(
            output.validation_summary.score.is_some(),
            output.digest.gate_passed
        );
        assert_eq!(output.record.score, output.digest.score);
        assert!(output
            .record
            .record_json
            .contains("\"version\":\"validation-record-v2\""));
    }

    fn collect_required_field_paths(value: &Value, path: &str, paths: &mut Vec<String>) {
        match value {
            Value::Object(object) => {
                // Map entries are evidence values, not statically named DTO fields.
                if path.ends_with("/monthlyReturns") || path.ends_with("/nonFinite") {
                    return;
                }
                for (key, child) in object {
                    let child_path = format!("{path}/{key}");
                    paths.push(child_path.clone());
                    collect_required_field_paths(child, &child_path, paths);
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    collect_required_field_paths(child, &format!("{path}/{index}"), paths);
                }
            }
            _ => {}
        }
    }

    fn remove_object_field(value: &mut Value, pointer: &str) {
        let (parent_pointer, key) = pointer.rsplit_once('/').expect("field JSON pointer");
        value
            .pointer_mut(parent_pointer)
            .and_then(Value::as_object_mut)
            .expect("field parent object")
            .remove(key)
            .expect("required field exists");
    }

    #[test]
    fn stored_trades_say_why_they_ended() {
        let output = representative_output();
        for trades in [&output.train_trades, &output.validation_trades] {
            assert!(trades.len() > 1);
            assert_eq!(trades[0].reason.as_deref(), Some("signal"));
            assert!(trades
                .iter()
                .all(|trade| matches!(trade.reason.as_deref(), Some("signal" | "eod"))));
        }
    }

    #[test]
    fn every_present_v2_dto_field_is_required_before_persistence() {
        let output = representative_output();
        let envelope: Value = serde_json::from_str(&output.record.record_json).unwrap();
        let mut paths = Vec::new();
        collect_required_field_paths(&envelope, "", &mut paths);
        assert!(
            paths.len() > 150,
            "the mutation matrix must cover the full nested DTO"
        );

        for path in paths {
            let mut mutant = envelope.clone();
            remove_object_field(&mut mutant, &path);
            let record = ValidationRecordRow {
                id: None,
                strategy_id: output.record.strategy_id,
                dataset_id: output.record.dataset_id,
                record_version: output.record.record_version.clone(),
                gate_passed: output.record.gate_passed,
                score: output.record.score,
                record_json: serde_json::to_string(&mutant).unwrap(),
                created_at: None,
                discovery_run_id: None,
            };
            assert!(
                validate_validation_bundle(
                    &output.train_summary,
                    &output.validation_summary,
                    &record,
                )
                .is_err(),
                "removing required field {path} must fail closed"
            );
        }
    }

    #[test]
    fn rejects_legacy_and_unknown_record_versions_on_new_writes() {
        for version in ["validation-record-v1", "validation-record-v999"] {
            let output = representative_output();
            let record = ValidationRecordRow {
                id: None,
                strategy_id: output.record.strategy_id,
                dataset_id: output.record.dataset_id,
                record_version: version.into(),
                gate_passed: output.record.gate_passed,
                score: output.record.score,
                record_json: output.record.record_json,
                created_at: None,
                discovery_run_id: None,
            };
            let error = validate_validation_bundle(
                &output.train_summary,
                &output.validation_summary,
                &record,
            )
            .expect_err("unsupported write version must fail closed");
            let message = error.to_string();
            assert!(
                message.contains("validation-record") || message.contains("unsupported"),
                "version dispatch error should be explicit: {message}"
            );
        }
    }
}

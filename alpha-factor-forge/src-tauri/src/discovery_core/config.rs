//! `discovery-config-v1`: strict input parsing for a discovery run, ported
//! from `src/services/discoveryConfig.ts` (PR #66 Resolution D2 + D4).
//!
//! This is the run's only admission gate. Parsing walks the raw JSON by hand
//! instead of deriving `Deserialize`, because the reference implementation's
//! path-qualified messages and its exact rejection ORDER are part of the
//! contract: an operator who fixes the first reported problem must see the
//! same next problem in both languages.
//!
//! Pure: no Tauri, rusqlite, threads, events, UI, or Test-segment execution.

use serde::Serialize;
use serde_json::{Map, Value};

use super::backtest::EXECUTION_CONTRACT_VERSION;
use super::benchmarks::BENCHMARK_CONTRACT_VERSION;
use super::dsl::{validate_strategy_dsl, STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSIONS};
use super::embargo::EMBARGO_CONTRACT_VERSION;
use super::gate::{resolve_gate_config, GateConfig, GateConfigOverrides};
use super::identity::{DATASET_HASH_VERSION, STRATEGY_HASH_VERSION};
use super::judge::{JudgeVersions, JUDGES, JUDGE_V1, JUDGE_V2};
use super::metrics::METRICS_CONTRACT_VERSION;
use super::score::{ScoreCaps, ScoreConfig, ScoreWeights, SCORE_FORMULA_VERSION};
use super::seed::DISCOVERY_SEED_VERSION;
use super::split::SPLIT_CONTRACT_VERSION;
use super::walk_forward::{
    WALK_FORWARD_EVIDENCE_VERSION, WALK_FORWARD_MAX_FOLDS, WALK_FORWARD_VERSION,
};

pub const DISCOVERY_CONFIG_VERSION: &str = "discovery-config-v1";
pub const DISCOVERY_CONFIG_VERSION_V2: &str = "discovery-config-v2";
pub const DISCOVERY_CONFIG_VERSION_V3: &str = "discovery-config-v3";
pub const DISCOVERY_PRESET_VERSION: &str = "discovery-preset-v1";
pub const DISCOVERY_DSL_PRESET_VERSION: &str = "discovery-dsl-preset-v1";
pub const DISCOVERY_ENUMERATION_VERSION: &str = "discovery-enumeration-v1";
pub const DISCOVERY_ENUMERATION_VERSION_V2: &str = "discovery-enumeration-v2";
/// NUMERIC-SWEEP-001: every envelope may pin this instead of its own version.
/// It changes only which values an axis produces (see `axis_grid`).
pub const DISCOVERY_ENUMERATION_VERSION_V3: &str = "discovery-enumeration-v3";

pub const DISCOVERY_DEFAULT_CANDIDATE_CAP: i64 = 256;
pub const DISCOVERY_HARD_CANDIDATE_CAP: i64 = 4096;
pub const DISCOVERY_MAX_AXIS_VALUES: usize = 64;

const JS_MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
const MAX_U32: i64 = 4_294_967_295;
/// `MAX_RANDOM_ENTRY_RUNS` from `src/services/randomEntry.ts`.
const MAX_RANDOM_ENTRY_RUNS: i64 = 1000;
const BASE_ID_PATTERN: &str = "^[a-z0-9][a-z0-9-]*$";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

fn fail<T>(message: String) -> Result<T, ConfigError> {
    Err(ConfigError(message))
}

// ---------- parameter domains ----------

#[derive(Clone, Copy, PartialEq)]
enum NumericDomain {
    Period,
    Level,
    Positive,
    /// Bounded at 100, not merely at 0: these legacy percent units are divided
    /// by 100 before the engine's normalized-fraction check, which rejects
    /// anything above 1. Admitting 101 would queue a run guaranteed to throw
    /// once a job executes.
    Percent,
    SizePercent,
}

/// Every numeric `ParamsStrategy` field with its domain, in declaration order.
const NUMERIC_PARAM_DOMAINS: [(&str, NumericDomain); 16] = [
    ("fastMA", NumericDomain::Period),
    ("slowMA", NumericDomain::Period),
    ("emaPeriod", NumericDomain::Period),
    ("rsiPeriod", NumericDomain::Period),
    ("rsiBuy", NumericDomain::Level),
    ("rsiSell", NumericDomain::Level),
    ("macdFast", NumericDomain::Period),
    ("macdSlow", NumericDomain::Period),
    ("macdSignal", NumericDomain::Period),
    ("bbPeriod", NumericDomain::Period),
    ("bbMult", NumericDomain::Positive),
    ("slPct", NumericDomain::Percent),
    ("tpPct", NumericDomain::Percent),
    ("feePct", NumericDomain::Percent),
    ("slipPct", NumericDomain::Percent),
    ("sizePct", NumericDomain::SizePercent),
];

/// Hypothesis axes only: `feePct`, `slipPct`, and `sizePct` are execution
/// model and are deliberately absent.
///
/// A closed enum, not a string: `&'static str` would only promise that the
/// text outlives the program — ANY literal satisfies it, so a caller could
/// still build an axis naming a non-whitelisted key. Illegal axis keys are
/// unrepresentable here, and `parse` is the only way in.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum AxisKey {
    #[serde(rename = "fastMA")]
    FastMa,
    #[serde(rename = "slowMA")]
    SlowMa,
    #[serde(rename = "emaPeriod")]
    EmaPeriod,
    #[serde(rename = "rsiPeriod")]
    RsiPeriod,
    #[serde(rename = "rsiBuy")]
    RsiBuy,
    #[serde(rename = "rsiSell")]
    RsiSell,
    #[serde(rename = "macdFast")]
    MacdFast,
    #[serde(rename = "macdSlow")]
    MacdSlow,
    #[serde(rename = "macdSignal")]
    MacdSignal,
    #[serde(rename = "bbPeriod")]
    BbPeriod,
    #[serde(rename = "bbMult")]
    BbMult,
    #[serde(rename = "slPct")]
    SlPct,
    #[serde(rename = "tpPct")]
    TpPct,
}

impl AxisKey {
    /// The whitelist itself, in the reference's declared order.
    pub const ALL: [AxisKey; 13] = [
        AxisKey::FastMa,
        AxisKey::SlowMa,
        AxisKey::EmaPeriod,
        AxisKey::RsiPeriod,
        AxisKey::RsiBuy,
        AxisKey::RsiSell,
        AxisKey::MacdFast,
        AxisKey::MacdSlow,
        AxisKey::MacdSignal,
        AxisKey::BbPeriod,
        AxisKey::BbMult,
        AxisKey::SlPct,
        AxisKey::TpPct,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AxisKey::FastMa => "fastMA",
            AxisKey::SlowMa => "slowMA",
            AxisKey::EmaPeriod => "emaPeriod",
            AxisKey::RsiPeriod => "rsiPeriod",
            AxisKey::RsiBuy => "rsiBuy",
            AxisKey::RsiSell => "rsiSell",
            AxisKey::MacdFast => "macdFast",
            AxisKey::MacdSlow => "macdSlow",
            AxisKey::MacdSignal => "macdSignal",
            AxisKey::BbPeriod => "bbPeriod",
            AxisKey::BbMult => "bbMult",
            AxisKey::SlPct => "slPct",
            AxisKey::TpPct => "tpPct",
        }
    }

    /// The ONLY constructor from untrusted text.
    pub fn parse(value: &str) -> Option<AxisKey> {
        AxisKey::ALL.into_iter().find(|key| key.as_str() == value)
    }
}

/// Whitelist as strings, derived from `AxisKey::ALL` so the two cannot drift.
pub fn discovery_axis_keys() -> [&'static str; 13] {
    let mut out = [""; 13];
    let mut index = 0;
    while index < AxisKey::ALL.len() {
        out[index] = AxisKey::ALL[index].as_str();
        index += 1;
    }
    out
}

pub const DISCOVERY_SUPPORTED_SIGNAL_IDS: [&str; 12] = [
    "maCrossUp",
    "maCrossDown",
    "emaCrossUp",
    "emaCrossDown",
    "priceAboveSlow",
    "priceBelowSlow",
    "rsiOversold",
    "rsiOverbought",
    "macdCrossUp",
    "macdCrossDown",
    "bbLowerTouch",
    "bbUpperTouch",
];

/// What each supported signal is, for whoever writes a strategy without
/// reading `signals.rs`. Same order as `DISCOVERY_SUPPORTED_SIGNAL_IDS`.
const SIGNAL_MEANINGS: [(&str, &str); 12] = [
    ("maCrossUp", "SMA(fastMA) crosses above SMA(slowMA)"),
    ("maCrossDown", "SMA(fastMA) crosses below SMA(slowMA)"),
    ("emaCrossUp", "close crosses above EMA(emaPeriod)"),
    ("emaCrossDown", "close crosses below EMA(emaPeriod)"),
    ("priceAboveSlow", "close is above SMA(slowMA)"),
    ("priceBelowSlow", "close is below SMA(slowMA)"),
    ("rsiOversold", "RSI(rsiPeriod) crosses back above rsiBuy"),
    ("rsiOverbought", "RSI(rsiPeriod) crosses back below rsiSell"),
    ("macdCrossUp", "the MACD line crosses above its signal line"),
    (
        "macdCrossDown",
        "the MACD line crosses below its signal line",
    ),
    ("bbLowerTouch", "close is below the lower Bollinger band"),
    ("bbUpperTouch", "close is above the upper Bollinger band"),
];

const FILL_MODES: [&str; 2] = ["close", "nextOpen"];
const DIRECTIONS: [&str; 3] = ["long", "short", "both"];

const STRATEGY_KEYS: [&str; 25] = [
    "mode",
    "fastMA",
    "slowMA",
    "emaPeriod",
    "rsiPeriod",
    "rsiBuy",
    "rsiSell",
    "macdFast",
    "macdSlow",
    "macdSignal",
    "bbPeriod",
    "bbMult",
    "entrySig",
    "exitSig",
    "entryRules",
    "exitRules",
    "entryCode",
    "exitCode",
    "slPct",
    "tpPct",
    "feePct",
    "slipPct",
    "sizePct",
    "fillMode",
    "direction",
];

const DSL_STRATEGY_KEYS: [&str; 9] = [
    "mode",
    "dsl",
    "slPct",
    "tpPct",
    "feePct",
    "slipPct",
    "sizePct",
    "fillMode",
    "direction",
];

const GATE_KEYS: [&str; 8] = [
    "minTrades",
    "minAvgTradeReturn",
    "rollingWindowBars",
    "minRollingPositiveRatio",
    "maxDrawdown",
    "maxMonthlyContribution",
    "maxSingleTradeContribution",
    "minRandomEntryPercentile",
];

const SCORE_CAP_KEYS: [&str; 8] = [
    "cagr",
    "sortino",
    "calmar",
    "profitFactor",
    "consistencySigmaScale",
    "complexityUnits",
    "turnover",
    "dataMiningLog10",
];

const SCORE_WEIGHT_KEYS: [&str; 9] = [
    "cagr",
    "sortino",
    "calmar",
    "regime",
    "profitFactor",
    "consistency",
    "complexity",
    "turnover",
    "dataMining",
];

const ENVELOPE_KEYS: [&str; 13] = [
    "envelopeVersion",
    "contracts",
    "dataset",
    "bases",
    "embargo",
    "execution",
    "benchmarkCosts",
    "randomEntry",
    "gateConfig",
    "scoreConfig",
    "rootSeed",
    "caps",
    "maxConcurrency",
];
const ENVELOPE_KEYS_V3: [&str; 14] = [
    "envelopeVersion",
    "contracts",
    "dataset",
    "bases",
    "embargo",
    "execution",
    "benchmarkCosts",
    "randomEntry",
    "gateConfig",
    "scoreConfig",
    "rootSeed",
    "caps",
    "maxConcurrency",
    "walkForward",
];

// ---------- resolved shapes ----------

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryContractVersions {
    pub strategy_hash: String,
    pub dataset_hash: String,
    pub split: String,
    pub embargo: String,
    pub backtest: String,
    pub metrics: String,
    pub benchmarks: String,
    pub random_entry: String,
    pub gate: String,
    pub score: String,
    pub seed: String,
    pub enumeration: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy_dsl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_forward: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_forward_evidence: Option<String>,
}

pub fn discovery_contract_versions() -> DiscoveryContractVersions {
    discovery_contract_versions_for(DISCOVERY_CONFIG_VERSION)
}

/// The pins of a new config. Entries with alternatives keep the oldest one in
/// `discovery_contract_versions_for`; a new run is judged by the newest Gate.
pub fn new_run_contract_versions(envelope_version: &str) -> DiscoveryContractVersions {
    DiscoveryContractVersions {
        random_entry: JUDGE_V2.random_entry.into(),
        gate: JUDGE_V2.gate.into(),
        ..discovery_contract_versions_for(envelope_version)
    }
}

pub fn discovery_contract_versions_for(envelope_version: &str) -> DiscoveryContractVersions {
    let dsl = envelope_version != DISCOVERY_CONFIG_VERSION;
    let walk_forward = envelope_version == DISCOVERY_CONFIG_VERSION_V3;
    DiscoveryContractVersions {
        strategy_hash: STRATEGY_HASH_VERSION.into(),
        dataset_hash: DATASET_HASH_VERSION.into(),
        split: SPLIT_CONTRACT_VERSION.into(),
        embargo: EMBARGO_CONTRACT_VERSION.into(),
        backtest: EXECUTION_CONTRACT_VERSION.into(),
        metrics: METRICS_CONTRACT_VERSION.into(),
        benchmarks: BENCHMARK_CONTRACT_VERSION.into(),
        random_entry: JUDGE_V1.random_entry.into(),
        gate: JUDGE_V1.gate.into(),
        score: SCORE_FORMULA_VERSION.into(),
        seed: DISCOVERY_SEED_VERSION.into(),
        enumeration: if dsl {
            DISCOVERY_ENUMERATION_VERSION_V2
        } else {
            DISCOVERY_ENUMERATION_VERSION
        }
        .into(),
        strategy_dsl: dsl.then(|| STRATEGY_DSL_VERSION.into()),
        walk_forward: walk_forward.then(|| WALK_FORWARD_VERSION.into()),
        walk_forward_evidence: walk_forward.then(|| WALK_FORWARD_EVIDENCE_VERSION.into()),
    }
}

fn contract_entries(versions: &DiscoveryContractVersions) -> Vec<(&'static str, &str)> {
    // Sorted by key, matching the reference's sorted iteration order.
    let mut entries: Vec<(&'static str, &str)> = vec![
        ("backtest", versions.backtest.as_str()),
        ("benchmarks", versions.benchmarks.as_str()),
        ("datasetHash", versions.dataset_hash.as_str()),
        ("embargo", versions.embargo.as_str()),
        ("enumeration", versions.enumeration.as_str()),
        ("gate", versions.gate.as_str()),
        ("metrics", versions.metrics.as_str()),
        ("randomEntry", versions.random_entry.as_str()),
        ("score", versions.score.as_str()),
        ("seed", versions.seed.as_str()),
        ("split", versions.split.as_str()),
        ("strategyHash", versions.strategy_hash.as_str()),
    ];
    if let Some(strategy_dsl) = versions.strategy_dsl.as_deref() {
        entries.push(("strategyDsl", strategy_dsl));
    }
    if let Some(walk_forward) = versions.walk_forward.as_deref() {
        entries.push(("walkForward", walk_forward));
    }
    if let Some(walk_forward_evidence) = versions.walk_forward_evidence.as_deref() {
        entries.push(("walkForwardEvidence", walk_forward_evidence));
    }
    entries.sort_by(|left, right| left.0.cmp(right.0));
    entries
}

/// One grid axis. This is the SINGLE representation: the audit view that gets
/// serialized into the run record and the value the enumerator walks are the
/// same field, so a recorded config can never describe a different grid from
/// the one that actually produced the candidates.
///
/// `key` is a closed `AxisKey` enum, so an axis naming a non-whitelisted key
/// cannot be constructed at all — not even by a caller inside this crate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryAxis {
    pub key: AxisKey,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryBase {
    pub id: String,
    pub preset_version: String,
    /// The validated strategy object, kept as JSON so it hashes byte-for-byte
    /// like the TypeScript reference's own object.
    pub strategy: Value,
    pub axes: Vec<DiscoveryAxis>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetRef {
    pub id: i64,
    pub content_hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbargoInput {
    pub holding_allowance_bars: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionInput {
    pub start_equity: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkCostsInput {
    pub fee_pct: f64,
    pub slip_pct: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RandomEntryInput {
    pub runs: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapsInput {
    pub candidates: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedConcurrency {
    pub requested: Option<f64>,
    pub resolved: i64,
    pub logical_cores: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDiscoveryConfig {
    pub envelope_version: String,
    pub contracts: DiscoveryContractVersions,
    pub dataset: DatasetRef,
    pub bases: Vec<DiscoveryBase>,
    pub embargo: EmbargoInput,
    pub execution: ExecutionInput,
    pub benchmark_costs: BenchmarkCostsInput,
    pub random_entry: RandomEntryInput,
    pub gate_config: GateConfig,
    pub score_config: ScoreConfig,
    pub root_seed: u32,
    pub caps: CapsInput,
    pub concurrency: ResolvedConcurrency,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_forward: Option<WalkForwardInput>,
}

impl ResolvedDiscoveryConfig {
    /// The versions this run judges its candidates with.
    pub fn judge(&self) -> &'static JudgeVersions {
        JUDGES
            .iter()
            .find(|judge| judge.gate == self.contracts.gate)
            .expect("the parser accepts known Gate versions only")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalkForwardInput {
    pub minimum_train_bars: u64,
    pub fold_validation_bars: u64,
    pub fold_count: u64,
}

// ---------- strict readers ----------

fn require_object<'a>(value: &'a Value, path: &str) -> Result<&'a Map<String, Value>, ConfigError> {
    value
        .as_object()
        .ok_or_else(|| ConfigError(format!("{path} must be an object")))
}

fn require_exact_keys(
    object: &Map<String, Value>,
    path: &str,
    keys: &[&str],
) -> Result<(), ConfigError> {
    for key in keys {
        if !object.contains_key(*key) {
            return fail(format!("{path} is missing key \"{key}\""));
        }
    }
    // serde_json's default map is sorted, matching the reference's sorted scan.
    let mut present: Vec<&String> = object.keys().collect();
    present.sort();
    for key in present {
        if !keys.contains(&key.as_str()) {
            return fail(format!("{path} has unknown key \"{key}\""));
        }
    }
    Ok(())
}

fn require_number(object: &Map<String, Value>, path: &str, key: &str) -> Result<f64, ConfigError> {
    match object.get(key).and_then(Value::as_f64) {
        Some(value) if value.is_finite() => Ok(value),
        _ => fail(format!("{path}.{key} must be a finite number")),
    }
}

fn require_string<'a>(
    object: &'a Map<String, Value>,
    path: &str,
    key: &str,
) -> Result<&'a str, ConfigError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ConfigError(format!("{path}.{key} must be a string")))
}

fn require_array<'a>(
    object: &'a Map<String, Value>,
    path: &str,
    key: &str,
) -> Result<&'a Vec<Value>, ConfigError> {
    object
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| ConfigError(format!("{path}.{key} must be an array")))
}

fn require_literal<'a>(
    object: &'a Map<String, Value>,
    path: &str,
    key: &str,
    allowed: &[&str],
) -> Result<&'a str, ConfigError> {
    let value = require_string(object, path, key)?;
    if !allowed.contains(&value) {
        return fail(format!(
            "{path}.{key} must be one of {}",
            allowed.join(", ")
        ));
    }
    Ok(value)
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= JS_MAX_SAFE_INTEGER
}

fn require_integer_in_range(
    value: f64,
    path: &str,
    min: i64,
    max: i64,
) -> Result<i64, ConfigError> {
    if !is_safe_integer(value) || value < min as f64 || value > max as f64 {
        return fail(format!("{path} must be an integer in [{min}, {max}]"));
    }
    Ok(value as i64)
}

fn numeric_domain(key: &str) -> Option<NumericDomain> {
    NUMERIC_PARAM_DOMAINS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, domain)| *domain)
}

/// Mirrors `checkNumericParam`; returns the reference's problem text.
pub fn check_numeric_param(key: &str, value: f64) -> Option<String> {
    if !value.is_finite() {
        return Some(format!("{key} must be a finite number"));
    }
    match numeric_domain(key) {
        Some(NumericDomain::Period) => {
            if is_safe_integer(value) && value >= 1.0 {
                None
            } else {
                Some(format!("{key} must be an integer >= 1"))
            }
        }
        Some(NumericDomain::Level) => {
            if (0.0..=100.0).contains(&value) {
                None
            } else {
                Some(format!("{key} must be in [0, 100]"))
            }
        }
        Some(NumericDomain::Positive) => {
            if value > 0.0 {
                None
            } else {
                Some(format!("{key} must be > 0"))
            }
        }
        Some(NumericDomain::Percent) => {
            if (0.0..=100.0).contains(&value) {
                None
            } else {
                Some(format!("{key} must be in [0, 100]"))
            }
        }
        Some(NumericDomain::SizePercent) => {
            if value > 0.0 && value <= 100.0 {
                None
            } else {
                Some(format!("{key} must be in (0, 100]"))
            }
        }
        None => Some(format!("{key} is not a numeric strategy parameter")),
    }
}

// ---------- strategy preset ----------

fn parse_params_strategy(value: &Value, path: &str) -> Result<Value, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &STRATEGY_KEYS)?;

    // Resolution D2: params only. Blocks and AI DSL are later phases; code
    // mode is permanently excluded from discovery.
    let mode = require_string(object, path, "mode")?;
    if mode != "params" {
        return fail(format!(
            "{path}.mode must be \"params\" (discovery v1 enumerates params-mode candidates only)"
        ));
    }

    for (key, _) in NUMERIC_PARAM_DOMAINS {
        let parsed = require_number(object, path, key)?;
        if let Some(problem) = check_numeric_param(key, parsed) {
            return fail(format!("{path}.{problem}"));
        }
    }

    require_literal(object, path, "entrySig", &DISCOVERY_SUPPORTED_SIGNAL_IDS)?;
    require_literal(object, path, "exitSig", &DISCOVERY_SUPPORTED_SIGNAL_IDS)?;
    require_literal(object, path, "fillMode", &FILL_MODES)?;
    require_literal(object, path, "direction", &DIRECTIONS)?;

    // Dormant in params mode but part of `strategy-v2` identity: present and
    // well-typed, contents never interpreted.
    require_array(object, path, "entryRules")?;
    require_array(object, path, "exitRules")?;
    require_string(object, path, "entryCode")?;
    require_string(object, path, "exitCode")?;

    Ok(value.clone())
}

/// AGENT-API-4: the discovery parser's own params-strategy rules, standalone,
/// so an agent's strategy is admitted by the engine that will run it.
pub fn validate_params_strategy(value: &Value) -> Result<(), ConfigError> {
    parse_params_strategy(value, "strategy").map(|_| ())
}

/// AGENT-API-8: the same rules as a JSON Schema, built from the same tables,
/// so the documented strategy cannot drift from the admitted one.
pub fn params_strategy_schema() -> Value {
    let mut properties = Map::new();
    for key in STRATEGY_KEYS {
        properties.insert(key.to_owned(), params_field_schema(key));
    }
    serde_json::json!({
        "type": "object",
        "description": "A params strategy: exactly these 25 fields. Fields its two signals do not use must still be present and valid. With `direction` `both`, `entrySig` opens or turns to a long position and `exitSig` to a short one.",
        "properties": properties,
        "required": STRATEGY_KEYS,
        "additionalProperties": false,
    })
}

fn params_field_schema(key: &str) -> Value {
    use serde_json::json;
    let signals = || {
        let meanings: Vec<String> = SIGNAL_MEANINGS
            .iter()
            .map(|(id, meaning)| format!("{id}: {meaning}"))
            .collect();
        meanings.join("; ")
    };
    let mut schema = match numeric_domain(key) {
        Some(NumericDomain::Period) => {
            json!({ "type": "integer", "minimum": 1, "maximum": JS_MAX_SAFE_INTEGER as i64 })
        }
        Some(NumericDomain::Level | NumericDomain::Percent) => {
            json!({ "type": "number", "minimum": 0, "maximum": 100 })
        }
        Some(NumericDomain::Positive) => json!({ "type": "number", "exclusiveMinimum": 0 }),
        Some(NumericDomain::SizePercent) => {
            json!({ "type": "number", "exclusiveMinimum": 0, "maximum": 100 })
        }
        None => match key {
            "mode" => json!({ "const": "params" }),
            "entrySig" | "exitSig" => json!({ "enum": DISCOVERY_SUPPORTED_SIGNAL_IDS }),
            "fillMode" => json!({ "enum": FILL_MODES }),
            "direction" => json!({ "enum": DIRECTIONS }),
            "entryRules" | "exitRules" => json!({ "type": "array" }),
            _ => json!({ "type": "string" }),
        },
    };
    let description = match key {
        "entrySig" => Some(signals()),
        "exitSig" => Some("The same signals as `entrySig`.".to_owned()),
        "entryRules" | "exitRules" => Some("Unused in params mode: [].".to_owned()),
        "entryCode" | "exitCode" => Some("Unused in params mode: \"\".".to_owned()),
        "slPct" => Some("Stop loss, percent from the entry price; 0 is off.".to_owned()),
        "tpPct" => Some("Take profit, percent from the entry price; 0 is off.".to_owned()),
        "feePct" => Some("Fee per side in percent: 0.05 is 0.05%.".to_owned()),
        "slipPct" => Some("Slippage per side in percent.".to_owned()),
        "sizePct" => Some("Percent of equity in each position.".to_owned()),
        "fillMode" => Some(
            "nextOpen: a signal is filled at the next bar's open. close: at the signal bar's own close, the price that produced it, which is optimistic."
                .to_owned(),
        ),
        _ => None,
    };
    if let Some(description) = description {
        schema["description"] = Value::String(description);
    }
    schema
}

/// AGENT-API-4: the fixed DSL candidate envelope rules, standalone.
pub fn validate_dsl_strategy(value: &Value) -> Result<(), ConfigError> {
    parse_dsl_strategy(value, "strategy").map(|_| ())
}

/// P11 fixed DSL candidate envelope. Risk, costs, sizing, and execution stay
/// outside the expression tree so they cannot be proposed as DSL parameters
/// or discovery axes.
fn parse_dsl_strategy(value: &Value, path: &str) -> Result<Value, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &DSL_STRATEGY_KEYS)?;
    if require_string(object, path, "mode")? != "dsl" {
        return fail(format!("{path}.mode must be \"dsl\""));
    }
    let dsl = object.get("dsl").unwrap_or(&Value::Null);
    let report = validate_strategy_dsl(dsl);
    if !report.ok {
        return fail(format!(
            "{path}.dsl is invalid: {}",
            report
                .errors
                .first()
                .map(String::as_str)
                .unwrap_or("unknown error")
        ));
    }
    for key in ["slPct", "tpPct", "feePct", "slipPct", "sizePct"] {
        let parsed = require_number(object, path, key)?;
        if let Some(problem) = check_numeric_param(key, parsed) {
            return fail(format!("{path}.{problem}"));
        }
    }
    require_literal(object, path, "fillMode", &FILL_MODES)?;
    require_literal(object, path, "direction", &DIRECTIONS)?;
    Ok(value.clone())
}

// ---------- axes ----------

fn parse_axis(value: &Value, path: &str, enumeration: &str) -> Result<DiscoveryAxis, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &["key", "min", "max", "step"])?;
    let key = require_literal(object, path, "key", &discovery_axis_keys())?;
    let key = AxisKey::parse(key).expect("axis key was whitelisted above");
    let min = require_number(object, path, "min")?;
    let max = require_number(object, path, "max")?;
    let step = require_number(object, path, "step")?;
    if step <= 0.0 {
        return fail(format!("{path}.step must be > 0"));
    }
    if max < min {
        return fail(format!("{path}.max must be >= min"));
    }
    if numeric_domain(key.as_str()) == Some(NumericDomain::Period) {
        for (name, bound) in [("min", min), ("max", max), ("step", step)] {
            if !is_safe_integer(bound) {
                let key = key.as_str();
                return fail(format!(
                    "{path}.{name} must be an integer for the integer axis \"{key}\""
                ));
            }
        }
    }
    // A longer number is not one of the decimals v3 enumerates, so the grid
    // could start below `min` or miss it altogether.
    if enumeration == DISCOVERY_ENUMERATION_VERSION_V3 {
        for (name, bound) in [("min", min), ("max", max), ("step", step)] {
            if decimal15(bound) != bound {
                return fail(format!(
                    "{path}.{name} must have at most 15 significant digits under {DISCOVERY_ENUMERATION_VERSION_V3}"
                ));
            }
        }
    }
    Ok(DiscoveryAxis {
        key,
        min,
        max,
        step,
    })
}

/// The nearest decimal of at most 15 significant digits, half away from zero,
/// read back as a binary64: `1.9000000000000001` becomes `1.9`. An integer is
/// already exact and is never changed.
///
/// The TypeScript reference is `Number(value.toPrecision(15))`. Rust's own
/// `{:.14e}` rounds an exact tie to even instead, so the digits are taken from
/// the exact expansion (at most 767 significant digits) and rounded here.
pub fn decimal15(value: f64) -> f64 {
    if !value.is_finite() || value.fract() == 0.0 {
        return value;
    }
    let exact = format!("{:.766e}", value.abs());
    let (mantissa, exponent) = exact.split_once('e').expect("exponent form");
    let digits = mantissa.replace('.', "");
    let mut significand: u64 = digits[..15].parse().expect("15 digits fit a u64");
    if digits.as_bytes()[15] >= b'5' {
        significand += 1;
    }
    let exponent: i32 = exponent.parse().expect("exponent is an integer");
    format!("{significand}e{}", exponent - 14)
        .parse::<f64>()
        .expect("a decimal literal")
        .copysign(value)
}

/// The values an axis produces under a run's pinned enumeration version. v3
/// takes `decimal15` of each value BEFORE the `<= max` check, so a fractional
/// sweep produces the decimals the user meant, including a `max` on the grid.
pub fn axis_grid(axis: &DiscoveryAxis, enumeration: &str) -> Result<Vec<f64>, ConfigError> {
    if enumeration == DISCOVERY_ENUMERATION_VERSION_V3 {
        collect_axis_values(axis, decimal15)
    } else {
        axis_values(axis)
    }
}

/// Inclusive `min + i*step` values, as `discovery-enumeration-v1` and `-v2`
/// define them. Multiplication, never accumulation: the TypeScript reference
/// locks the exact binary drift this produces.
pub fn axis_values(axis: &DiscoveryAxis) -> Result<Vec<f64>, ConfigError> {
    collect_axis_values(axis, |value| value)
}

fn collect_axis_values(
    axis: &DiscoveryAxis,
    round: fn(f64) -> f64,
) -> Result<Vec<f64>, ConfigError> {
    let mut values = Vec::new();
    let mut i = 0u32;
    loop {
        let value = round(axis.min + f64::from(i) * axis.step);
        // Negated comparison is deliberate and mirrors the TypeScript
        // reference: a NaN `value` must TERMINATE the loop. `value > axis.max`
        // is false for NaN and would spin forever.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(value <= axis.max) {
            break;
        }
        if values.len() >= DISCOVERY_MAX_AXIS_VALUES {
            return fail(format!(
                "axis \"{}\" produces more than {DISCOVERY_MAX_AXIS_VALUES} values",
                axis.key.as_str()
            ));
        }
        values.push(value);
        i += 1;
    }
    if values.is_empty() {
        return fail(format!("axis \"{}\" produces no values", axis.key.as_str()));
    }
    Ok(values)
}

fn is_valid_base_id(id: &str) -> bool {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
    })
}

fn parse_base(
    value: &Value,
    path: &str,
    envelope_version: &str,
    enumeration: &str,
) -> Result<DiscoveryBase, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &["id", "presetVersion", "strategy", "axes"])?;
    let id = require_string(object, path, "id")?;
    if !is_valid_base_id(id) {
        return fail(format!("{path}.id must match {BASE_ID_PATTERN}"));
    }
    let preset_version = require_string(object, path, "presetVersion")?;
    let raw_strategy = object.get("strategy").unwrap_or(&Value::Null);
    let strategy_path = format!("{path}.strategy");
    let mode = require_object(raw_strategy, &strategy_path)?
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| ConfigError(format!("{strategy_path}.mode must be a string")))?;
    let (strategy, expected_preset) = if envelope_version == DISCOVERY_CONFIG_VERSION {
        (
            parse_params_strategy(raw_strategy, &strategy_path)?,
            DISCOVERY_PRESET_VERSION,
        )
    } else {
        match mode {
            "params" => (
                parse_params_strategy(raw_strategy, &strategy_path)?,
                DISCOVERY_PRESET_VERSION,
            ),
            "dsl" => (
                parse_dsl_strategy(raw_strategy, &strategy_path)?,
                DISCOVERY_DSL_PRESET_VERSION,
            ),
            other => {
                return fail(format!(
                    "{strategy_path}.mode must be one of params, dsl (received {other})"
                ))
            }
        }
    };
    if preset_version != expected_preset {
        return fail(format!(
            "{path}.presetVersion must be \"{expected_preset}\""
        ));
    }

    let raw_axes = require_array(object, path, "axes")?;
    let mut axes: Vec<DiscoveryAxis> = Vec::new();
    for (index, raw_axis) in raw_axes.iter().enumerate() {
        let axis_path = format!("{path}.axes[{index}]");
        let axis = parse_axis(raw_axis, &axis_path, enumeration)?;
        if axes.iter().any(|seen| seen.key == axis.key) {
            return fail(format!(
                "{axis_path} repeats axis key \"{}\"",
                axis.key.as_str()
            ));
        }
        for generated in axis_grid(&axis, enumeration)? {
            if let Some(problem) = check_numeric_param(axis.key.as_str(), generated) {
                return fail(format!("{axis_path} generates an invalid value: {problem}"));
            }
        }
        axes.push(axis);
    }
    if mode == "dsl" && !axes.is_empty() {
        return fail(format!(
            "{path}.axes must be empty for a fixed DSL candidate"
        ));
    }

    Ok(DiscoveryBase {
        id: id.to_string(),
        preset_version: expected_preset.to_string(),
        strategy,
        axes,
    })
}

// ---------- gate / score configs ----------

fn parse_gate_config(value: &Value, path: &str) -> Result<GateConfig, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &GATE_KEYS)?;
    let overrides = GateConfigOverrides {
        min_trades: Some(require_number(object, path, "minTrades")?),
        min_avg_trade_return: Some(require_number(object, path, "minAvgTradeReturn")?),
        rolling_window_bars: Some(require_number(object, path, "rollingWindowBars")?),
        min_rolling_positive_ratio: Some(require_number(object, path, "minRollingPositiveRatio")?),
        max_drawdown: Some(require_number(object, path, "maxDrawdown")?),
        max_monthly_contribution: Some(require_number(object, path, "maxMonthlyContribution")?),
        max_single_trade_contribution: Some(require_number(
            object,
            path,
            "maxSingleTradeContribution",
        )?),
        min_random_entry_percentile: Some(require_number(
            object,
            path,
            "minRandomEntryPercentile",
        )?),
    };
    // The Gate module owns these messages; reuse it so admission and judgment
    // can never disagree about what a legal threshold is.
    resolve_gate_config(Some(&overrides)).map_err(|error| ConfigError(error.0))
}

fn parse_score_config(value: &Value, path: &str) -> Result<ScoreConfig, ConfigError> {
    let object = require_object(value, path)?;
    require_exact_keys(object, path, &["caps", "weights"])?;
    let caps_path = format!("{path}.caps");
    let caps_object = require_object(object.get("caps").unwrap_or(&Value::Null), &caps_path)?;
    require_exact_keys(caps_object, &caps_path, &SCORE_CAP_KEYS)?;
    let weights_path = format!("{path}.weights");
    let weights_object =
        require_object(object.get("weights").unwrap_or(&Value::Null), &weights_path)?;
    require_exact_keys(weights_object, &weights_path, &SCORE_WEIGHT_KEYS)?;

    let mut cap_values = [0.0f64; 8];
    for (index, key) in SCORE_CAP_KEYS.iter().enumerate() {
        let parsed = require_number(caps_object, &caps_path, key)?;
        if parsed <= 0.0 {
            return fail(format!("cap {key} must be finite and > 0"));
        }
        cap_values[index] = parsed;
    }
    let caps = ScoreCaps {
        cagr: cap_values[0],
        sortino: cap_values[1],
        calmar: cap_values[2],
        profit_factor: cap_values[3],
        consistency_sigma_scale: cap_values[4],
        complexity_units: cap_values[5],
        turnover: cap_values[6],
        data_mining_log10: cap_values[7],
    };
    if caps.profit_factor <= 1.0 {
        return fail("cap profitFactor must be > 1 (1 is the break-even floor)".into());
    }

    let mut weight_values = [0.0f64; 9];
    for (index, key) in SCORE_WEIGHT_KEYS.iter().enumerate() {
        let parsed = require_number(weights_object, &weights_path, key)?;
        if parsed < 0.0 {
            return fail(format!("weight {key} must be finite and >= 0"));
        }
        weight_values[index] = parsed;
    }
    let weights = ScoreWeights {
        cagr: weight_values[0],
        sortino: weight_values[1],
        calmar: weight_values[2],
        regime: weight_values[3],
        profit_factor: weight_values[4],
        consistency: weight_values[5],
        complexity: weight_values[6],
        turnover: weight_values[7],
        data_mining: weight_values[8],
    };
    if weights.regime != 0.0 {
        return fail(
            "regime weight must stay 0 until REGIME-001 implements the regime classifier".into(),
        );
    }

    Ok(ScoreConfig { caps, weights })
}

// ---------- concurrency ----------

/// Resolution D4: default `max(1, logicalCores - 1)`; an override must fit
/// `1..=logicalCores`. Concurrency affects performance only.
pub fn resolve_concurrency(requested: Option<f64>, logical_cores: f64) -> Result<i64, ConfigError> {
    if !is_safe_integer(logical_cores) || logical_cores < 1.0 {
        return fail("logicalCores must be an integer >= 1".into());
    }
    let cores = logical_cores as i64;
    match requested {
        None => Ok(std::cmp::max(1, cores - 1)),
        Some(value) => {
            if !is_safe_integer(value) || value < 1.0 || value > logical_cores {
                return fail(format!("maxConcurrency must be an integer in [1, {cores}]"));
            }
            Ok(value as i64)
        }
    }
}

// ---------- envelope ----------

/// Parse and resolve a discovery envelope. v1 remains params-only, v2 adds
/// fixed DSL candidates, and v3 declares Train-only walk-forward folds.
pub fn parse_discovery_config(
    value: &Value,
    logical_cores: f64,
) -> Result<ResolvedDiscoveryConfig, ConfigError> {
    let path = "discoveryConfig";
    let object = require_object(value, path)?;
    let v3 =
        object.get("envelopeVersion").and_then(Value::as_str) == Some(DISCOVERY_CONFIG_VERSION_V3);
    require_exact_keys(
        object,
        path,
        if v3 {
            &ENVELOPE_KEYS_V3
        } else {
            &ENVELOPE_KEYS
        },
    )?;

    let envelope_version = require_string(object, path, "envelopeVersion")?;
    if envelope_version != DISCOVERY_CONFIG_VERSION
        && envelope_version != DISCOVERY_CONFIG_VERSION_V2
        && envelope_version != DISCOVERY_CONFIG_VERSION_V3
    {
        return fail(format!(
            "{path}.envelopeVersion must be one of {DISCOVERY_CONFIG_VERSION}, {DISCOVERY_CONFIG_VERSION_V2}, {DISCOVERY_CONFIG_VERSION_V3}"
        ));
    }

    let mut contracts = discovery_contract_versions_for(envelope_version);
    let contracts_path = format!("{path}.contracts");
    let contracts_object = require_object(
        object.get("contracts").unwrap_or(&Value::Null),
        &contracts_path,
    )?;
    let entries = contract_entries(&contracts);
    let contract_keys: Vec<&str> = entries.iter().map(|(key, _)| *key).collect();
    require_exact_keys(contracts_object, &contracts_path, &contract_keys)?;
    // DSL-WARMUP-NOT-001: `strategyDsl` pins either DSL version; every DSL base
    // must carry the pinned version (checked below, after the bases).
    let mut dsl_pin: Option<String> = None;
    let mut enumeration = contracts.enumeration.clone();
    for (key, expected) in &entries {
        let recorded = require_string(contracts_object, &contracts_path, key)?;
        if *key == "strategyDsl" {
            if !STRATEGY_DSL_VERSIONS.contains(&recorded) {
                return fail(format!(
                    "{contracts_path}.strategyDsl must be one of {} (recorded \"{recorded}\")",
                    STRATEGY_DSL_VERSIONS.join(", ")
                ));
            }
            dsl_pin = Some(recorded.to_owned());
            continue;
        }
        // NUMERIC-SWEEP-001: the envelope's own version or v3.
        if *key == "enumeration" {
            let allowed = [*expected, DISCOVERY_ENUMERATION_VERSION_V3];
            if !allowed.contains(&recorded) {
                return fail(format!(
                    "{contracts_path}.enumeration must be one of {} (recorded \"{recorded}\")",
                    allowed.join(", ")
                ));
            }
            enumeration = recorded.to_owned();
            continue;
        }
        // Gate v2: either version here, and the pair is checked after the loop.
        if *key == "gate" || *key == "randomEntry" {
            let allowed = JUDGES.each_ref().map(|judge| match *key {
                "gate" => judge.gate,
                _ => judge.random_entry,
            });
            if !allowed.contains(&recorded) {
                return fail(format!(
                    "{contracts_path}.{key} must be one of {} (recorded \"{recorded}\")",
                    allowed.join(", ")
                ));
            }
            continue;
        }
        if recorded != *expected {
            return fail(format!(
                "{contracts_path}.{key} must be \"{expected}\" (recorded \"{recorded}\")"
            ));
        }
    }
    if dsl_pin.is_some() {
        contracts.strategy_dsl = dsl_pin.clone();
    }
    contracts.enumeration = enumeration;
    let gate = require_string(contracts_object, &contracts_path, "gate")?;
    let random_entry = require_string(contracts_object, &contracts_path, "randomEntry")?;
    let judge = JUDGES
        .iter()
        .find(|judge| judge.gate == gate)
        .expect("the loop above checked the Gate version");
    if random_entry != judge.random_entry {
        return fail(format!(
            "{contracts_path}.gate \"{gate}\" needs contracts.randomEntry \"{}\" (recorded \"{random_entry}\")",
            judge.random_entry
        ));
    }
    contracts.gate = judge.gate.into();
    contracts.random_entry = judge.random_entry.into();

    let dataset_path = format!("{path}.dataset");
    let dataset_object =
        require_object(object.get("dataset").unwrap_or(&Value::Null), &dataset_path)?;
    require_exact_keys(dataset_object, &dataset_path, &["id", "contentHash"])?;
    let dataset_id = require_integer_in_range(
        require_number(dataset_object, &dataset_path, "id")?,
        &format!("{dataset_path}.id"),
        1,
        JS_MAX_SAFE_INTEGER as i64,
    )?;
    let content_hash = require_string(dataset_object, &dataset_path, "contentHash")?;
    if !super::seed::is_durable_identity(content_hash, DATASET_HASH_VERSION) {
        return fail(format!(
            "{dataset_path}.contentHash must be a durable {DATASET_HASH_VERSION} identity"
        ));
    }

    let raw_bases = require_array(object, path, "bases")?;
    if raw_bases.is_empty() {
        return fail(format!(
            "{path}.bases must contain at least one base preset"
        ));
    }
    let mut bases: Vec<DiscoveryBase> = Vec::new();
    for (index, raw_base) in raw_bases.iter().enumerate() {
        let base_path = format!("{path}.bases[{index}]");
        let base = parse_base(
            raw_base,
            &base_path,
            envelope_version,
            &contracts.enumeration,
        )?;
        if raw_base["strategy"]["mode"] == "dsl" {
            let version = raw_base["strategy"]["dsl"]["version"].as_str();
            if version != dsl_pin.as_deref() {
                return fail(format!(
                    "{base_path}.strategy.dsl.version must equal {path}.contracts.strategyDsl (\"{}\")",
                    dsl_pin.as_deref().unwrap_or("")
                ));
            }
        }
        if bases.iter().any(|seen| seen.id == base.id) {
            return fail(format!("{base_path} repeats base id \"{}\"", base.id));
        }
        bases.push(base);
    }

    let embargo_path = format!("{path}.embargo");
    let embargo_object =
        require_object(object.get("embargo").unwrap_or(&Value::Null), &embargo_path)?;
    require_exact_keys(embargo_object, &embargo_path, &["holdingAllowanceBars"])?;
    let holding_allowance_bars = require_integer_in_range(
        require_number(embargo_object, &embargo_path, "holdingAllowanceBars")?,
        &format!("{embargo_path}.holdingAllowanceBars"),
        0,
        JS_MAX_SAFE_INTEGER as i64,
    )?;

    let execution_path = format!("{path}.execution");
    let execution_object = require_object(
        object.get("execution").unwrap_or(&Value::Null),
        &execution_path,
    )?;
    require_exact_keys(execution_object, &execution_path, &["startEquity"])?;
    let start_equity = require_number(execution_object, &execution_path, "startEquity")?;
    if start_equity <= 0.0 {
        return fail(format!("{execution_path}.startEquity must be > 0"));
    }

    let costs_path = format!("{path}.benchmarkCosts");
    let costs_object = require_object(
        object.get("benchmarkCosts").unwrap_or(&Value::Null),
        &costs_path,
    )?;
    require_exact_keys(costs_object, &costs_path, &["feePct", "slipPct"])?;
    let benchmark_costs = BenchmarkCostsInput {
        fee_pct: require_number(costs_object, &costs_path, "feePct")?,
        slip_pct: require_number(costs_object, &costs_path, "slipPct")?,
    };
    for (key, value) in [
        ("feePct", benchmark_costs.fee_pct),
        ("slipPct", benchmark_costs.slip_pct),
    ] {
        if let Some(problem) = check_numeric_param(key, value) {
            return fail(format!("{costs_path}.{problem}"));
        }
    }
    for (index, base) in bases.iter().enumerate() {
        let fee = base.strategy["feePct"].as_f64().unwrap_or(f64::NAN);
        let slip = base.strategy["slipPct"].as_f64().unwrap_or(f64::NAN);
        if fee != benchmark_costs.fee_pct || slip != benchmark_costs.slip_pct {
            return fail(format!(
                "{path}.benchmarkCosts must match bases[{index}] costs (feePct {fee}, slipPct {slip})"
            ));
        }
    }

    let random_entry_path = format!("{path}.randomEntry");
    let random_entry_object = require_object(
        object.get("randomEntry").unwrap_or(&Value::Null),
        &random_entry_path,
    )?;
    require_exact_keys(random_entry_object, &random_entry_path, &["runs"])?;
    let runs = require_integer_in_range(
        require_number(random_entry_object, &random_entry_path, "runs")?,
        &format!("{random_entry_path}.runs"),
        1,
        MAX_RANDOM_ENTRY_RUNS,
    )?;

    let gate_config = parse_gate_config(
        object.get("gateConfig").unwrap_or(&Value::Null),
        &format!("{path}.gateConfig"),
    )?;
    let score_config = parse_score_config(
        object.get("scoreConfig").unwrap_or(&Value::Null),
        &format!("{path}.scoreConfig"),
    )?;

    let root_seed = require_integer_in_range(
        require_number(object, path, "rootSeed")?,
        &format!("{path}.rootSeed"),
        0,
        MAX_U32,
    )? as u32;

    let caps_path = format!("{path}.caps");
    let caps_object = require_object(object.get("caps").unwrap_or(&Value::Null), &caps_path)?;
    require_exact_keys(caps_object, &caps_path, &["candidates"])?;
    let candidates = require_integer_in_range(
        require_number(caps_object, &caps_path, "candidates")?,
        &format!("{caps_path}.candidates"),
        1,
        DISCOVERY_HARD_CANDIDATE_CAP,
    )?;

    let requested_concurrency = match object.get("maxConcurrency") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => match number.as_f64() {
            Some(value) if value.is_finite() => Some(value),
            _ => {
                return fail(format!(
                    "{path}.maxConcurrency must be a finite number or null"
                ))
            }
        },
        _ => return fail(format!("{path}.maxConcurrency must be a number or null")),
    };
    let resolved = resolve_concurrency(requested_concurrency, logical_cores)?;

    let walk_forward = if v3 {
        let wf_path = format!("{path}.walkForward");
        let wf = require_object(object.get("walkForward").unwrap_or(&Value::Null), &wf_path)?;
        require_exact_keys(
            wf,
            &wf_path,
            &["minimumTrainBars", "foldValidationBars", "foldCount"],
        )?;
        let minimum_train_bars = require_integer_in_range(
            require_number(wf, &wf_path, "minimumTrainBars")?,
            &format!("{wf_path}.minimumTrainBars"),
            1,
            JS_MAX_SAFE_INTEGER as i64,
        )? as u64;
        let fold_validation_bars = require_integer_in_range(
            require_number(wf, &wf_path, "foldValidationBars")?,
            &format!("{wf_path}.foldValidationBars"),
            1,
            JS_MAX_SAFE_INTEGER as i64,
        )? as u64;
        let fold_count = require_integer_in_range(
            require_number(wf, &wf_path, "foldCount")?,
            &format!("{wf_path}.foldCount"),
            2,
            WALK_FORWARD_MAX_FOLDS as i64,
        )? as u64;
        Some(WalkForwardInput {
            minimum_train_bars,
            fold_validation_bars,
            fold_count,
        })
    } else {
        None
    };

    Ok(ResolvedDiscoveryConfig {
        envelope_version: envelope_version.to_string(),
        contracts,
        dataset: DatasetRef {
            id: dataset_id,
            content_hash: content_hash.to_string(),
        },
        bases,
        embargo: EmbargoInput {
            holding_allowance_bars,
        },
        execution: ExecutionInput { start_equity },
        benchmark_costs,
        random_entry: RandomEntryInput { runs },
        gate_config,
        score_config,
        root_seed,
        caps: CapsInput { candidates },
        concurrency: ResolvedConcurrency {
            requested: requested_concurrency,
            resolved,
            logical_cores: logical_cores as i64,
        },
        walk_forward,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_versions_come_from_the_owning_modules() {
        let versions = discovery_contract_versions();
        assert_eq!(versions.gate, "gate-v1");
        assert_eq!(versions.score, "score-v1");
        assert_eq!(versions.split, "validation-split-v1");
        assert_eq!(versions.enumeration, DISCOVERY_ENUMERATION_VERSION);
        assert_eq!(contract_entries(&versions).len(), 12);
        let new_run = new_run_contract_versions(DISCOVERY_CONFIG_VERSION);
        assert_eq!(new_run.gate, "gate-v2");
        assert_eq!(new_run.random_entry, "random-entry-v2");
    }

    /// NUMERIC-SWEEP-001. The expected decimal is written from integers, so
    /// this does not repeat the implementation's arithmetic. The TypeScript
    /// twin is in `services/discoveryConfig.test.ts`.
    #[test]
    fn v3_grids_are_the_exact_decimals_the_axis_describes() {
        let decimal =
            |units: u32, digits: u32| format!("{units}e-{digits}").parse::<f64>().unwrap();
        let mut lost_maximum = 0;
        for digits in 1..=3u32 {
            for min in 0..60u32 {
                for step in 1..40u32 {
                    for last in [1u32, 4, 9, 19] {
                        let axis = DiscoveryAxis {
                            key: AxisKey::parse("slPct").unwrap(),
                            min: decimal(min, digits),
                            max: decimal(min + last * step, digits),
                            step: decimal(step, digits),
                        };
                        let expected: Vec<f64> = (0..=last)
                            .map(|i| decimal(min + i * step, digits))
                            .collect();
                        let grid = axis_grid(&axis, DISCOVERY_ENUMERATION_VERSION_V3).unwrap();
                        assert_eq!(grid, expected, "{axis:?}");
                        let legacy = axis_values(&axis).unwrap();
                        for version in [
                            DISCOVERY_ENUMERATION_VERSION,
                            DISCOVERY_ENUMERATION_VERSION_V2,
                        ] {
                            assert_eq!(axis_grid(&axis, version).unwrap(), legacy);
                        }
                        lost_maximum += usize::from(legacy.len() < grid.len());
                    }
                }
            }
        }
        assert!(lost_maximum > 1000, "{lost_maximum}");
    }

    #[test]
    fn decimal15_rounds_ties_away_from_zero_and_keeps_integers() {
        assert_eq!(decimal15(1.9000000000000001), 1.9);
        assert_eq!(decimal15(100_000_000_000_000.5), 100_000_000_000_001.0);
        assert_eq!(decimal15(-100_000_000_000_000.5), -100_000_000_000_001.0);
        assert_eq!(decimal15(9_007_199_254_740_991.0), 9_007_199_254_740_991.0);
        // A carry through all fifteen digits, and the extremes of the range.
        assert_eq!(decimal15(0.999_999_999_999_999_9), 1.0);
        assert_eq!(decimal15(5e-324), 5e-324);
        assert!(decimal15(f64::NAN).is_nan());
        assert_eq!(decimal15(f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn concurrency_defaults_and_bounds_match_the_reference() {
        assert_eq!(resolve_concurrency(None, 1.0).unwrap(), 1);
        assert_eq!(resolve_concurrency(None, 16.0).unwrap(), 15);
        assert_eq!(resolve_concurrency(Some(4.0), 4.0).unwrap(), 4);
        assert!(resolve_concurrency(Some(5.0), 4.0).is_err());
        assert!(resolve_concurrency(None, 0.0).is_err());
    }

    #[test]
    fn base_id_pattern_accepts_only_lowercase_hyphenated_ids() {
        assert!(is_valid_base_id("ma-cross"));
        assert!(is_valid_base_id("grid1"));
        assert!(!is_valid_base_id(""));
        assert!(!is_valid_base_id("-lead"));
        assert!(!is_valid_base_id("MA-cross"));
        assert!(!is_valid_base_id("ma cross"));
    }

    fn dsl_config() -> Value {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/runner-config-v1.json"
        ))
        .unwrap();
        let mut config = fixture["configCases"][0]["input"].clone();
        config["envelopeVersion"] = Value::String(DISCOVERY_CONFIG_VERSION_V2.into());
        config["contracts"]["enumeration"] = Value::String(DISCOVERY_ENUMERATION_VERSION_V2.into());
        config["contracts"]["strategyDsl"] = Value::String(STRATEGY_DSL_VERSION.into());
        config["bases"] = serde_json::json!([{
            "id": "dsl-cross",
            "presetVersion": DISCOVERY_DSL_PRESET_VERSION,
            "strategy": {
                "mode": "dsl",
                "dsl": {
                    "version": STRATEGY_DSL_VERSION,
                    "name": "Fixed SMA cross",
                    "params": {"fast": 2, "slow": 3},
                    "entry": {"op": "CROSS_UP", "args": [
                        {"ind": "SMA", "src": "CLOSE", "len": "$fast"},
                        {"ind": "SMA", "src": "CLOSE", "len": "$slow"}
                    ]},
                    "exit": {"op": "CROSS_DOWN", "args": [
                        {"ind": "SMA", "src": "CLOSE", "len": "$fast"},
                        {"ind": "SMA", "src": "CLOSE", "len": "$slow"}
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
        config
    }

    #[test]
    fn v2_admits_valid_fixed_dsl_and_rejects_invalid_before_enumeration() {
        let config = dsl_config();
        let resolved = parse_discovery_config(&config, 8.0).unwrap();
        assert_eq!(resolved.envelope_version, DISCOVERY_CONFIG_VERSION_V2);
        assert_eq!(
            resolved.contracts.strategy_dsl.as_deref(),
            Some(STRATEGY_DSL_VERSION)
        );

        let mut invalid = config.clone();
        invalid["bases"][0]["strategy"]["dsl"]["entry"] =
            serde_json::json!({"op": "EXEC", "args": []});
        let error = parse_discovery_config(&invalid, 8.0).unwrap_err();
        assert!(error.to_string().contains("dsl is invalid"));

        let mut swept = config;
        swept["bases"][0]["axes"] = serde_json::json!([{"key":"slPct","min":1,"max":2,"step":1}]);
        let error = parse_discovery_config(&swept, 8.0).unwrap_err();
        assert!(error.to_string().contains("axes must be empty"));
    }

    #[test]
    fn the_dsl_pin_names_either_version_and_every_dsl_base_must_match_it() {
        // DSL-WARMUP-NOT-001: v1 configs stay byte-for-byte valid; a v2
        // document needs a v2 pin, and the pin never disagrees with a base.
        use super::super::dsl::STRATEGY_DSL_VERSION_V2;
        let v1 = dsl_config();
        let mut v2 = v1.clone();
        v2["contracts"]["strategyDsl"] = serde_json::json!(STRATEGY_DSL_VERSION_V2);
        v2["bases"][0]["strategy"]["dsl"]["version"] = serde_json::json!(STRATEGY_DSL_VERSION_V2);
        let resolved = parse_discovery_config(&v2, 8.0).unwrap();
        assert_eq!(
            resolved.contracts.strategy_dsl.as_deref(),
            Some(STRATEGY_DSL_VERSION_V2)
        );
        assert_eq!(
            parse_discovery_config(&v1, 8.0)
                .unwrap()
                .contracts
                .strategy_dsl
                .as_deref(),
            Some(STRATEGY_DSL_VERSION)
        );

        let mut document_ahead = v1.clone();
        document_ahead["bases"][0]["strategy"]["dsl"]["version"] =
            serde_json::json!(STRATEGY_DSL_VERSION_V2);
        let mut pin_ahead = v1.clone();
        pin_ahead["contracts"]["strategyDsl"] = serde_json::json!(STRATEGY_DSL_VERSION_V2);
        for mismatched in [document_ahead, pin_ahead] {
            let error = parse_discovery_config(&mismatched, 8.0).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("must equal discoveryConfig.contracts.strategyDsl"),
                "{error}"
            );
        }
        let mut unknown = v2;
        unknown["contracts"]["strategyDsl"] = serde_json::json!("strategy-dsl-v3");
        let error = parse_discovery_config(&unknown, 8.0).unwrap_err();
        assert!(
            error.to_string().contains("strategyDsl must be one of"),
            "{error}"
        );
    }

    #[test]
    fn v3_pins_walk_forward_and_preserves_v2_shape() {
        let mut config = dsl_config();
        config["envelopeVersion"] = serde_json::json!(DISCOVERY_CONFIG_VERSION_V3);
        config["contracts"]["walkForward"] = serde_json::json!(WALK_FORWARD_VERSION);
        config["contracts"]["walkForwardEvidence"] =
            serde_json::json!(WALK_FORWARD_EVIDENCE_VERSION);
        config["walkForward"] = serde_json::json!({
            "minimumTrainBars": 20, "foldValidationBars": 8, "foldCount": 3
        });
        let parsed = parse_discovery_config(&config, 8.0).unwrap();
        assert_eq!(parsed.walk_forward.unwrap().fold_count, 3);
        assert_eq!(
            parsed.contracts.walk_forward.as_deref(),
            Some(WALK_FORWARD_VERSION)
        );
        config["walkForward"]["foldCount"] = serde_json::json!(1);
        assert!(parse_discovery_config(&config, 8.0)
            .unwrap_err()
            .0
            .contains("foldCount"));
        config["walkForward"]["foldCount"] = serde_json::json!(3);
        config["contracts"]["walkForwardEvidence"] = serde_json::json!("walk-forward-evidence-v0");
        assert!(parse_discovery_config(&config, 8.0)
            .unwrap_err()
            .0
            .contains("walkForwardEvidence"));
    }
}

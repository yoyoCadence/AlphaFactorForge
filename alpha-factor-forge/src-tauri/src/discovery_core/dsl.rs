//! `strategy-dsl-v1` and `strategy-dsl-v2`: strict, data-only validation and
//! deterministic signal evaluation. This is the Rust half of
//! `src/core/strategy-dsl/*`.
//!
//! The two versions share every grammar, admission and lookback rule. They
//! differ only in what a comparison on a non-finite value means
//! (DSL-WARMUP-NOT-001, docs/plans/dsl-warmup-not-v1.md): v1 calls it false,
//! so `NOT` turns warm-up into a signal; v2 calls it unknown and applies
//! Kleene three-valued logic, so only a known-true root fires. Both run
//! through ONE three-valued evaluator: with "unknown" spelled `false`, Kleene
//! logic reproduces v1 exactly, so the legacy path cannot drift.
//!
//! Only the single-series intersection of both indicator cores is executable.
//! Validation is mandatory before evaluation and the discovery config parser
//! calls it before a candidate can enter the runner.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use serde_json::{Map, Value};

use super::backtest::Signals;
use super::indicators::{atr, ema, highest, lowest, roc, rsi, sma, stddev, wma};
use super::types::Candle;

pub const STRATEGY_DSL_VERSION: &str = "strategy-dsl-v1";
/// DSL-WARMUP-NOT-001: v1's grammar with three-valued (Kleene) logic.
pub const STRATEGY_DSL_VERSION_V2: &str = "strategy-dsl-v2";
pub const STRATEGY_DSL_VERSIONS: [&str; 2] = [STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSION_V2];
pub const DSL_MAX_DEPTH: usize = 8;
pub const DSL_MAX_NODES: usize = 64;
pub const DSL_MIN_LOOKBACK: i64 = 2;
pub const DSL_MAX_LOOKBACK: i64 = 400;
pub const DSL_MAX_CONST_ABS: f64 = 1_000_000_000.0;

const ROOT_KEYS: [&str; 5] = ["version", "name", "params", "entry", "exit"];
const PARAM_KEYS: [&str; 4] = ["type", "min", "max", "default"];
const INDICATORS: [&str; 14] = [
    "EMA", "SMA", "WMA", "RSI", "ROC", "ATR", "STDDEV", "HIGHEST", "LOWEST", "CLOSE", "OPEN",
    "HIGH", "LOW", "HLC3",
];
const OPERATORS: [&str; 21] = [
    "ADD",
    "SUB",
    "MUL",
    "DIV",
    "ABS",
    "MIN",
    "MAX",
    "CLAMP",
    "GT",
    "LT",
    "GTE",
    "LTE",
    "CROSS_UP",
    "CROSS_DOWN",
    "AND",
    "OR",
    "NOT",
    "SHIFT",
    "RISING",
    "FALLING",
    "CONST",
];
const SOURCES: [&str; 6] = ["CLOSE", "OPEN", "HIGH", "LOW", "HLC3", "VOLUME"];
const SUSPICIOUS: [&str; 26] = [
    "eval",
    "function",
    "new function",
    "import",
    "require",
    "fetch",
    "xmlhttp",
    "process",
    "child_process",
    "fs.",
    "readfile",
    "writefile",
    "localstorage",
    "sessionstorage",
    "document",
    "window",
    "globalthis",
    "=>",
    "while",
    "for(",
    "constructor",
    "__proto__",
    "prototype",
    "settimeout",
    "setinterval",
    "`",
];

/// DSL-NAME-FALSEPOS-001: `name` is the payload's only free text; every other
/// string is a whitelisted enum or an identifier. Scanning it with the word
/// list above refused ordinary names ("rolling window", "process momentum"),
/// so `name` is scanned with code-shaped tokens only. Each contains a token of
/// SUSPICIOUS, so no name the old scan admitted is refused now (stored
/// documents are re-validated on resume, so admission must never tighten).
const NAME_SUSPICIOUS: [&str; 28] = [
    "eval(",
    "function(",
    "new function",
    "import(",
    "require(",
    "fetch(",
    "xmlhttp",
    "process.",
    "child_process",
    "fs.",
    "readfile",
    "writefile",
    "localstorage",
    "sessionstorage",
    "document.",
    "window.",
    "globalthis",
    "=>",
    "while(",
    "for(",
    ".constructor",
    "constructor(",
    "__proto__",
    ".prototype",
    "prototype.",
    "settimeout",
    "setinterval",
    "`",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DslValidationReport {
    pub ok: bool,
    pub errors: Vec<String>,
    pub node_count: usize,
    pub depth: usize,
    pub max_lookback_bars: i64,
    pub parameter_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DslError(pub String);

impl fmt::Display for DslError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for DslError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExpressionType {
    Number,
    Boolean,
}

impl ExpressionType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Boolean => "boolean",
        }
    }
}

#[derive(Clone, Copy)]
struct Analysis {
    kind: ExpressionType,
    lookback: i64,
}

struct Validator {
    errors: Vec<String>,
    params: BTreeMap<String, f64>,
    node_count: usize,
    depth: usize,
    max_lookback: i64,
}

fn object<'a>(
    value: &'a Value,
    path: &str,
    errors: &mut Vec<String>,
) -> Option<&'a Map<String, Value>> {
    match value.as_object() {
        Some(object) => Some(object),
        None => {
            errors.push(format!("{path}: node must be an object"));
            None
        }
    }
}

fn exact_fields(
    object: &Map<String, Value>,
    fields: &[&str],
    path: &str,
    errors: &mut Vec<String>,
) {
    for key in object.keys() {
        if !fields.contains(&key.as_str()) {
            errors.push(format!("{path}: unknown field \"{key}\""));
        }
    }
    for field in fields {
        if !object.contains_key(*field) {
            errors.push(format!("{path}: missing field \"{field}\""));
        }
    }
}

fn valid_param_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap_or_default();
    (first.is_ascii_alphabetic())
        && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

impl Validator {
    fn scalar(
        &mut self,
        value: Option<&Value>,
        path: &str,
        minimum_lookback: Option<i64>,
    ) -> Option<f64> {
        let resolved = match value {
            Some(Value::Number(value)) => value.as_f64(),
            Some(Value::String(reference)) if reference.starts_with('$') => {
                match self.params.get(&reference[1..]).copied() {
                    Some(value) => Some(value),
                    None => {
                        self.errors
                            .push(format!("{path}: unknown param {reference}"));
                        None
                    }
                }
            }
            Some(Value::String(_)) => {
                self.errors
                    .push(format!("{path}: string must be a $param ref"));
                None
            }
            _ => {
                self.errors
                    .push(format!("{path}: must be a number or $param ref"));
                None
            }
        };
        let value = resolved?;
        if !value.is_finite() {
            self.errors.push(format!("{path}: value must be finite"));
            return None;
        }
        if let Some(minimum) = minimum_lookback {
            if value.fract() != 0.0
                || value < minimum as f64
                || value > DSL_MAX_LOOKBACK as f64
            {
                self.errors.push(format!(
                    "{path}: lookback must be int in [{minimum}, {DSL_MAX_LOOKBACK}]"
                ));
                return None;
            }
        } else if value.abs() > DSL_MAX_CONST_ABS {
            self.errors.push(format!(
                "{path}: value must have |v| <= {}",
                DSL_MAX_CONST_ABS as i64
            ));
            return None;
        }
        Some(value)
    }

    fn require_type(
        &mut self,
        children: &[Option<Analysis>],
        expected: ExpressionType,
        path: &str,
    ) {
        for (index, child) in children.iter().enumerate() {
            if let Some(child) = child {
                if child.kind != expected {
                    self.errors.push(format!(
                        "{path}.args[{index}]: expected {}, received {}",
                        expected.as_str(),
                        child.kind.as_str()
                    ));
                }
            }
        }
    }

    fn walk(&mut self, node: &Value, depth: usize, path: &str) -> Option<Analysis> {
        self.node_count += 1;
        self.depth = self.depth.max(depth);
        if depth > DSL_MAX_DEPTH {
            self.errors
                .push(format!("{path}: exceeds max depth {DSL_MAX_DEPTH}"));
            return None;
        }
        if self.node_count > DSL_MAX_NODES {
            self.errors
                .push(format!("exceeds max node count {DSL_MAX_NODES}"));
            return None;
        }
        let object = object(node, path, &mut self.errors)?;
        let has_ind = object.contains_key("ind");
        let has_op = object.contains_key("op");
        if has_ind == has_op {
            self.errors.push(format!(
                "{path}: node must have exactly one of \"ind\" | \"op\""
            ));
            return None;
        }

        if has_ind {
            let indicator = object.get("ind").and_then(Value::as_str).unwrap_or("");
            if !INDICATORS.contains(&indicator) {
                self.errors.push(format!(
                    "{path}: indicator \"{indicator}\" not executable in {STRATEGY_DSL_VERSION} or {STRATEGY_DSL_VERSION_V2}"
                ));
                return None;
            }
            if ["CLOSE", "OPEN", "HIGH", "LOW", "HLC3"].contains(&indicator) {
                exact_fields(object, &["ind"], path, &mut self.errors);
                self.max_lookback = self.max_lookback.max(1);
                return Some(Analysis {
                    kind: ExpressionType::Number,
                    lookback: 1,
                });
            }
            if indicator == "ATR" {
                exact_fields(object, &["ind", "len"], path, &mut self.errors);
            } else {
                exact_fields(object, &["ind", "src", "len"], path, &mut self.errors);
                let source = object.get("src").and_then(Value::as_str).unwrap_or("");
                if !SOURCES.contains(&source) {
                    self.errors
                        .push(format!("{path}.src: unsupported price source \"{source}\""));
                }
            }
            let period = self
                .scalar(
                    object.get("len"),
                    &format!("{path}.len"),
                    Some(DSL_MIN_LOOKBACK),
                )
                .map(|value| value as i64)
                .unwrap_or(1);
            let lookback = period + i64::from(indicator == "RSI" || indicator == "ROC");
            self.max_lookback = self.max_lookback.max(lookback);
            return Some(Analysis {
                kind: ExpressionType::Number,
                lookback,
            });
        }

        let operator = object.get("op").and_then(Value::as_str).unwrap_or("");
        if !OPERATORS.contains(&operator) {
            self.errors
                .push(format!("{path}: operator \"{operator}\" not in whitelist"));
            return None;
        }
        if operator == "CONST" {
            exact_fields(object, &["op", "v"], path, &mut self.errors);
            self.scalar(object.get("v"), &format!("{path}.v"), None);
            self.max_lookback = self.max_lookback.max(1);
            return Some(Analysis {
                kind: ExpressionType::Number,
                lookback: 1,
            });
        }

        let temporal = ["SHIFT", "RISING", "FALLING"].contains(&operator);
        exact_fields(
            object,
            if temporal {
                &["op", "args", "n"]
            } else {
                &["op", "args"]
            },
            path,
            &mut self.errors,
        );
        let expected_arity = if ["ABS", "NOT"].contains(&operator) || temporal {
            1
        } else if operator == "CLAMP" {
            3
        } else {
            2
        };
        let args = match object.get("args").and_then(Value::as_array) {
            Some(args) if args.len() == expected_arity => args,
            _ => {
                self.errors.push(format!(
                    "{path}: operator \"{operator}\" requires exactly {expected_arity} args"
                ));
                return None;
            }
        };
        let children: Vec<Option<Analysis>> = args
            .iter()
            .enumerate()
            .map(|(index, child)| self.walk(child, depth + 1, &format!("{path}.args[{index}]")))
            .collect();
        let lookback = children
            .iter()
            .filter_map(|child| child.map(|analysis| analysis.lookback))
            .max()
            .unwrap_or(1);

        let analysis = if ["AND", "OR", "NOT"].contains(&operator) {
            self.require_type(&children, ExpressionType::Boolean, path);
            Analysis {
                kind: ExpressionType::Boolean,
                lookback,
            }
        } else if ["GT", "LT", "GTE", "LTE"].contains(&operator) {
            self.require_type(&children, ExpressionType::Number, path);
            Analysis {
                kind: ExpressionType::Boolean,
                lookback,
            }
        } else if ["CROSS_UP", "CROSS_DOWN"].contains(&operator) {
            self.require_type(&children, ExpressionType::Number, path);
            Analysis {
                kind: ExpressionType::Boolean,
                lookback: lookback + 1,
            }
        } else if operator == "SHIFT" {
            let offset = self
                .scalar(object.get("n"), &format!("{path}.n"), Some(1))
                .unwrap_or(0.0) as i64;
            Analysis {
                kind: children
                    .first()
                    .and_then(|child| *child)
                    .map(|child| child.kind)
                    .unwrap_or(ExpressionType::Number),
                lookback: lookback + offset,
            }
        } else if ["RISING", "FALLING"].contains(&operator) {
            self.require_type(&children, ExpressionType::Number, path);
            let periods = self
                .scalar(object.get("n"), &format!("{path}.n"), Some(1))
                .unwrap_or(0.0) as i64;
            Analysis {
                kind: ExpressionType::Boolean,
                lookback: lookback + periods,
            }
        } else {
            self.require_type(&children, ExpressionType::Number, path);
            Analysis {
                kind: ExpressionType::Number,
                lookback,
            }
        };
        self.max_lookback = self.max_lookback.max(analysis.lookback);
        Some(analysis)
    }
}

pub fn validate_strategy_dsl(input: &Value) -> DslValidationReport {
    let mut validator = Validator {
        errors: Vec::new(),
        params: BTreeMap::new(),
        node_count: 0,
        depth: 0,
        max_lookback: 0,
    };
    // The general scan covers everything but `name`, which gets its own list.
    // It reads each root key and value on its own instead of cloning the
    // payload to blank `name`: no token contains JSON punctuation, so the
    // pieces match exactly what the whole serialized payload would, and no
    // extra `Value` clone is made (callers such as the original warmup
    // consumer reserve one clone per DSL, the one `CandidateStrategy::parse`
    // makes).
    let name = input.get("name").and_then(Value::as_str);
    let mut found = [false; SUSPICIOUS.len()];
    let mut scan = |text: &str| {
        let lower = text.to_lowercase();
        for (hit, token) in found.iter_mut().zip(SUSPICIOUS) {
            *hit |= lower.contains(token);
        }
    };
    match input.as_object() {
        Some(object) => {
            for (key, value) in object {
                scan(key);
                if !(key == "name" && value.is_string()) {
                    scan(&value.to_string());
                }
            }
        }
        None => scan(&input.to_string()),
    }
    for (hit, token) in found.iter().zip(SUSPICIOUS) {
        if *hit {
            validator
                .errors
                .push(format!("suspicious token in payload: \"{token}\""));
        }
    }
    let lower_name = name.map(str::to_lowercase).unwrap_or_default();
    for token in NAME_SUSPICIOUS {
        if lower_name.contains(token) {
            validator
                .errors
                .push(format!("suspicious token in name: \"{token}\""));
        }
    }

    let root = match input.as_object() {
        Some(root) => root,
        None => {
            validator.errors.push("DSL must be an object".into());
            return DslValidationReport {
                ok: false,
                errors: validator.errors,
                node_count: 0,
                depth: 0,
                max_lookback_bars: 0,
                parameter_count: 0,
            };
        }
    };
    exact_fields(root, &ROOT_KEYS, "DSL", &mut validator.errors);
    if !root
        .get("version")
        .and_then(Value::as_str)
        .is_some_and(|version| STRATEGY_DSL_VERSIONS.contains(&version))
    {
        validator.errors.push(format!(
            "DSL.version must be \"{STRATEGY_DSL_VERSION}\" or \"{STRATEGY_DSL_VERSION_V2}\""
        ));
    }
    if root
        .get("name")
        .and_then(Value::as_str)
        .is_none_or(|name| name.trim().is_empty())
    {
        validator.errors.push("missing name".into());
    }
    match root.get("params").and_then(Value::as_object) {
        None => validator.errors.push("missing params object".into()),
        Some(params) => {
            for (name, raw_spec) in params {
                if !valid_param_name(name) {
                    validator.errors.push(format!("param {name}: invalid name"));
                }
                if let Some(value) = raw_spec.as_f64() {
                    validator.params.insert(name.clone(), value);
                    continue;
                }
                let spec = match raw_spec.as_object() {
                    Some(spec) => spec,
                    None => {
                        validator
                            .errors
                            .push(format!("param {name}: type must be int|float"));
                        continue;
                    }
                };
                exact_fields(
                    spec,
                    &PARAM_KEYS,
                    &format!("param {name}"),
                    &mut validator.errors,
                );
                let kind = spec.get("type").and_then(Value::as_str).unwrap_or("");
                if kind != "int" && kind != "float" {
                    validator
                        .errors
                        .push(format!("param {name}: type must be int|float"));
                    continue;
                }
                let min = spec.get("min").and_then(Value::as_f64);
                let max = spec.get("max").and_then(Value::as_f64);
                let default = spec.get("default").and_then(Value::as_f64);
                if min.zip(max).is_none_or(|(min, max)| min > max) {
                    validator
                        .errors
                        .push(format!("param {name}: invalid min/max"));
                }
                if default
                    .zip(min)
                    .zip(max)
                    .is_none_or(|((value, min), max)| value < min || value > max)
                {
                    validator
                        .errors
                        .push(format!("param {name}: default out of range"));
                }
                if kind == "int"
                    && [min, max, default].iter().any(|value| {
                        value.is_none_or(|value| {
                            value.fract() != 0.0 || value.abs() > 9_007_199_254_740_991.0
                        })
                    })
                {
                    validator.errors.push(format!(
                        "param {name}: int bounds/default must be safe integers"
                    ));
                }
                if let Some(default) = default {
                    validator.params.insert(name.clone(), default);
                }
            }
        }
    }

    let entry = validator.walk(root.get("entry").unwrap_or(&Value::Null), 1, "entry");
    let exit = validator.walk(root.get("exit").unwrap_or(&Value::Null), 1, "exit");
    if entry.is_some_and(|analysis| analysis.kind != ExpressionType::Boolean) {
        validator
            .errors
            .push("entry: root must return boolean".into());
    }
    if exit.is_some_and(|analysis| analysis.kind != ExpressionType::Boolean) {
        validator
            .errors
            .push("exit: root must return boolean".into());
    }
    DslValidationReport {
        ok: validator.errors.is_empty(),
        errors: validator.errors,
        node_count: validator.node_count,
        depth: validator.depth,
        max_lookback_bars: validator.max_lookback,
        parameter_count: validator.params.len(),
    }
}

/// A boolean series is three-valued: `Some(true)`, `Some(false)` or `None`
/// (unknown). Under v1 the evaluator never produces `None`: its "unknown" is
/// `Some(false)` (see the module note).
type Logical = Option<bool>;

enum Evaluated {
    Number(Vec<f64>),
    Boolean(Vec<Logical>),
}

/// Kleene `AND`: false wins, then unknown.
fn kleene_and(left: Logical, right: Logical) -> Logical {
    match (left, right) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Kleene `AND` over a sequence. A known `false` decides it at once, so the
/// scan returns there (long `RISING`/`FALLING` windows stay as cheap as v1's
/// early return); an unknown must NOT stop the scan, because a later `false`
/// still decides the result, which is why this is not `try_fold`.
fn kleene_all(values: impl Iterator<Item = Logical>) -> Logical {
    let mut all = Some(true);
    for value in values {
        if value == Some(false) {
            return Some(false);
        }
        all = kleene_and(all, value);
    }
    all
}

/// Kleene `OR`: true wins, then unknown.
fn kleene_or(left: Logical, right: Logical) -> Logical {
    match (left, right) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

fn numeric(value: Evaluated) -> Result<Vec<f64>, DslError> {
    match value {
        Evaluated::Number(values) => Ok(values),
        Evaluated::Boolean(_) => Err(DslError("validated DSL type invariant failed".into())),
    }
}

fn boolean(value: Evaluated) -> Result<Vec<Logical>, DslError> {
    match value {
        Evaluated::Boolean(values) => Ok(values),
        Evaluated::Number(_) => Err(DslError("validated DSL type invariant failed".into())),
    }
}

fn source(candles: &[Candle], name: &str) -> Vec<f64> {
    candles
        .iter()
        .map(|candle| match name {
            "OPEN" => candle.open,
            "HIGH" => candle.high,
            "LOW" => candle.low,
            "VOLUME" => candle.volume,
            "HLC3" => (candle.high + candle.low + candle.close) / 3.0,
            _ => candle.close,
        })
        .collect()
}

fn resolved_params(dsl: &Value) -> BTreeMap<String, f64> {
    dsl.get("params")
        .and_then(Value::as_object)
        .map(|params| {
            params
                .iter()
                .filter_map(|(name, spec)| {
                    spec.as_f64()
                        .or_else(|| spec.get("default").and_then(Value::as_f64))
                        .map(|value| (name.clone(), value))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn scalar(value: Option<&Value>, params: &BTreeMap<String, f64>) -> Result<f64, DslError> {
    match value {
        Some(Value::Number(number)) => number
            .as_f64()
            .ok_or_else(|| DslError("validated DSL numeric invariant failed".into())),
        Some(Value::String(reference)) => params
            .get(&reference[1..])
            .copied()
            .ok_or_else(|| DslError("validated DSL parameter invariant failed".into())),
        _ => Err(DslError("validated DSL scalar invariant failed".into())),
    }
}

/// `unknown` is what a comparison on a non-finite value yields: `Some(false)`
/// under v1, `None` under v2.
fn evaluate(
    node: &Value,
    candles: &[Candle],
    params: &BTreeMap<String, f64>,
    unknown: Logical,
) -> Result<Evaluated, DslError> {
    let object = node
        .as_object()
        .ok_or_else(|| DslError("validated DSL node invariant failed".into()))?;
    if let Some(indicator) = object.get("ind").and_then(Value::as_str) {
        if ["CLOSE", "OPEN", "HIGH", "LOW", "HLC3"].contains(&indicator) {
            return Ok(Evaluated::Number(source(candles, indicator)));
        }
        let period = scalar(object.get("len"), params)? as usize;
        if indicator == "ATR" {
            return atr(
                &source(candles, "HIGH"),
                &source(candles, "LOW"),
                &source(candles, "CLOSE"),
                period,
            )
            .map(Evaluated::Number)
            .map_err(|error| DslError(error.to_string()));
        }
        let input = source(
            candles,
            object.get("src").and_then(Value::as_str).unwrap_or("CLOSE"),
        );
        let output = match indicator {
            "EMA" => ema(&input, period),
            "SMA" => sma(&input, period),
            "WMA" => wma(&input, period),
            "RSI" => rsi(&input, period),
            "ROC" => roc(&input, period),
            "STDDEV" => stddev(&input, period),
            "HIGHEST" => highest(&input, period),
            _ => lowest(&input, period),
        };
        return Ok(Evaluated::Number(output));
    }

    let operator = object.get("op").and_then(Value::as_str).unwrap_or("");
    if operator == "CONST" {
        return Ok(Evaluated::Number(vec![
            scalar(object.get("v"), params)?;
            candles.len()
        ]));
    }
    let args = object
        .get("args")
        .and_then(Value::as_array)
        .ok_or_else(|| DslError("validated DSL args invariant failed".into()))?;
    let mut children = Vec::with_capacity(args.len());
    for child in args {
        children.push(evaluate(child, candles, params, unknown)?);
    }
    if operator == "SHIFT" {
        let offset = scalar(object.get("n"), params)? as usize;
        return match children.remove(0) {
            Evaluated::Number(input) => Ok(Evaluated::Number(
                (0..input.len())
                    .map(|index| {
                        index
                            .checked_sub(offset)
                            .map(|source| input[source])
                            .unwrap_or(f64::NAN)
                    })
                    .collect(),
            )),
            Evaluated::Boolean(input) => Ok(Evaluated::Boolean(
                (0..input.len())
                    .map(|index| {
                        index
                            .checked_sub(offset)
                            .map_or(unknown, |source| input[source])
                    })
                    .collect(),
            )),
        };
    }
    if operator == "RISING" || operator == "FALLING" {
        let input = numeric(children.remove(0))?;
        let periods = scalar(object.get("n"), params)? as usize;
        let output = (0..input.len())
            .map(|index| {
                if index < periods {
                    return unknown;
                }
                // Kleene AND over the window's pairs: one finite pair against
                // the direction is false even if another pair is unknown.
                kleene_all((0..periods).map(|offset| {
                    let current = input[index - offset];
                    let previous = input[index - offset - 1];
                    if current.is_finite() && previous.is_finite() {
                        Some(if operator == "RISING" {
                            current > previous
                        } else {
                            current < previous
                        })
                    } else {
                        unknown
                    }
                }))
            })
            .collect();
        return Ok(Evaluated::Boolean(output));
    }
    if operator == "AND" || operator == "OR" {
        let right = boolean(children.pop().unwrap())?;
        let left = boolean(children.pop().unwrap())?;
        return Ok(Evaluated::Boolean(
            left.into_iter()
                .zip(right)
                .map(|(left, right)| {
                    if operator == "AND" {
                        kleene_and(left, right)
                    } else {
                        kleene_or(left, right)
                    }
                })
                .collect(),
        ));
    }
    if operator == "NOT" {
        return Ok(Evaluated::Boolean(
            boolean(children.remove(0))?
                .into_iter()
                .map(|value| value.map(|known| !known))
                .collect(),
        ));
    }
    let third = if children.len() == 3 {
        Some(numeric(children.pop().unwrap())?)
    } else {
        None
    };
    let right = if children.len() == 2 {
        Some(numeric(children.pop().unwrap())?)
    } else {
        None
    };
    let left = numeric(children.pop().unwrap())?;
    if ["GT", "LT", "GTE", "LTE", "CROSS_UP", "CROSS_DOWN"].contains(&operator) {
        let right = right.unwrap();
        // A comparison is unknown when either side is not finite.
        let compare = |a: f64, b: f64, comparison: &str| -> Logical {
            if !a.is_finite() || !b.is_finite() {
                return unknown;
            }
            Some(match comparison {
                "GT" => a > b,
                "LT" => a < b,
                "GTE" => a >= b,
                _ => a <= b,
            })
        };
        return Ok(Evaluated::Boolean(
            (0..left.len())
                .map(|index| {
                    let (a, b) = (left[index], right[index]);
                    // A cross is the Kleene AND of the previous bar's and the
                    // current bar's comparisons; bar 0 has no previous bar.
                    let cross = |before: &str, now: &str| {
                        let previous = if index == 0 {
                            unknown
                        } else {
                            compare(left[index - 1], right[index - 1], before)
                        };
                        kleene_and(previous, compare(a, b, now))
                    };
                    match operator {
                        "CROSS_UP" => cross("LTE", "GT"),
                        "CROSS_DOWN" => cross("GTE", "LT"),
                        comparison => compare(a, b, comparison),
                    }
                })
                .collect(),
        ));
    }
    let output = (0..left.len())
        .map(|index| {
            let a = left[index];
            if operator == "ABS" {
                return if a.is_finite() { a.abs() } else { f64::NAN };
            }
            let b = right.as_ref().unwrap()[index];
            if !a.is_finite() || !b.is_finite() {
                return f64::NAN;
            }
            match operator {
                "ADD" => a + b,
                "SUB" => a - b,
                "MUL" => a * b,
                "DIV" => {
                    if b == 0.0 {
                        f64::NAN
                    } else {
                        a / b
                    }
                }
                "MIN" => a.min(b),
                "MAX" => a.max(b),
                _ => {
                    let high = third.as_ref().unwrap()[index];
                    if high.is_finite() {
                        a.max(b).min(high)
                    } else {
                        f64::NAN
                    }
                }
            }
        })
        .collect();
    Ok(Evaluated::Number(output))
}

fn contains_not(node: &Value) -> bool {
    node.get("op").and_then(Value::as_str) == Some("NOT")
        || node
            .get("args")
            .and_then(Value::as_array)
            .is_some_and(|args| args.iter().any(contains_not))
}

/// DSL-WARMUP-NOT-001 S3: a v1 document whose entry or exit uses `NOT`, which
/// v1 evaluates with the warm-up bug (an unknown comparison negated into a
/// signal). New runs refuse these; resume and replay of existing runs do not,
/// so stored v1 results stay reproducible. v1 documents without `NOT` give the
/// same signals under v1 and v2 (P1) and stay admitted.
pub fn uses_legacy_negation(dsl: &Value) -> bool {
    dsl.get("version").and_then(Value::as_str) == Some(STRATEGY_DSL_VERSION)
        && (contains_not(&dsl["entry"]) || contains_not(&dsl["exit"]))
}

pub fn build_dsl_signals(candles: &[Candle], dsl: &Value) -> Result<Signals, DslError> {
    let report = validate_strategy_dsl(dsl);
    if !report.ok {
        return Err(DslError(format!(
            "invalid strategy DSL: {}",
            report.errors.join("; ")
        )));
    }
    let params = resolved_params(dsl);
    // v1 spells "unknown" as false (its legacy meaning); v2 keeps it unknown.
    let unknown = if dsl["version"] == STRATEGY_DSL_VERSION_V2 {
        None
    } else {
        Some(false)
    };
    // Only a known-true root fires.
    let fires = |series: Vec<Logical>| {
        series
            .into_iter()
            .map(|value| value == Some(true))
            .collect()
    };
    Ok(Signals {
        entry: fires(boolean(evaluate(
            &dsl["entry"],
            candles,
            &params,
            unknown,
        )?)?),
        exit: fires(boolean(evaluate(&dsl["exit"], candles, &params, unknown)?)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cross_dsl() -> Value {
        serde_json::json!({
            "version": STRATEGY_DSL_VERSION,
            "name": "SMA cross",
            "params": {
                "fast": 2,
                "slow": {"type": "int", "min": 3, "max": 10, "default": 3}
            },
            "entry": {"op": "CROSS_UP", "args": [
                {"ind": "SMA", "src": "CLOSE", "len": "$fast"},
                {"ind": "SMA", "src": "CLOSE", "len": "$slow"}
            ]},
            "exit": {"op": "CROSS_DOWN", "args": [
                {"ind": "SMA", "src": "CLOSE", "len": "$fast"},
                {"ind": "SMA", "src": "CLOSE", "len": "$slow"}
            ]}
        })
    }

    #[test]
    fn validation_and_evaluation_match_the_ts_smoke_case() {
        let dsl = cross_dsl();
        let report = validate_strategy_dsl(&dsl);
        assert!(report.ok, "{:?}", report.errors);
        assert_eq!(report.max_lookback_bars, 4);
        let closes = [1.0, 2.0, 3.0, 2.0, 1.0, 2.0, 3.0, 4.0];
        let candles: Vec<Candle> = closes
            .iter()
            .enumerate()
            .map(|(index, close)| Candle {
                timestamp: index as i64 * 60_000,
                open: *close,
                high: close + 0.5,
                low: close - 0.5,
                close: *close,
                volume: 100.0 + index as f64,
            })
            .collect();
        let signals = build_dsl_signals(&candles, &dsl).unwrap();
        assert_eq!(
            signals.entry,
            [false, false, false, false, false, false, true, false]
        );
        assert_eq!(
            signals.exit,
            [false, false, false, false, true, false, false, false]
        );
    }

    #[test]
    fn illegal_code_and_types_fail_closed() {
        let mut dsl = cross_dsl();
        dsl["name"] = Value::String("eval(fetch('x'))".into());
        assert!(validate_strategy_dsl(&dsl)
            .errors
            .iter()
            .any(|error| error.contains("suspicious")));

        let mut dsl = cross_dsl();
        dsl["entry"] = serde_json::json!({"op": "AND", "args": [
            {"ind": "CLOSE"}, {"op": "CONST", "v": 1}
        ]});
        let report = validate_strategy_dsl(&dsl);
        assert!(!report.ok);
        assert!(build_dsl_signals(&[], &dsl).is_err());
    }

    fn fixture_candles(fixture: &Value) -> Vec<Candle> {
        fixture["candles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|candle| Candle {
                timestamp: candle["t"].as_i64().unwrap(),
                open: candle["o"].as_f64().unwrap(),
                high: candle["h"].as_f64().unwrap(),
                low: candle["l"].as_f64().unwrap(),
                close: candle["c"].as_f64().unwrap(),
                volume: candle["v"].as_f64().unwrap(),
            })
            .collect()
    }

    fn flags(values: &Value) -> Vec<bool> {
        values
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_bool().unwrap())
            .collect()
    }

    fn as_version(dsl: &Value, version: &str) -> Value {
        let mut dsl = dsl.clone();
        dsl["version"] = Value::String(version.into());
        dsl
    }

    fn has_not(node: &Value) -> bool {
        node.get("op").and_then(Value::as_str) == Some("NOT")
            || node
                .get("args")
                .and_then(Value::as_array)
                .is_some_and(|args| args.iter().any(has_not))
    }

    #[test]
    fn the_piecewise_payload_scan_matches_scanning_the_blanked_payload() {
        // The validator scans root keys and values one by one (no Value
        // clone); this pins that it finds exactly what scanning a clone with
        // `name` blanked would.
        let blanked = |dsl: &Value| -> Vec<String> {
            let mut copy = dsl.clone();
            if copy.get("name").is_some_and(Value::is_string) {
                copy["name"] = Value::String(String::new());
            }
            let raw = copy.to_string().to_lowercase();
            SUSPICIOUS
                .iter()
                .filter(|token| raw.contains(*token))
                .map(|token| format!("suspicious token in payload: \"{token}\""))
                .collect()
        };
        let payload_errors = |dsl: &Value| -> Vec<String> {
            validate_strategy_dsl(dsl)
                .errors
                .into_iter()
                .filter(|error| error.starts_with("suspicious token in payload"))
                .collect()
        };
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-v1.json"
        ))
        .unwrap();
        let mut cases: Vec<Value> = ["validCases", "invalidCases"]
            .iter()
            .flat_map(|key| {
                fixture[*key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|case| case["dsl"].clone())
            })
            .collect();
        let mut smuggled = cross_dsl();
        smuggled["params"] = serde_json::json!({"process": 2, "window": 3});
        smuggled["eval(x)"] = serde_json::json!("fetch(y) => `z`");
        smuggled["name"] = serde_json::json!("window.location");
        cases.push(smuggled);
        let mut numeric_name = cross_dsl();
        numeric_name["name"] = serde_json::json!(["settimeout", 1]);
        cases.push(numeric_name);
        let mut nameless = cross_dsl();
        nameless.as_object_mut().unwrap().remove("name");
        cases.push(nameless);
        cases.push(serde_json::json!(["eval", "window.", "fs.readfile"]));
        cases.push(serde_json::json!("for(;;) => `x`"));
        let mut rng = Rng(0x5EED_5CA9_0001);
        for _ in 0..200 {
            let mut dsl = document(
                STRATEGY_DSL_VERSION,
                random_logic(&mut rng, 3),
                random_logic(&mut rng, 3),
            );
            dsl["params"] = serde_json::json!({ ["process", "fs", "window", "period"][rng.below(4) as usize]: 2 });
            cases.push(dsl);
        }
        for case in &cases {
            assert_eq!(payload_errors(case), blanked(case), "{case}");
        }
    }

    #[test]
    fn the_name_scan_admits_ordinary_text_and_refuses_code_shapes() {
        // DSL-NAME-FALSEPOS-001: the shared fixture pins TS/Rust parity.
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-name-scan-v1.json"
        ))
        .unwrap();
        let named = |name: &str, version: &str| {
            let mut dsl = cross_dsl();
            dsl["version"] = Value::String(version.into());
            dsl["name"] = Value::String(name.into());
            dsl
        };
        let old_scan_refuses = |dsl: &Value| {
            let raw = dsl.to_string().to_lowercase();
            SUSPICIOUS.iter().any(|token| raw.contains(token))
        };
        for name in fixture["admitted"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            for version in STRATEGY_DSL_VERSIONS {
                let report = validate_strategy_dsl(&named(name, version));
                assert!(report.ok, "{version} {name}: {:?}", report.errors);
            }
            assert!(
                old_scan_refuses(&named(name, STRATEGY_DSL_VERSION)),
                "{name}"
            );
        }
        for case in fixture["refused"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let expected = format!(
                "suspicious token in name: \"{}\"",
                case["token"].as_str().unwrap()
            );
            let report = validate_strategy_dsl(&named(name, STRATEGY_DSL_VERSION_V2));
            assert!(
                report.errors.contains(&expected),
                "{name}: {:?}",
                report.errors
            );
        }
        // Every name token contains a general token, so no name the old scan
        // admitted is refused now.
        for token in NAME_SUSPICIOUS {
            assert!(
                SUSPICIOUS.iter().any(|general| token.contains(general)),
                "{token}"
            );
        }
        // Everything but the name is still scanned with the general list.
        let mut smuggled = cross_dsl();
        smuggled["params"] = serde_json::json!({"process": 2});
        assert!(validate_strategy_dsl(&smuggled)
            .errors
            .contains(&"suspicious token in payload: \"process\"".to_string()));
    }

    #[test]
    fn only_v1_documents_that_use_not_carry_the_legacy_negation() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-v1.json"
        ))
        .unwrap();
        let flagged: Vec<&str> = fixture["validCases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| uses_legacy_negation(&case["dsl"]))
            .map(|case| case["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            flagged,
            ["one-bar-shift-and-trend"],
            "only the v1 case with NOT"
        );
        let case = &fixture["validCases"][4]["dsl"];
        assert!(uses_legacy_negation(case));
        assert!(!uses_legacy_negation(&as_version(
            case,
            STRATEGY_DSL_VERSION_V2
        )));
        // NOT deep inside the exit counts too.
        let mut deep = cross_dsl();
        deep["exit"] = serde_json::json!({"op": "AND", "args": [
            {"op": "GT", "args": [{"ind": "CLOSE"}, {"op": "CONST", "v": 1}]},
            {"op": "NOT", "args": [deep["exit"].clone()]}
        ]});
        assert!(uses_legacy_negation(&deep));
        assert!(!uses_legacy_negation(&cross_dsl()));
    }

    #[test]
    fn a_window_stops_at_a_known_false_but_not_at_an_unknown() {
        // Reading past a known false would panic: the scan must return there.
        let stops = [Some(true), None, Some(false)]
            .into_iter()
            .chain(std::iter::from_fn(|| -> Option<Logical> {
                panic!("scanned past a known false")
            }));
        assert_eq!(kleene_all(stops), Some(false));
        // An unknown does not end it: the false behind it still decides.
        assert_eq!(
            kleene_all([None, Some(true), Some(false)].into_iter()),
            Some(false)
        );
        assert_eq!(kleene_all([Some(true), None].into_iter()), None);
        assert_eq!(kleene_all([Some(true), Some(true)].into_iter()), Some(true));
    }

    #[test]
    fn v2_fixture_locks_three_valued_parity_and_what_changed_from_v1() {
        // DSL-WARMUP-NOT-001: expectations come from an independent reference
        // (scripts/author-strategy-dsl-v2-fixture.py), not from this evaluator.
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-v2.json"
        ))
        .unwrap();
        assert_eq!(fixture["contractVersion"], STRATEGY_DSL_VERSION_V2);
        let candles = fixture_candles(&fixture);
        let cases = fixture["validCases"].as_array().unwrap();
        assert!(cases.len() >= 7);
        for case in cases {
            let dsl = &case["dsl"];
            assert_eq!(dsl["version"], STRATEGY_DSL_VERSION_V2);
            let report = validate_strategy_dsl(dsl);
            assert!(report.ok, "{}: {:?}", case["id"], report.errors);
            let signals = build_dsl_signals(&candles, dsl).unwrap();
            assert_eq!(
                signals.entry,
                flags(&case["expected"]["entry"]),
                "{}",
                case["id"]
            );
            assert_eq!(
                signals.exit,
                flags(&case["expected"]["exit"]),
                "{}",
                case["id"]
            );
            // The same tree as v1 keeps the legacy meaning, bit for bit.
            let legacy =
                build_dsl_signals(&candles, &as_version(dsl, STRATEGY_DSL_VERSION)).unwrap();
            assert_eq!(
                legacy.entry,
                flags(&case["legacyV1"]["entry"]),
                "{}",
                case["id"]
            );
            assert_eq!(
                legacy.exit,
                flags(&case["legacyV1"]["exit"]),
                "{}",
                case["id"]
            );
        }
    }

    #[test]
    fn without_not_a_v1_document_has_the_same_signals_under_v2() {
        // P1 on the independently authored v1 cases: only NOT can tell the two
        // versions apart, and the one v1 case with NOT does differ.
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-v1.json"
        ))
        .unwrap();
        let candles = fixture_candles(&fixture);
        let mut with_not = 0;
        for case in fixture["validCases"].as_array().unwrap() {
            let v2 =
                build_dsl_signals(&candles, &as_version(&case["dsl"], STRATEGY_DSL_VERSION_V2))
                    .unwrap();
            let expected = (
                flags(&case["expected"]["entry"]),
                flags(&case["expected"]["exit"]),
            );
            if has_not(&case["dsl"]["entry"]) || has_not(&case["dsl"]["exit"]) {
                with_not += 1;
                assert_ne!((v2.entry, v2.exit), expected, "{}", case["id"]);
            } else {
                assert_eq!((v2.entry, v2.exit), expected, "{}", case["id"]);
            }
        }
        assert_eq!(with_not, 1, "one-bar-shift-and-trend");
    }

    /// xorshift64*: a tiny deterministic generator, so the property test is
    /// reproducible without a dependency.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }
    }

    fn random_number(rng: &mut Rng, depth: u32) -> Value {
        let leaf = depth == 0 || rng.below(3) == 0;
        if leaf {
            return match rng.below(5) {
                0 => serde_json::json!({"ind": "CLOSE"}),
                1 => serde_json::json!({"ind": "HIGH"}),
                2 => serde_json::json!({"ind": "LOW"}),
                3 => serde_json::json!({"op": "CONST", "v": (rng.below(9) as f64) - 1.0}),
                _ => serde_json::json!({"ind": "SMA", "src": "CLOSE", "len": 2 + rng.below(4)}),
            };
        }
        match rng.below(3) {
            0 => {
                serde_json::json!({"op": "SUB", "args": [random_number(rng, depth - 1), random_number(rng, depth - 1)]})
            }
            1 => {
                serde_json::json!({"op": "DIV", "args": [random_number(rng, depth - 1), random_number(rng, depth - 1)]})
            }
            _ => {
                serde_json::json!({"op": "SHIFT", "n": 1 + rng.below(3), "args": [random_number(rng, depth - 1)]})
            }
        }
    }

    const COMPARISONS: [&str; 6] = ["GT", "LT", "GTE", "LTE", "CROSS_UP", "CROSS_DOWN"];

    fn random_logic(rng: &mut Rng, depth: u32) -> Value {
        if depth == 0 || rng.below(3) == 0 {
            return match rng.below(3) {
                0 => serde_json::json!({
                    "op": if rng.below(2) == 0 { "RISING" } else { "FALLING" },
                    "n": 1 + rng.below(3),
                    "args": [random_number(rng, 1)],
                }),
                _ => serde_json::json!({
                    "op": COMPARISONS[rng.below(6) as usize],
                    "args": [random_number(rng, 2), random_number(rng, 2)],
                }),
            };
        }
        match rng.below(3) {
            0 => {
                serde_json::json!({"op": "AND", "args": [random_logic(rng, depth - 1), random_logic(rng, depth - 1)]})
            }
            1 => {
                serde_json::json!({"op": "OR", "args": [random_logic(rng, depth - 1), random_logic(rng, depth - 1)]})
            }
            _ => {
                serde_json::json!({"op": "SHIFT", "n": 1 + rng.below(2), "args": [random_logic(rng, depth - 1)]})
            }
        }
    }

    fn random_candles(rng: &mut Rng) -> Vec<Candle> {
        (0..24)
            .map(|index| {
                let close = 1.0 + rng.below(6) as f64;
                // Every third bar or so is a doji, so DIV(…, HIGH − LOW)
                // produces mid-series NaN; LOW can be 0 for DIV by LOW.
                let doji = rng.below(3) == 0;
                let spread = if doji {
                    0.0
                } else {
                    0.5 + rng.below(2) as f64 * 0.5
                };
                Candle {
                    timestamp: index * 60_000,
                    open: close,
                    high: close + spread,
                    low: (close - spread).max(0.0),
                    close,
                    volume: 100.0,
                }
            })
            .collect()
    }

    fn document(version: &str, entry: Value, exit: Value) -> Value {
        serde_json::json!({"version": version, "name": "random", "params": {}, "entry": entry, "exit": exit})
    }

    #[test]
    fn random_trees_keep_p1_and_the_complement_law() {
        let mut rng = Rng(0x5EED_D51C_0001);
        let (mut p1_checked, mut p2_checked) = (0, 0);
        for _ in 0..400 {
            let candles = random_candles(&mut rng);
            // P1: a NOT-free document fires identically under v1 and v2.
            let (entry, exit) = (random_logic(&mut rng, 3), random_logic(&mut rng, 3));
            let v1 = document(STRATEGY_DSL_VERSION, entry.clone(), exit.clone());
            if validate_strategy_dsl(&v1).ok {
                let v2 = document(STRATEGY_DSL_VERSION_V2, entry, exit);
                let (old, new) = (
                    build_dsl_signals(&candles, &v1).unwrap(),
                    build_dsl_signals(&candles, &v2).unwrap(),
                );
                assert_eq!((old.entry, old.exit), (new.entry, new.exit), "{v1}");
                p1_checked += 1;
            }
            // P2: under v2, NOT(a op b) equals the complementary comparison.
            let (a, b) = (random_number(&mut rng, 2), random_number(&mut rng, 2));
            for (op, complement) in [("GT", "LTE"), ("LT", "GTE"), ("GTE", "LT"), ("LTE", "GT")] {
                let negated =
                    serde_json::json!({"op": "NOT", "args": [{"op": op, "args": [a, b]}]});
                let direct = serde_json::json!({"op": complement, "args": [a, b]});
                let dsl = document(STRATEGY_DSL_VERSION_V2, negated, direct);
                if validate_strategy_dsl(&dsl).ok {
                    let signals = build_dsl_signals(&candles, &dsl).unwrap();
                    assert_eq!(signals.entry, signals.exit, "{dsl}");
                    p2_checked += 1;
                }
            }
        }
        assert!(
            p1_checked >= 200,
            "only {p1_checked} random documents were admitted"
        );
        assert!(
            p2_checked >= 800,
            "only {p2_checked} complement pairs were admitted"
        );
    }

    #[test]
    fn authored_fixture_locks_ts_rust_parity_and_rejection() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rs-core/strategy-dsl-v1.json"
        ))
        .unwrap();
        assert_eq!(fixture["contractVersion"], STRATEGY_DSL_VERSION);
        let candles: Vec<Candle> = fixture["candles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|candle| Candle {
                timestamp: candle["t"].as_i64().unwrap(),
                open: candle["o"].as_f64().unwrap(),
                high: candle["h"].as_f64().unwrap(),
                low: candle["l"].as_f64().unwrap(),
                close: candle["c"].as_f64().unwrap(),
                volume: candle["v"].as_f64().unwrap(),
            })
            .collect();
        for case in fixture["validCases"].as_array().unwrap() {
            let report = validate_strategy_dsl(&case["dsl"]);
            assert!(report.ok, "{}: {:?}", case["id"], report.errors);
            assert_eq!(
                report.node_count as u64,
                case["expected"]["nodeCount"].as_u64().unwrap()
            );
            assert_eq!(
                report.depth as u64,
                case["expected"]["depth"].as_u64().unwrap()
            );
            assert_eq!(
                report.max_lookback_bars,
                case["expected"]["maxLookbackBars"].as_i64().unwrap()
            );
            assert_eq!(
                report.parameter_count as u64,
                case["expected"]["parameterCount"].as_u64().unwrap()
            );
            let signals = build_dsl_signals(&candles, &case["dsl"]).unwrap();
            let expected_entry: Vec<bool> = case["expected"]["entry"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_bool().unwrap())
                .collect();
            let expected_exit: Vec<bool> = case["expected"]["exit"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_bool().unwrap())
                .collect();
            assert!(expected_entry.contains(&true) && expected_entry.contains(&false));
            assert!(expected_exit.contains(&true) && expected_exit.contains(&false));
            assert_eq!(signals.entry, expected_entry, "{}", case["id"]);
            assert_eq!(signals.exit, expected_exit, "{}", case["id"]);
        }
        for case in fixture["invalidCases"].as_array().unwrap() {
            let report = validate_strategy_dsl(&case["dsl"]);
            let fragment = case["errorContains"].as_str().unwrap();
            assert!(!report.ok, "{}", case["id"]);
            assert!(
                report.errors.iter().any(|error| error.contains(fragment)),
                "{}: {:?}",
                case["id"],
                report.errors
            );
            assert!(build_dsl_signals(&candles, &case["dsl"]).is_err());
        }
    }
}

//! AGENT-API-8: the documented shape and one complete example of every payload
//! an agent has to write itself: a params strategy, a discovery config and a
//! research campaign declaration.
//!
//! An agent has only the catalog and its document. So an example is a payload
//! that runs as written, except for values only the caller's workspace knows,
//! which are written `<…>` and say where to read them. The tests
//! (`discovery_runner/tests/agent_examples.rs`) run every catalog example.
//!
//! Nothing here is a second rule: a strategy's schema comes from the config
//! parser's own tables, and the example configs from `evaluation_config` and
//! the frozen defaults.

use alpha_factor_forge::discovery_core::config::{
    discovery_axis_keys, new_run_contract_versions, DISCOVERY_CONFIG_VERSION,
    DISCOVERY_CONFIG_VERSION_V2, DISCOVERY_CONFIG_VERSION_V3, DISCOVERY_DSL_PRESET_VERSION,
    DISCOVERY_PRESET_VERSION,
};
use serde_json::{json, Value};

use super::agent_cli::{evaluation_config, object};

/// Read from `dataset.list` (or the `dataset.import` result).
pub const DATASET_HASH: &str = "<datasetHash from dataset.list>";
/// Read from the `campaign.freeze` result (or `campaign.list`).
pub const CAMPAIGN_ID: &str = "<campaignId from campaign.freeze>";
/// Read from `market.snapshot.list`; a campaign needs a `campaignEligible` one.
pub const SNAPSHOT_ID: &str = "<snapshotId from market.snapshot.list>";

const INSTRUMENT: &str = "crypto:binance:BTCUSDT";
/// One year of 1h bars: 2025-01-01T00:00Z to 2025-12-31T23:00Z inclusive.
const FROM_MS: i64 = 1_735_689_600_000;
const TO_MS: i64 = 1_767_222_000_000;
const YEAR_BARS: i64 = 8_760;

/// A moving-average cross. Fields the two signals do not use keep usual values.
pub fn strategy() -> Value {
    json!({
        "mode": "params",
        "fastMA": 10,
        "slowMA": 30,
        "emaPeriod": 50,
        "rsiPeriod": 14,
        "rsiBuy": 30,
        "rsiSell": 70,
        "macdFast": 12,
        "macdSlow": 26,
        "macdSignal": 9,
        "bbPeriod": 20,
        "bbMult": 2,
        "entrySig": "maCrossUp",
        "exitSig": "maCrossDown",
        "entryRules": [],
        "exitRules": [],
        "entryCode": "",
        "exitCode": "",
        "slPct": 0,
        "tpPct": 0,
        "feePct": 0.1,
        "slipPct": 0.02,
        "sizePct": 100,
        "fillMode": "nextOpen",
        "direction": "long",
    })
}

/// A payload member whose full schema another command already shows, so the
/// catalog states each shape once.
pub fn same_as(what: &str) -> Value {
    json!({ "type": "object", "description": what })
}

/// A small `discovery-config-v1` sweep of one strategy: 4 candidates.
pub fn discovery_config() -> Value {
    let mut config = evaluation_config(1, DATASET_HASH, &strategy(), 1, 0)
        .expect("the example strategy has numeric costs");
    config["bases"][0]["id"] = json!("ma-cross");
    config["bases"][0]["axes"] = json!([{ "key": "fastMA", "min": 5, "max": 20, "step": 5 }]);
    config
}

/// The same strategy as a `discovery-config-v3`, which a campaign run needs.
pub fn campaign_config() -> Value {
    let mut config = discovery_config();
    config["envelopeVersion"] = json!(DISCOVERY_CONFIG_VERSION_V3);
    config["contracts"] =
        serde_json::to_value(new_run_contract_versions(DISCOVERY_CONFIG_VERSION_V3))
            .expect("version names are JSON");
    let policy = &declaration()["instruments"][0]["samplePolicy"];
    config["walkForward"] = json!({
        "minimumTrainBars": policy["minimumTrainBars"],
        "foldValidationBars": policy["foldValidationBars"],
        "foldCount": policy["foldCount"],
    });
    config
}

pub fn discovery_config_schema() -> Value {
    let count = |minimum: i64| json!({ "type": "integer", "minimum": minimum });
    let mut schema = object(
        json!({
            "envelopeVersion": { "enum": [DISCOVERY_CONFIG_VERSION, DISCOVERY_CONFIG_VERSION_V2, DISCOVERY_CONFIG_VERSION_V3], "description": "v1: params bases. v2: params and DSL bases. v3: v2 with `walkForward`; required by campaign.start." },
            "contracts": { "type": "object", "description": "Exact version pins of this envelope version. Copy them from an example: discovery.start shows v1, campaign.start v3." },
            "dataset": object(
                json!({
                    "id": count(1),
                    "contentHash": { "type": "string", "description": "That dataset's datasetHash." },
                }),
                &["id", "contentHash"],
            ),
            "bases": {
                "type": "array",
                "minItems": 1,
                "description": "Each base is one strategy, swept over the product of its axes.",
                "items": object(
                    json!({
                        "id": { "type": "string", "pattern": "^[a-z0-9][a-z0-9-]*$" },
                        "presetVersion": { "enum": [DISCOVERY_PRESET_VERSION, DISCOVERY_DSL_PRESET_VERSION], "description": "The second for a DSL base, whose axes must be empty." },
                        "strategy": { "type": "object", "description": "The strategy object strategy.save takes, or a DSL candidate." },
                        "axes": {
                            "type": "array",
                            "description": "Values min + i*step up to max, at most 64 per axis. Empty tests the strategy as it is.",
                            "items": object(
                                json!({
                                    "key": { "enum": discovery_axis_keys() },
                                    "min": { "type": "number" },
                                    "max": { "type": "number" },
                                    "step": { "type": "number", "exclusiveMinimum": 0 },
                                }),
                                &["key", "min", "max", "step"],
                            ),
                        },
                    }),
                    &["id", "presetVersion", "strategy", "axes"],
                ),
            },
            "embargo": object(
                json!({ "holdingAllowanceBars": count(0) }),
                &["holdingAllowanceBars"],
            ),
            "execution": object(
                json!({ "startEquity": { "type": "number", "exclusiveMinimum": 0 } }),
                &["startEquity"],
            ),
            "benchmarkCosts": object(
                json!({ "feePct": { "type": "number", "description": "Percent of the traded value. The maintainer confirmed 0.1 for research on Binance spot data; campaign.start takes no less for it (B5)." }, "slipPct": { "type": "number", "description": "The same rule, with 0.02." } }),
                &["feePct", "slipPct"],
            ),
            "randomEntry": object(json!({ "runs": count(1) }), &["runs"]),
            "gateConfig": { "type": "object", "description": "The frozen defaults, exactly as in the example (B5)." },
            "scoreConfig": { "type": "object", "description": "The frozen defaults, exactly as in the example (B5)." },
            "rootSeed": { "type": "integer", "minimum": 0, "maximum": u32::MAX },
            "caps": object(json!({ "candidates": count(1) }), &["candidates"]),
            "maxConcurrency": { "type": ["integer", "null"], "description": "null: chosen from the processor count." },
            "walkForward": object(
                json!({
                    "minimumTrainBars": count(1),
                    "foldValidationBars": count(1),
                    "foldCount": count(2),
                }),
                &["minimumTrainBars", "foldValidationBars", "foldCount"],
            ),
        }),
        &[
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
        ],
    );
    schema["description"] = json!("A discovery config; every rule is in docs/discovery-config-contract.md. `benchmarkCosts` must equal every base's costs. `walkForward` belongs to v3 only, which requires it. Agent profile (B5): gateConfig and scoreConfig must equal the frozen defaults, and `contracts` must pin gate-v2 with random-entry-v2.");
    schema
}

/// One BTC/USDT 1h snapshot of 2025.
pub fn declaration() -> Value {
    json!({
        "contractVersion": "research-campaign-declaration-v1",
        "contracts": {
            "datasetIdentity": "dataset-content-v2",
            "marketSnapshot": "market-snapshot-v1",
            "execution": "backtest-execution-v1",
            "metrics": "metrics-v2",
            "split": "validation-split-v1",
            "precision": "research-precision-v1",
            "trialLedger": "trial-ledger-v1",
            "walkForward": "research-walk-forward-v1",
            "walkForwardEvidence": "walk-forward-evidence-v1",
        },
        "sampling": {
            "alphaPpm": 50_000,
            "maxRelativeStandardErrorPpm": 200_000,
            "bootstrapSamples": 100_000,
            "maxBootstrapSamples": 200_000,
        },
        "instruments": [{
            "instrumentId": INSTRUMENT,
            "listedAtMs": 1_502_942_400_000_i64,
            "delistedAtMs": null,
            "snapshotId": SNAPSHOT_ID,
            "datasetHash": DATASET_HASH,
            "interval": "1h",
            "fromMs": FROM_MS,
            "toMs": TO_MS,
            "samplePolicy": {
                "minimumTotalBars": YEAR_BARS,
                "minimumTrainBars": 1_000,
                "foldValidationBars": 500,
                "foldCount": 3,
                "rationale": "Why these lengths were chosen, written before any result is seen.",
            },
        }],
    })
}

pub fn declaration_schema() -> Value {
    let time = json!({ "type": "integer", "minimum": 0, "description": "Unix milliseconds, UTC." });
    let count = |minimum: i64| json!({ "type": "integer", "minimum": minimum });
    let mut schema = object(
        json!({
            "contractVersion": { "const": "research-campaign-declaration-v1" },
            "contracts": { "type": "object", "description": "Exact version pins; copy them from the example." },
            "sampling": object(
                json!({
                    "alphaPpm": count(1),
                    "maxRelativeStandardErrorPpm": count(1),
                    "bootstrapSamples": count(1),
                    "maxBootstrapSamples": count(1),
                }),
                &["alphaPpm", "maxRelativeStandardErrorPpm", "bootstrapSamples", "maxBootstrapSamples"],
            ),
            "instruments": {
                "type": "array",
                "minItems": 1,
                "maxItems": 128,
                "items": object(
                    json!({
                        "instrumentId": { "type": "string", "description": "<market>:<venue>:<symbol>" },
                        "listedAtMs": { "type": "integer", "minimum": 0, "description": "As market.instrument.list shows it after the download." },
                        "delistedAtMs": { "type": ["integer", "null"] },
                        "snapshotId": { "type": "string" },
                        "datasetHash": { "type": "string" },
                        "interval": { "type": "string" },
                        "fromMs": time,
                        "toMs": time,
                        "samplePolicy": object(
                            json!({
                                "minimumTotalBars": count(1),
                                "minimumTrainBars": count(1),
                                "foldValidationBars": count(1),
                                "foldCount": count(2),
                                "rationale": { "type": "string", "minLength": 1 },
                            }),
                            &["minimumTotalBars", "minimumTrainBars", "foldValidationBars", "foldCount", "rationale"],
                        ),
                    }),
                    &["instrumentId", "listedAtMs", "delistedAtMs", "snapshotId", "datasetHash", "interval", "fromMs", "toMs", "samplePolicy"],
                ),
            },
        }),
        &["contractVersion", "contracts", "sampling", "instruments"],
    );
    schema["description"] = json!("Every rule is in docs/research-campaign-declaration-v1.md. `fromMs` and `toMs` are the first and last bar's start.");
    schema
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::agent_cli::catalog;
    use alpha_factor_forge::discovery_core::campaign::freeze_campaign;
    use alpha_factor_forge::discovery_core::config::{
        params_strategy_schema, parse_discovery_config, validate_params_strategy,
    };

    /// The JSON Schema keywords the catalog's input schemas use; any other
    /// keyword fails, so a schema cannot carry a rule nobody checks here.
    fn accepts(schema: &Value, value: &Value) -> bool {
        let rules = schema.as_object().expect("a schema object");
        let number = value.as_f64();
        let size = |of: &Value| of.as_u64().expect("a size") as usize;
        rules.iter().all(|(keyword, rule)| match keyword.as_str() {
            "description" | "default" => true,
            "type" => match rule {
                Value::Array(types) => types.iter().any(|one| is_type(one, value)),
                one => is_type(one, value),
            },
            "const" => rule == value,
            "enum" => rule.as_array().unwrap().contains(value),
            "minimum" => number.is_none_or(|n| n >= rule.as_f64().unwrap()),
            "maximum" => number.is_none_or(|n| n <= rule.as_f64().unwrap()),
            "exclusiveMinimum" => number.is_none_or(|n| n > rule.as_f64().unwrap()),
            "minLength" => value
                .as_str()
                .is_none_or(|s| s.chars().count() >= size(rule)),
            "maxLength" => value
                .as_str()
                .is_none_or(|s| s.chars().count() <= size(rule)),
            "minItems" => value.as_array().is_none_or(|a| a.len() >= size(rule)),
            "maxItems" => value.as_array().is_none_or(|a| a.len() <= size(rule)),
            "items" => value
                .as_array()
                .is_none_or(|a| a.iter().all(|one| accepts(rule, one))),
            "pattern" if rule == "^\\d{4}-\\d{2}-\\d{2}$" => value.as_str().is_none_or(|s| {
                s.len() == 10
                    && s.char_indices().all(|(at, c)| match at {
                        4 | 7 => c == '-',
                        _ => c.is_ascii_digit(),
                    })
            }),
            "pattern" => {
                assert_eq!(rule, "^[a-z0-9][a-z0-9-]*$", "teach this check the pattern");
                let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
                value
                    .as_str()
                    .is_none_or(|s| !s.is_empty() && !s.starts_with('-') && s.chars().all(ok))
            }
            "properties" => value.as_object().is_none_or(|fields| {
                rule.as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, inner)| fields.get(key).is_none_or(|one| accepts(inner, one)))
            }),
            "required" => value.as_object().is_none_or(|fields| {
                rule.as_array()
                    .unwrap()
                    .iter()
                    .all(|key| fields.contains_key(key.as_str().unwrap()))
            }),
            "additionalProperties" => {
                assert_eq!(rule, false);
                value.as_object().is_none_or(|fields| {
                    fields
                        .keys()
                        .all(|key| rules["properties"].get(key).is_some())
                })
            }
            other => panic!("unknown schema keyword {other}"),
        })
    }

    fn is_type(name: &Value, value: &Value) -> bool {
        match name.as_str().unwrap() {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "null" => value.is_null(),
            "boolean" => value.is_boolean(),
            "number" => value.is_number(),
            "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
            other => panic!("unknown type {other}"),
        }
    }

    /// Every object inside `value`, as a JSON pointer.
    fn objects(value: &Value, at: &str, found: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                found.push(at.to_owned());
                for (key, inner) in fields {
                    objects(inner, &format!("{at}/{key}"), found);
                }
            }
            Value::Array(items) => {
                for (index, inner) in items.iter().enumerate() {
                    objects(inner, &format!("{at}/{index}"), found);
                }
            }
            _ => {}
        }
    }

    /// `value` without one field, and with one more, for each object in it.
    fn reshaped(value: &Value) -> Vec<(String, Value)> {
        let mut found = Vec::new();
        objects(value, "", &mut found);
        let mut out = Vec::new();
        for at in found {
            let keys: Vec<String> = value
                .pointer(&at)
                .unwrap()
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            for key in keys {
                let mut less = value.clone();
                less.pointer_mut(&at)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(&key);
                out.push((format!("without {at}/{key}"), less));
            }
            let mut more = value.clone();
            more.pointer_mut(&at).unwrap()["surprise"] = json!(1);
            out.push((format!("with {at}/surprise"), more));
        }
        out
    }

    fn filled(value: Value) -> Value {
        let text = value
            .to_string()
            .replace(
                DATASET_HASH,
                &format!("dataset-content-v2:{}", "b".repeat(64)),
            )
            .replace(SNAPSHOT_ID, &"a".repeat(64));
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn every_catalog_example_matches_its_input_schema() {
        for entry in catalog() {
            assert!(
                accepts(&entry.input_schema, &entry.example_payload),
                "{}: {}",
                entry.name,
                entry.example_payload
            );
            let text = entry.example_payload.to_string();
            assert!(
                !text.contains("..."),
                "{}: an example is complete: {text}",
                entry.name
            );
        }
    }

    #[test]
    fn every_signal_is_explained_once_in_the_order_of_the_enum() {
        let signal = &params_strategy_schema()["properties"]["entrySig"];
        let ids: Vec<&str> = signal["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        let explained: Vec<&str> = signal["description"]
            .as_str()
            .unwrap()
            .split("; ")
            .map(|line| line.split_once(": ").unwrap().0)
            .collect();
        assert_eq!(explained, ids);
    }

    #[test]
    fn the_strategy_schema_and_the_engine_admit_the_same_strategies() {
        let schema = params_strategy_schema();
        let example = strategy();
        let mut cases = reshaped(&example);
        let values = [
            json!(-1),
            json!(0),
            json!(0.5),
            json!(1),
            json!(1.0),
            json!(2.5),
            json!(99.5),
            json!(100),
            json!(100.5),
            json!(1e300),
            json!(9_007_199_254_740_991_i64),
            json!(9_007_199_254_740_992_i64),
            json!(null),
            json!(true),
            json!("5"),
            json!(""),
            json!("params"),
            json!("dsl"),
            json!("code"),
            json!("maCrossUp"),
            json!("bbUpperTouch"),
            json!("stochOversold"),
            json!("close"),
            json!("nextOpen"),
            json!("open"),
            json!("long"),
            json!("short"),
            json!("both"),
            json!("flat"),
            json!([]),
            json!({}),
        ];
        for key in example.as_object().unwrap().keys() {
            for value in &values {
                let mut case = example.clone();
                case[key] = value.clone();
                cases.push((format!("{key} = {value}"), case));
            }
        }
        cases.push(("the example".into(), example));
        let mut admitted = 0;
        for (what, case) in &cases {
            let engine = validate_params_strategy(case);
            assert_eq!(
                accepts(&schema, case),
                engine.is_ok(),
                "{what}: engine says {engine:?}"
            );
            admitted += usize::from(engine.is_ok());
        }
        assert!(
            admitted > 50 && cases.len() - admitted > 500,
            "{admitted} of {}",
            cases.len()
        );
    }

    #[test]
    fn the_config_schemas_never_refuse_what_the_engine_admits() {
        let schema = discovery_config_schema();
        let engine = |config: &Value| parse_discovery_config(config, 8.0).map(|_| ());
        for (name, example) in [("v1", discovery_config()), ("v3", campaign_config())] {
            let example = filled(example);
            engine(&example).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(accepts(&schema, &example), "{name}");
            for (what, case) in reshaped(&example) {
                assert!(
                    engine(&case).is_err(),
                    "{name} {what}: every field is needed"
                );
                // The schema leaves these to the engine: version pins, frozen
                // defaults, a strategy, and which version has `walkForward`.
                let described = ["contracts", "gateConfig", "scoreConfig", "strategy"]
                    .iter()
                    .any(|inside| what.contains(&format!("/{inside}/")));
                if !described && what != "without /walkForward" {
                    assert!(!accepts(&schema, &case), "{name} {what}");
                }
            }
        }
        // A DSL base, whose strategy has another shape.
        let mut dsl = filled(campaign_config());
        dsl["bases"][0] = json!({
            "id": "dsl",
            "presetVersion": DISCOVERY_DSL_PRESET_VERSION,
            "strategy": {
                "mode": "dsl",
                "dsl": {
                    "version": "strategy-dsl-v1",
                    "name": "SMA cross",
                    "params": { "fast": 10, "slow": 30 },
                    "entry": { "op": "CROSS_UP", "args": [
                        { "ind": "SMA", "src": "CLOSE", "len": "$fast" },
                        { "ind": "SMA", "src": "CLOSE", "len": "$slow" },
                    ] },
                    "exit": { "op": "CROSS_DOWN", "args": [
                        { "ind": "SMA", "src": "CLOSE", "len": "$fast" },
                        { "ind": "SMA", "src": "CLOSE", "len": "$slow" },
                    ] },
                },
                "slPct": 0, "tpPct": 0, "feePct": 0.1, "slipPct": 0.02, "sizePct": 100,
                "fillMode": "close", "direction": "long",
            },
            "axes": [],
        });
        engine(&dsl).unwrap_or_else(|error| panic!("dsl: {error}"));
        assert!(accepts(&schema, &dsl));
    }

    #[test]
    fn the_declaration_schema_and_the_engine_need_the_same_fields() {
        let schema = declaration_schema();
        let example = filled(declaration());
        freeze_campaign(&example).unwrap_or_else(|error| panic!("{error}"));
        assert!(accepts(&schema, &example));
        for (what, case) in reshaped(&example) {
            assert!(freeze_campaign(&case).is_err(), "{what}");
            if !what.contains("/contracts/") {
                assert!(!accepts(&schema, &case), "{what}");
            }
        }
    }
}

//! SCORE-AGENT-001 (`agent-search-cost-v1`): the search cost of repeated
//! agent evaluations, as a NON-AUTHORITATIVE view next to the score.
//! Design: docs/plans/score-agent-001-v1.md.
//!
//! score-v1 charges data mining for one run's tested combinations N. An agent
//! evaluates one strategy per run, so N is 1 and the penalty is 0 however many
//! times it has tried the dataset. This view recomputes the score with the
//! data-mining N raised to `max(N, K)`, K being the dataset's current
//! effective trial count, and every other term unchanged.
//!
//! What this module deliberately does NOT do: change score-v1, write anything,
//! or feed a record, its digest, a ranking or a gate. It reads one stored score
//! breakdown and returns a number beside it. Weight and cap come from that
//! breakdown's own `config`, never from defaults, and the breakdown must
//! reproduce its own data-mining term and total before anything is derived.

use alpha_factor_forge::discovery_core::score::SCORE_FORMULA_VERSION;
use serde_json::{json, Map, Value};

pub const SEARCH_COST_VERSION: &str = "agent-search-cost-v1";
const DATA_MINING_ID: &str = "dataMining";

/// score-v1's `clamp01`, restated: this module must not depend on the score
/// engine's private helpers, and the tests check both agree. Kept literal, not
/// `f64::clamp`, which would return `-0.0` for `-0.0` where score-v1 gives `0.0`.
#[allow(clippy::manual_clamp)]
fn clamp01(value: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else if value >= 1.0 {
        1.0
    } else {
        value
    }
}

fn canonical_zero(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// score-v1's data-mining contribution `w × clamp01(log10(n) / cap)`.
pub fn data_mining_penalty(n: u64, weight: f64, cap_log10: f64) -> f64 {
    weight * clamp01((n as f64).log10() / cap_log10)
}

fn finite(value: &Value, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("score breakdown {path} must be a finite number"))
}

fn entries<'a>(breakdown: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], String> {
    breakdown
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("score breakdown {key} must be an array"))
}

/// The left-to-right sum score-v1 uses (`fold` from `0.0`), with the
/// data-mining entry's contribution replaced by `data_mining`.
fn total(entries: &[Value], key: &str, data_mining: Option<f64>) -> Result<f64, String> {
    entries
        .iter()
        .enumerate()
        .try_fold(0.0, |sum, (index, entry)| {
            let contribution = match data_mining {
                Some(value) if entry["id"] == DATA_MINING_ID => value,
                _ => finite(
                    &entry["contribution"],
                    &format!("{key}[{index}].contribution"),
                )?,
            };
            Ok(sum + contribution)
        })
}

/// The `search` block for one gate-passing score breakdown (§3.1), given the
/// dataset's current effective trial count `k`.
///
/// `scoreAtSearch` is score-v1 recomputed in its own summation order with the
/// data-mining term at `max(N, k)`. In exact arithmetic that is
/// `score − (searchPenalty − runPenalty)`; recomputing instead keeps it equal,
/// bit for bit, to what score-v1 itself would give for N = max(N, k), and to
/// `score` whenever k ≤ N.
pub fn search_cost(breakdown: &Value, k: u64) -> Result<Value, String> {
    let object = breakdown
        .as_object()
        .ok_or("score breakdown must be an object")?;
    if object.get("formulaVersion").and_then(Value::as_str) != Some(SCORE_FORMULA_VERSION) {
        return Err(format!(
            "score breakdown formulaVersion must be {SCORE_FORMULA_VERSION:?}"
        ));
    }
    let n = breakdown["testedCombinations"]["n"]
        .as_u64()
        .filter(|n| *n >= 1)
        .ok_or("score breakdown testedCombinations.n must be a positive integer")?;
    let weight = finite(
        &breakdown["config"]["weights"]["dataMining"],
        "config.weights.dataMining",
    )?;
    let cap = finite(
        &breakdown["config"]["caps"]["dataMiningLog10"],
        "config.caps.dataMiningLog10",
    )?;
    if cap <= 0.0 {
        return Err("score breakdown config.caps.dataMiningLog10 must be positive".into());
    }
    let score = finite(&breakdown["score"], "score")?;
    let components = entries(object, "components")?;
    let penalties = entries(object, "penalties")?;
    let mut data_mining = penalties
        .iter()
        .filter(|entry| entry["id"] == DATA_MINING_ID);
    let (Some(entry), None) = (data_mining.next(), data_mining.next()) else {
        return Err("score breakdown must carry exactly one dataMining penalty".into());
    };
    if finite(&entry["weight"], "dataMining.weight")? != weight {
        return Err("score breakdown dataMining weight differs from its config".into());
    }

    let run_penalty = data_mining_penalty(n, weight, cap);
    if finite(&entry["contribution"], "dataMining.contribution")? != run_penalty {
        return Err(format!(
            "score breakdown dataMining contribution does not reproduce w × clamp01(log10({n}) / cap)"
        ));
    }
    let positive = total(components, "components", None)?;
    if canonical_zero(positive - total(penalties, "penalties", None)?) != score {
        return Err("score breakdown total does not reproduce its contributions".into());
    }

    let search_penalty = data_mining_penalty(n.max(k), weight, cap);
    let score_at_search =
        canonical_zero(positive - total(penalties, "penalties", Some(search_penalty))?);
    if !score_at_search.is_finite() {
        return Err("the search-adjusted score is not finite".into());
    }
    Ok(json!({
        "version": SEARCH_COST_VERSION,
        "datasetTrialCount": k,
        "runTestedCombinations": n,
        "dataMiningWeight": weight,
        "runPenalty": run_penalty,
        "searchPenalty": search_penalty,
        "scoreAtSearch": score_at_search,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runtime::agent_cli::parse_stored_json;
    use alpha_factor_forge::discovery_core::score::{
        score_candidate, ParamsStrategyProjection, ScoreCandidateArgs, ScoreCandidateView,
        ScoreCapsOverride, ScoreConfigOverride, ScoreWeightsOverride,
    };
    use std::collections::BTreeMap;

    // Every breakdown here is a real score-v1 result from the engine, stored
    // and read back the way validation records are. The view is then checked
    // against the engine itself: scoring the same candidate with N = max(N, K)
    // must give `scoreAtSearch` bit for bit (§4 items 1 and 2).

    fn configs() -> Vec<(&'static str, Option<ScoreConfigOverride>)> {
        let weights = |data_mining| ScoreWeightsOverride {
            data_mining: Some(data_mining),
            ..ScoreWeightsOverride::default()
        };
        let caps = |data_mining_log10| ScoreCapsOverride {
            data_mining_log10: Some(data_mining_log10),
            ..ScoreCapsOverride::default()
        };
        vec![
            ("default", None),
            (
                "weight 0.5",
                Some(ScoreConfigOverride {
                    caps: None,
                    weights: Some(weights(0.5)),
                }),
            ),
            (
                "cap 2.5",
                Some(ScoreConfigOverride {
                    caps: Some(caps(2.5)),
                    weights: None,
                }),
            ),
            (
                "weight 2, cap 3",
                Some(ScoreConfigOverride {
                    caps: Some(caps(3.0)),
                    weights: Some(weights(2.0)),
                }),
            ),
            (
                "weight 0",
                Some(ScoreConfigOverride {
                    caps: None,
                    weights: Some(weights(0.0)),
                }),
            ),
        ]
    }

    /// score-v1 for one fixed candidate, with `n` tested combinations, as a
    /// stored record document carries it (also used by the workspace tests).
    pub(crate) fn engine(n: u64, config: Option<&ScoreConfigOverride>) -> Value {
        let monthly: BTreeMap<String, f64> = [
            ("2024-01", 0.031),
            ("2024-02", -0.012),
            ("2024-03", 0.047),
            ("2024-04", 0.004),
            ("2024-05", -0.021),
            ("2024-06", 0.018),
        ]
        .into_iter()
        .map(|(month, value)| (month.to_owned(), value))
        .collect();
        let strategy = ParamsStrategyProjection {
            entry_sig: "macdCrossUp".into(),
            exit_sig: "macdCrossDown".into(),
            sl_pct: 2.0,
            tp_pct: 5.0,
        };
        let breakdown = score_candidate(&ScoreCandidateArgs {
            candidate: ScoreCandidateView {
                cagr: 0.37,
                sortino: 1.9,
                calmar: 2.3,
                profit_factor: 1.7,
                turnover: 0.013,
                monthly_returns: &monthly,
                closed_trade_count: 12,
                total_bars: 900,
            },
            strategy: &strategy,
            tested_combinations: n as f64,
            config,
        })
        .expect("a valid score");
        // Stored as text and read back, as a validation record document is.
        parse_stored_json(&serde_json::to_string(&breakdown).unwrap()).unwrap()
    }

    fn number(value: &Value) -> f64 {
        value.as_f64().unwrap()
    }

    fn view(breakdown: &Value, k: u64) -> Value {
        search_cost(breakdown, k).unwrap_or_else(|error| panic!("{error}: {breakdown}"))
    }

    #[test]
    fn the_restated_helpers_match_score_v1() {
        // `data_mining_penalty` must be the engine's own term for every N,
        // including both clamp edges.
        for (label, config) in configs() {
            for n in [1, 2, 9, 10, 99, 316, 9_999, 10_000, 10_001, 1_000_000] {
                let stored = engine(n, config.as_ref());
                let entry = &stored["penalties"][2];
                assert_eq!(entry["id"], DATA_MINING_ID);
                let expected = data_mining_penalty(
                    n,
                    number(&stored["config"]["weights"]["dataMining"]),
                    number(&stored["config"]["caps"]["dataMiningLog10"]),
                );
                assert_eq!(
                    number(&entry["contribution"]).to_bits(),
                    expected.to_bits(),
                    "{label} n={n}"
                );
            }
        }
    }

    #[test]
    fn a_count_at_or_below_the_runs_own_n_changes_nothing() {
        for (label, config) in configs() {
            for n in [1, 7, 10_000, 20_000] {
                let stored = engine(n, config.as_ref());
                for k in [0, 1, n / 2, n] {
                    let search = view(&stored, k);
                    assert_eq!(search["datasetTrialCount"], k);
                    assert_eq!(search["runTestedCombinations"], n);
                    assert_eq!(
                        search["runPenalty"], stored["penalties"][2]["contribution"],
                        "{label}"
                    );
                    assert_eq!(
                        search["searchPenalty"], search["runPenalty"],
                        "{label} n={n} k={k}"
                    );
                    assert_eq!(
                        number(&search["scoreAtSearch"]).to_bits(),
                        number(&stored["score"]).to_bits(),
                        "{label} n={n} k={k}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_view_is_score_v1_rescored_with_n_raised_to_the_trial_count() {
        for (label, config) in configs() {
            let weight = number(&engine(1, config.as_ref())["config"]["weights"]["dataMining"]);
            let cap = number(&engine(1, config.as_ref())["config"]["caps"]["dataMiningLog10"]);
            for n in [1, 3] {
                let stored = engine(n, config.as_ref());
                let score = number(&stored["score"]);
                for k in [2, 10, 50, 100, 9_999, 10_000, 10_001, 100_000, 1_000_000] {
                    let search = view(&stored, k);
                    let at = n.max(k);
                    let rescored = number(&engine(at, config.as_ref())["score"]);
                    assert_eq!(
                        number(&search["scoreAtSearch"]).to_bits(),
                        rescored.to_bits(),
                        "{label} n={n} k={k}: the engine's own score at N = {at}"
                    );
                    assert_eq!(
                        search["dataMiningWeight"], weight,
                        "{label}: the record's own weight"
                    );
                    let independent = weight * ((at as f64).log10() / cap).clamp(0.0, 1.0);
                    assert_eq!(
                        number(&search["searchPenalty"]),
                        independent,
                        "{label} n={n} k={k}"
                    );
                    // Linear in the penalty: equal to the subtraction form up
                    // to the rounding of one extra operation.
                    let run = number(&search["runPenalty"]);
                    let linear = score - (independent - run);
                    assert!(
                        (number(&search["scoreAtSearch"]) - linear).abs() <= 1e-12,
                        "{label} n={n} k={k}"
                    );
                    if weight > 0.0 && k > n {
                        assert!(
                            number(&search["scoreAtSearch"]) < score,
                            "{label} n={n} k={k}: more trials cost"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn default_weights_give_the_designed_penalties() {
        // §4 item 1: K = 10, 100, 10⁴, 10⁵ under the frozen agent profile
        // (w = 1, cap = 4): a quarter, a half, then the full penalty, clamped.
        let stored = engine(1, None);
        let score = number(&stored["score"]);
        for (k, penalty) in [(10, 0.25), (100, 0.5), (10_000, 1.0), (100_000, 1.0)] {
            let search = view(&stored, k);
            assert_eq!(search["version"], SEARCH_COST_VERSION);
            assert_eq!(search["runPenalty"], 0.0);
            assert_eq!(number(&search["searchPenalty"]), penalty, "k={k}");
            assert!(
                (number(&search["scoreAtSearch"]) - (score - penalty)).abs() <= 1e-12,
                "k={k}"
            );
        }
    }

    #[test]
    fn a_breakdown_that_does_not_reproduce_itself_is_refused() {
        let stored = engine(3, None);
        let refused = |edit: &dyn Fn(&mut Value)| {
            let mut changed = stored.clone();
            edit(&mut changed);
            search_cost(&changed, 50).expect_err(&changed.to_string())
        };
        let nudge = |value: &mut Value| *value = json!(number(value) + 1e-9);
        assert!(refused(&|b| nudge(&mut b["penalties"][2]["contribution"]))
            .contains("does not reproduce"));
        assert!(refused(&|b| nudge(&mut b["score"])).contains("total"));
        assert!(refused(&|b| nudge(&mut b["components"][0]["contribution"])).contains("total"));
        assert!(refused(&|b| b["config"]["weights"]["dataMining"] = json!(0.5)).contains("weight"));
        assert!(
            refused(&|b| b["config"]["caps"]["dataMiningLog10"] = json!(3.0))
                .contains("does not reproduce")
        );
        assert!(
            refused(&|b| b["config"]["caps"]["dataMiningLog10"] = json!(0.0)).contains("positive")
        );
        assert!(
            refused(&|b| b["testedCombinations"]["n"] = json!(30)).contains("does not reproduce")
        );
        assert!(refused(&|b| b["testedCombinations"]["n"] = json!(0)).contains("positive integer"));
        assert!(refused(&|b| b["formulaVersion"] = json!("score-v2")).contains("formulaVersion"));
        assert!(refused(&|b| b["penalties"][2]["id"] = json!("turnover")).contains("exactly one"));
        assert!(refused(&|b| {
            let copy = b["penalties"][2].clone();
            b["penalties"].as_array_mut().unwrap().push(copy);
        })
        .contains("exactly one"));
        assert!(refused(&|b| b["components"] = json!({})).contains("array"));
        assert!(refused(&|b| *b = Value::Null).contains("object"));
    }
}

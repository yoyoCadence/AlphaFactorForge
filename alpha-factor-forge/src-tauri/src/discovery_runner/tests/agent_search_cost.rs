//! SCORE-AGENT-001: the search cost view (`agent-search-cost-v1`) over a REAL
//! file-based workspace — the acceptance criteria of
//! docs/plans/score-agent-001-v1.md §4. The pure formula is tested next to
//! it, in `runtime::agent_search_cost`.
//!
//! The fixture candles never pass the default gate (it needs 30 Validation
//! trades), so the gate-passing cases store a real score-v1 breakdown in the
//! run's own record, as a passing candidate's record would carry it.
use super::agent_cli::{call, ok, workspace_with_dataset};
use super::agent_evaluation::{
    count, database, digest, evaluate, has_key, imported_dataset, saved_strategy,
};
use super::*;
use crate::runtime::agent_cli::{parse_stored_json, EXIT_REFUSED};
use crate::runtime::agent_search_cost::{tests::engine, SEARCH_COST_VERSION};
use alpha_factor_forge::discovery_core::score::{
    ScoreCapsOverride, ScoreConfigOverride, ScoreWeightsOverride,
};

/// Not the agent profile's defaults (w = 1, cap = 4): the view must take
/// both from the record's own breakdown.
const CONFIG: ScoreConfigOverride = ScoreConfigOverride {
    caps: Some(ScoreCapsOverride {
        cagr: None,
        sortino: None,
        calmar: None,
        profit_factor: None,
        consistency_sigma_scale: None,
        complexity_units: None,
        turnover: None,
        data_mining_log10: Some(3.0),
    }),
    weights: Some(ScoreWeightsOverride {
        cagr: None,
        sortino: None,
        calmar: None,
        regime: None,
        profit_factor: None,
        consistency: None,
        complexity: None,
        turnover: None,
        data_mining: Some(0.5),
    }),
};

fn breakdown(n: u64) -> Value {
    engine(n, Some(&CONFIG))
}

fn score_at(n: u64) -> f64 {
    breakdown(n)["score"].as_f64().unwrap()
}

fn search_cost(dir: &std::path::Path, record_id: i64) -> Value {
    ok(
        dir,
        "evaluation.searchCost",
        json!({ "validationRecordId": record_id }),
    )
}

fn refusal(dir: &std::path::Path, payload: Value) -> Value {
    let (output, _) = call(dir, "evaluation.searchCost", payload.clone(), None);
    assert_eq!(
        output.exit_code, EXIT_REFUSED,
        "{payload}: {}",
        output.document
    );
    assert!(output.document.get("result").is_none());
    output.document["error"].clone()
}

fn stored_document(conn: &rusqlite::Connection, record_id: i64) -> Value {
    let text: String = conn
        .query_row(
            "SELECT record_json FROM validation_records WHERE id = ?1",
            [record_id],
            |row| row.get(0),
        )
        .unwrap();
    parse_stored_json(&text).unwrap()
}

/// `document` as the record of a candidate that passed the gate with `score`.
fn passing(mut document: Value, score: &Value) -> Value {
    document["gatePassed"] = json!(true);
    document["gate"]["pass"] = json!(true);
    document["contracts"]["score"] = json!("score-v1");
    document["score"] = score.clone();
    document
}

fn insert(
    conn: &rusqlite::Connection,
    model: i64,
    gate_passed: bool,
    score: Option<f64>,
    document: &Value,
) -> i64 {
    conn.execute(
        "INSERT INTO validation_records (strategy_id, dataset_id, record_version, gate_passed, score, record_json)
         SELECT strategy_id, dataset_id, record_version, ?2, ?3, ?4 FROM validation_records WHERE id = ?1",
        rusqlite::params![model, gate_passed, score, document.to_string()],
    )
    .unwrap();
    conn.last_insert_rowid()
}

#[test]
fn a_failing_gate_has_no_search_cost_and_the_record_never_carries_one() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, _) = imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, _) = saved_strategy(&dir);
    let result = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        "eval-1",
    )["result"]
        .clone();
    assert_eq!(result["outcome"]["gatePassed"], false, "the fixture fails");
    assert!(result["search"].is_null(), "D3: no score, no search cost");
    // §3.2: never in the reproducibility record.
    let record = &result["record"];
    assert!(
        !has_key(record, &["search", "scoreAtSearch", "searchPenalty"]),
        "{record}"
    );
    assert_eq!(record["outcomeDigest"], digest(&record["outcome"]));

    let record_id = result["outcome"]["validationRecordId"].as_i64().unwrap();
    assert_eq!(
        search_cost(&dir, record_id),
        json!({
            "validationRecordId": record_id,
            "datasetId": dataset_id,
            "gatePassed": false,
            "score": null,
            "search": null,
        })
    );
}

#[test]
fn the_search_cost_is_the_score_at_the_datasets_current_trial_count() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, _) = imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, strategy_hash) = saved_strategy(&dir);
    let payload = json!({ "strategyId": strategy_id, "datasetId": dataset_id });
    let first = evaluate(&dir, payload.clone(), "eval-1")["result"].clone();
    let record_id = first["outcome"]["validationRecordId"].as_i64().unwrap();

    // The run's own record now carries a passing candidate's score-v1
    // breakdown (N = 1, w = 0.5, cap = 3).
    let scored = breakdown(1);
    let score = scored["score"].as_f64().unwrap();
    let conn = database(&dir);
    let document = passing(stored_document(&conn, record_id), &scored);
    conn.execute(
        "UPDATE validation_records SET gate_passed = 1, score = ?2, record_json = ?3 WHERE id = ?1",
        rusqlite::params![record_id, score, document.to_string()],
    )
    .unwrap();
    drop(conn);

    // One trial: nothing to charge beyond the run's own N.
    let replay = evaluate(&dir, payload.clone(), "eval-1")["result"].clone();
    assert_eq!(replay["runId"], first["runId"], "a replay, not a new run");
    assert_eq!(replay["outcome"]["score"], score);
    let search = &replay["search"];
    assert_eq!(
        *search,
        json!({
            "version": SEARCH_COST_VERSION,
            "datasetTrialCount": 1,
            "runTestedCombinations": 1,
            "dataMiningWeight": 0.5,
            "runPenalty": 0.0,
            "searchPenalty": 0.0,
            "scoreAtSearch": score,
        })
    );
    // §3.2 / §4 item 4: beside the record, never inside it; the record and
    // its digest are what they were without it.
    let record = &replay["record"];
    assert!(
        !has_key(record, &["search", "scoreAtSearch", "searchPenalty"]),
        "{record}"
    );
    assert_eq!(record["outcome"]["score"], score);
    assert_eq!(record["outcomeDigest"], digest(&record["outcome"]));
    assert_eq!(record["trials"], json!({ "datasetTrialCount": 1 }));
    assert_eq!(
        search_cost(&dir, record_id),
        json!({
            "validationRecordId": record_id,
            "datasetId": dataset_id,
            "gatePassed": true,
            "score": score,
            "search": search,
        })
    );

    // §4 item 3: K is read when asked. A second evaluation makes it 2, and
    // both the replay and searchCost now charge the first record for it.
    let seed = crate::runtime::agent_cli::evaluation_root_seed(
        &strategy_hash,
        first["dataset"]["datasetHash"].as_str().unwrap(),
    );
    evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id, "rootSeed": seed.wrapping_add(1) }),
        "eval-2",
    );
    let at_two = search_cost(&dir, record_id)["search"].clone();
    assert_eq!(at_two["datasetTrialCount"], 2);
    assert_eq!(at_two["dataMiningWeight"], 0.5, "the record's own weight");
    assert_eq!(at_two["searchPenalty"], 0.5 * (2f64.log10() / 3.0));
    assert_eq!(
        at_two["scoreAtSearch"].as_f64().unwrap().to_bits(),
        score_at(2).to_bits(),
        "score-v1 itself at N = 2"
    );
    assert!(at_two["scoreAtSearch"].as_f64().unwrap() < score);
    let replayed = evaluate(&dir, payload.clone(), "eval-1")["result"].clone();
    assert_eq!(replayed["search"], at_two);
    assert_eq!(replayed["trials"]["datasetTrialCount"], 2);
    // Only the record's audit count moved; its outcome and digest did not.
    assert_eq!(replayed["record"]["outcome"], record["outcome"]);
    assert_eq!(replayed["record"]["outcomeDigest"], record["outcomeDigest"]);
    assert_eq!(
        replayed["record"]["trials"],
        json!({ "datasetTrialCount": 2 })
    );

    evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id, "rootSeed": seed.wrapping_add(2) }),
        "eval-3",
    );
    let at_three = search_cost(&dir, record_id)["search"].clone();
    assert_eq!(at_three["datasetTrialCount"], 3);
    assert_eq!(
        at_three["scoreAtSearch"].as_f64().unwrap().to_bits(),
        score_at(3).to_bits()
    );

    // K is per dataset: trials elsewhere do not charge this record.
    let (other, _) = imported_dataset(&dir, &alternating_candles(240, 1_700_000_000_000));
    evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": other }),
        "eval-other",
    );
    assert_eq!(search_cost(&dir, record_id)["search"], at_three);

    // A record no run wrote (a desktop assessment) is measured the same way,
    // from its own breakdown and its dataset's count.
    let conn = database(&dir);
    let manual = insert(
        &conn,
        record_id,
        true,
        Some(score_at(7)),
        &passing(document, &breakdown(7)),
    );
    drop(conn);
    let measured = search_cost(&dir, manual);
    assert_eq!(measured["score"], score_at(7));
    assert_eq!(measured["search"]["datasetTrialCount"], 3);
    assert_eq!(measured["search"]["runTestedCombinations"], 7);
    assert_eq!(
        measured["search"]["scoreAtSearch"]
            .as_f64()
            .unwrap()
            .to_bits(),
        score_at(7).to_bits(),
        "K = 3 is below the record's own N = 7"
    );
}

#[test]
fn search_cost_refuses_what_it_cannot_derive_exactly() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, _) = imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, _) = saved_strategy(&dir);
    let result = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        "eval-1",
    )["result"]
        .clone();
    let record_id = result["outcome"]["validationRecordId"].as_i64().unwrap();
    let conn = database(&dir);
    let failing = stored_document(&conn, record_id);
    let scored = breakdown(1);
    let score = scored["score"].as_f64().unwrap();
    let good = passing(failing.clone(), &scored);

    let mut tampered = scored.clone();
    tampered["penalties"][2]["contribution"] = json!(0.25);
    let mut leaking = good.clone();
    leaking["testMetrics"] = leaking["validationMetrics"].clone();
    let mut failing_with_score = failing.clone();
    failing_with_score["score"] = scored.clone();
    let cases = [
        (
            insert(&conn, record_id, true, Some(score + 1.0), &good),
            "disagree",
        ),
        (
            insert(&conn, record_id, false, None, &failing_with_score),
            "disagree",
        ),
        (
            insert(
                &conn,
                record_id,
                true,
                Some(score),
                &passing(failing.clone(), &tampered),
            ),
            "does not reproduce",
        ),
        (insert(&conn, record_id, true, Some(score), &leaking), "B7"),
    ];
    let records = count(&conn, "validation_records");
    drop(conn);
    for (id, why) in cases {
        let error = refusal(&dir, json!({ "validationRecordId": id }));
        assert_eq!(error["code"], "Validation", "{id}");
        assert!(
            error["message"].as_str().unwrap().contains(why),
            "{id}: {error}"
        );
    }
    assert_eq!(
        refusal(&dir, json!({ "validationRecordId": 99_999 }))["code"],
        "NotFound"
    );
    for payload in [
        json!({}),
        json!({ "validationRecordId": 0 }),
        json!({ "validationRecordId": record_id, "datasetTrialCount": 1 }),
    ] {
        assert_eq!(
            refusal(&dir, payload.clone())["code"],
            "Validation",
            "{payload}"
        );
    }
    // Reading is free: no record, run or trial came from any of it.
    assert_eq!(count(&database(&dir), "validation_records"), records);
    assert_eq!(count(&database(&dir), "discovery_runs"), 1);
    let replay = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        "eval-1",
    );
    assert_eq!(replay["result"]["trials"]["datasetTrialCount"], 1);
}

//! AGENT-API-6a: research history, result detail and campaign reads through
//! `call` over a REAL file-based workspace, with the B1/B7 allowlists.
use super::agent_cli::{call, ok, workspace_with_dataset};
use super::agent_evaluation::{
    count, database, evaluate, has_key, imported_dataset, saved_strategy,
};
use super::*;
use crate::runtime::agent_cli::{self as cli, EXIT_REFUSED};

const DECLARATION: &str =
    include_str!("../../../../fixtures/rs-core/research-campaign-declaration-v1.json");

fn refused(dir: &std::path::Path, command: &str, payload: Value) -> Value {
    let (output, _) = call(dir, command, payload.clone(), None);
    assert_eq!(
        output.exit_code, EXIT_REFUSED,
        "{command} {payload}: {}",
        output.document
    );
    assert!(output.document.get("result").is_none());
    output.document["error"].clone()
}

/// A workspace with one completed agent evaluation: (guard, dir, its result).
fn evaluated() -> (super::agent_cli::TempDir, std::path::PathBuf, Value) {
    let (guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, _) = imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, _) = saved_strategy(&dir);
    let result = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        "history",
    )["result"]
        .clone();
    (guard, dir, result)
}

#[test]
fn an_agent_reads_the_history_and_result_detail_of_its_evaluation() {
    let (_guard, dir, evaluation) = evaluated();
    let run_id = evaluation["runId"].as_i64().unwrap();
    let outcome = &evaluation["outcome"];

    let listed = ok(
        &dir,
        "research.attempt.list",
        json!({ "discoveryRunId": run_id }),
    );
    let attempts = listed["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 1);
    let attempt = &attempts[0];
    assert_eq!(attempt["status"], "completed");
    assert_eq!(attempt["discoveryRunId"], run_id);
    assert_eq!(
        attempt["strategyId"],
        evaluation["evaluatedStrategy"]["strategyId"]
    );
    assert_eq!(
        attempt["outcome"]["recordId"],
        outcome["validationRecordId"]
    );
    let attempt_id = attempt["id"].as_i64().unwrap();
    for filter in [
        json!({}),
        json!({ "strategyId": attempt["strategyId"] }),
        json!({ "datasetId": attempt["datasetId"], "limit": 1 }),
        json!({ "hypothesisId": attempt["hypothesisId"] }),
    ] {
        let ids: Vec<i64> = ok(&dir, "research.attempt.list", filter.clone())["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, [attempt_id], "{filter}");
    }
    assert_eq!(
        ok(
            &dir,
            "research.attempt.list",
            json!({ "discoveryRunId": run_id + 1 })
        )["attempts"],
        json!([])
    );

    let detail = ok(
        &dir,
        "research.attempt.get",
        json!({ "attemptId": attempt_id }),
    );
    assert_eq!(detail["attempt"], *attempt);
    assert_eq!(detail["hypothesis"]["id"], attempt["hypothesisId"]);
    assert!(detail["resultError"].is_null(), "{detail}");
    let result = &detail["result"];
    assert_eq!(result["version"], "candidate-result-v1");
    assert_eq!(result["runId"], run_id);
    let record = ok(
        &dir,
        "validation.get",
        json!({ "validationRecordId": outcome["validationRecordId"] }),
    )["record"]
        .clone();
    let embedded: Value =
        serde_json::from_str(result["record"]["record_json"].as_str().unwrap()).unwrap();
    assert_eq!(embedded, record, "the artifact holds the run's own record");
    assert!(
        result["record"]["id"].is_null(),
        "written before the record row existed"
    );
    assert_eq!(result["record"]["gate_passed"], outcome["gatePassed"]);
    assert!(cli::check_artifact_keys(attempt_id, result).is_ok());
    assert!(
        !has_key(result, &["test", "full", "testMetrics", "fullMetrics"]),
        "{result}"
    );

    let hypotheses =
        ok(&dir, "research.hypothesis.list", json!({ "limit": 5 }))["hypotheses"].clone();
    assert!(hypotheses
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == attempt["hypothesisId"]));

    // result.get: each segment's summary with its trades.
    for (key, segment) in [
        ("trainSummaryId", "train"),
        ("validationSummaryId", "validation"),
    ] {
        let summary_id = attempt["outcome"][key].as_i64().unwrap();
        let got = ok(&dir, "result.get", json!({ "summaryId": summary_id }));
        assert_eq!(got["summary"]["summaryId"], summary_id);
        assert_eq!(got["summary"]["segment"], segment);
        let trades = got["trades"].as_array().unwrap();
        assert_eq!(
            trades.len() as i64,
            got["summary"]["metrics"]["tradeCount"].as_i64().unwrap(),
            "{segment}"
        );
        assert_eq!(
            result[segment]["trades"].as_array().unwrap().len(),
            trades.len()
        );
        if let Some(trade) = trades.first() {
            assert!(
                trade["entryTime"].is_i64() && trade["pnlPct"].is_number(),
                "{trade}"
            );
        }
    }
    let listed = ok(&dir, "result.list", json!({ "limit": 200 }))["summaries"].clone();
    for row in listed.as_array().unwrap() {
        let got = ok(&dir, "result.get", json!({ "summaryId": row["summaryId"] }));
        assert_eq!(got["summary"], *row, "result.get and result.list agree");
    }

    // B1: a Test or full summary exists in the database but is never read.
    let conn = database(&dir);
    let mut ids = Vec::new();
    for segment in ["test", "full"] {
        conn.execute(
            "INSERT INTO backtest_summary (strategy_id, dataset_id, segment, start_time, end_time, net_return)
             VALUES (?1, ?2, ?3, 0, 1, 0.5)",
            rusqlite::params![attempt["strategyId"].as_i64(), attempt["datasetId"].as_i64(), segment],
        )
        .unwrap();
        ids.push(conn.last_insert_rowid());
    }
    drop(conn);
    for id in ids {
        let error = refused(&dir, "result.get", json!({ "summaryId": id }));
        assert_eq!(error["code"], "Validation");
        assert!(error["message"].as_str().unwrap().contains("B1"), "{error}");
    }
    assert_eq!(
        refused(&dir, "result.get", json!({ "summaryId": 99_999 }))["code"],
        "NotFound"
    );
    assert_eq!(
        refused(&dir, "research.attempt.get", json!({ "attemptId": 99_999 }))["code"],
        "NotFound"
    );
    for (command, payload) in [
        ("result.get", json!({})),
        ("result.get", json!({ "summaryId": 1, "segment": "test" })),
        ("research.attempt.list", json!({ "limit": 501 })),
        ("research.attempt.list", json!({ "runId": 1 })),
        ("research.attempt.get", json!({ "attemptId": "1" })),
        ("research.hypothesis.list", json!({ "limit": 0 })),
    ] {
        assert_eq!(
            refused(&dir, command, payload.clone())["code"],
            "Validation",
            "{command} {payload}"
        );
    }
}

#[test]
fn history_rows_outside_the_allowlist_are_refused_whole() {
    let (_guard, dir, evaluation) = evaluated();
    let run_id = evaluation["runId"].as_i64().unwrap();
    let attempt = ok(
        &dir,
        "research.attempt.list",
        json!({ "discoveryRunId": run_id }),
    )["attempts"][0]
        .clone();
    let attempt_id = attempt["id"].as_i64().unwrap();
    let document = ok(
        &dir,
        "research.attempt.get",
        json!({ "attemptId": attempt_id }),
    )["result"]
        .clone();

    // The allowlist itself: the real document passes; any foreign key at the
    // top level, inside a segment or inside the embedded record is refused.
    for (path, key) in [
        ("", "testSummary"),
        ("", "full"),
        ("train", "testTrades"),
        ("validation", "test"),
        ("record", "test_metrics"),
    ] {
        let mut leaking = document.clone();
        let target = if path.is_empty() {
            &mut leaking
        } else {
            &mut leaking[path]
        };
        target[key] = json!({});
        assert!(
            cli::check_artifact_keys(attempt_id, &leaking).is_err(),
            "{path}.{key}"
        );
    }
    // Inside the embedded record document too.
    let mut inner: Value =
        serde_json::from_str(document["record"]["record_json"].as_str().unwrap()).unwrap();
    inner["testMetrics"] = inner["validationMetrics"].clone();
    let mut leaking = document.clone();
    leaking["record"]["record_json"] = json!(inner.to_string());
    let error = cli::check_artifact_keys(attempt_id, &leaking).unwrap_err();
    assert!(
        error.message.contains("testMetrics") && error.message.contains("B7"),
        "{}",
        error.message
    );

    // End to end: a stored artifact carrying Test data, and an attempt whose
    // outcome carries Test metrics, are refused, never filtered.
    let mut leaking = document.clone();
    leaking["test"] = json!({ "summary": {}, "trades": [] });
    let store = crate::research::artifacts::ArtifactStore::in_data_dir(&dir);
    let reference = store
        .put("candidate-result-v1", leaking.to_string().as_bytes())
        .unwrap();
    let conn = database(&dir);
    let artifact_id = crate::research::history::insert_artifact(&conn, &reference).unwrap();
    let insert = |key: &str, outcome: &str, artifact: Option<i64>| {
        conn.execute(
            "INSERT INTO research_attempts (attempt_key, hypothesis_id, strategy_id, dataset_id, status,
                                            input_fingerprint_json, engine_fingerprint_json, outcome_json,
                                            result_artifact_id)
             VALUES (?1, ?2, ?3, ?4, 'completed', '{}', '{}', ?5, ?6)",
            rusqlite::params![key, attempt["hypothesisId"].as_i64(), attempt["strategyId"].as_i64(), attempt["datasetId"].as_i64(), outcome, artifact],
        )
        .unwrap();
        conn.last_insert_rowid()
    };
    let leaking_artifact = insert("leaking-artifact", r#"{"recordId":1}"#, Some(artifact_id));
    let error = refused(
        &dir,
        "research.attempt.get",
        json!({ "attemptId": leaking_artifact }),
    );
    assert_eq!(error["code"], "Validation");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("\"test\"") && message.contains("B1"),
        "{message}"
    );

    let leaking_outcome = insert(
        "leaking-outcome",
        r#"{"testMetrics":{"netReturn":1}}"#,
        None,
    );
    drop(conn);
    let error = refused(
        &dir,
        "research.attempt.get",
        json!({ "attemptId": leaking_outcome }),
    );
    assert!(
        error["message"].as_str().unwrap().contains("testMetrics"),
        "{error}"
    );
    let error = refused(&dir, "research.attempt.list", json!({}));
    assert!(
        error["message"].as_str().unwrap().contains("testMetrics"),
        "{error}"
    );
    // Rows that pass are still listed when the filter leaves the bad one out.
    assert_eq!(
        ok(
            &dir,
            "research.attempt.list",
            json!({ "discoveryRunId": run_id })
        )["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        count(&database(&dir), "research_attempts"),
        3,
        "reads changed nothing"
    );
}

#[test]
fn campaign_reads_preview_list_and_admission_without_writing() {
    let (_guard, dir, evaluation) = evaluated();
    let declaration: Value = serde_json::from_str(DECLARATION).unwrap();
    let expected = alpha_factor_forge::discovery_core::campaign::freeze_campaign(&declaration)
        .unwrap()
        .campaign_id()
        .to_string();

    assert_eq!(ok(&dir, "campaign.list", json!({}))["campaigns"], json!([]));
    let preview = ok(
        &dir,
        "campaign.preview",
        json!({ "declaration": declaration }),
    );
    assert_eq!(preview["campaignId"], expected);
    let instruments = preview["instruments"].as_array().unwrap();
    assert!(!instruments.is_empty());
    for instrument in instruments {
        assert_eq!(instrument["resolved"], false, "{instrument}");
        assert!(
            instrument["error"].as_str().unwrap().contains("snapshot"),
            "{instrument}"
        );
    }
    assert_eq!(
        count(&database(&dir), "research_campaigns"),
        0,
        "a preview stores nothing"
    );
    assert_eq!(
        refused(&dir, "campaign.preview", json!({ "declaration": {} }))["code"],
        "Validation"
    );
    assert_eq!(
        refused(&dir, "campaign.preview", json!({}))["code"],
        "Validation"
    );

    // Freezing (a dispatcher write) makes it listable.
    let (frozen, _) = call(
        &dir,
        "campaign.freeze",
        json!({ "declaration": declaration }),
        Some("freeze"),
    );
    assert_eq!(
        frozen.document["result"]["campaignId"], expected,
        "{}",
        frozen.document
    );
    let campaigns = ok(&dir, "campaign.list", json!({}))["campaigns"].clone();
    assert_eq!(campaigns.as_array().unwrap().len(), 1);
    assert_eq!(campaigns[0]["campaignId"], expected);
    assert_eq!(campaigns[0]["status"], "valid");
    assert_eq!(campaigns[0]["runs"], json!([]));

    // An agent evaluation is not campaign-bound.
    assert!(ok(
        &dir,
        "campaign.admission",
        json!({ "runId": evaluation["runId"] })
    )["admission"]
        .is_null());
    assert!(ok(&dir, "campaign.admission", json!({ "runId": 99_999 }))["admission"].is_null());
    assert_eq!(
        refused(&dir, "campaign.admission", json!({ "runId": 0 }))["code"],
        "Validation"
    );
}

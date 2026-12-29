//! AGENT-API-5: `evaluation.run` and the result queries over a REAL
//! file-based workspace — the acceptance criteria of
//! docs/plans/agent-api-evaluation-v1.md §6.
use super::agent_cli::{call, import_payload, ok, params_strategy, workspace_with_dataset};
use super::*;
use crate::db::ownership::HolderKind;
use crate::runtime::agent_cli::{self as cli, EXIT_REFUSED};
use crate::runtime::open_workspace;
use alpha_factor_forge::discovery_core::gate::DEFAULT_GATE_CONFIG;

pub(super) fn imported_dataset(dir: &std::path::Path, candles: &[Candle]) -> (i64, String) {
    let imported = ok(dir, "dataset.import", import_payload(candles));
    (
        imported["datasetId"].as_i64().unwrap(),
        imported["datasetHash"].as_str().unwrap().to_owned(),
    )
}

pub(super) fn saved_strategy(dir: &std::path::Path) -> (i64, String) {
    let saved = ok(
        dir,
        "strategy.save",
        json!({ "name": "agent evaluation", "strategy": params_strategy() }),
    );
    (
        saved["strategyId"].as_i64().unwrap(),
        saved["strategyHash"].as_str().unwrap().to_owned(),
    )
}

pub(super) fn evaluate(dir: &std::path::Path, payload: Value, request_id: &str) -> Value {
    let (output, progress) = call(dir, "evaluation.run", payload, Some(request_id));
    assert_eq!(output.exit_code, cli::EXIT_OK, "{}", output.document);
    let run_id = output.document["result"]["runId"].as_i64().unwrap();
    assert!(progress.contains(&format!("run {run_id}: ")), "{progress}");
    output.document
}

fn refusal(dir: &std::path::Path, payload: Value) -> Value {
    let (output, _) = call(dir, "evaluation.run", payload.clone(), Some("refused"));
    assert_eq!(
        output.exit_code, EXIT_REFUSED,
        "{payload}: {}",
        output.document
    );
    output.document["error"].clone()
}

/// Any object key, at any depth, named one of `keys`.
pub(super) fn has_key(value: &Value, keys: &[&str]) -> bool {
    match value {
        Value::Object(object) => object
            .iter()
            .any(|(key, value)| keys.contains(&key.as_str()) || has_key(value, keys)),
        Value::Array(items) => items.iter().any(|item| has_key(item, keys)),
        _ => false,
    }
}

pub(super) fn digest(outcome: &Value) -> String {
    use sha2::{Digest, Sha256};
    let encoded = crate::identity::canonical_bytes(outcome).unwrap();
    format!("sha256:{}", hex::encode(Sha256::digest(encoded)))
}

pub(super) fn database(dir: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join(crate::db::DB_FILE_NAME)).unwrap()
}

pub(super) fn count(conn: &rusqlite::Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn an_evaluation_reads_its_own_runs_outcome_counts_the_trial_and_replays_by_request_id() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, dataset_hash) =
        imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, strategy_hash) = saved_strategy(&dir);
    let payload = json!({ "strategyId": strategy_id, "datasetId": dataset_id });

    let first = evaluate(&dir, payload.clone(), "eval-1");
    assert_eq!(first["requestId"], "eval-1");
    assert_eq!(first["finalRun"]["status"], "completed", "the call waited");
    let result = &first["result"];
    assert_eq!(result["status"], "completed");
    let run_id = result["runId"].as_i64().unwrap();
    assert_eq!(
        result["dataset"],
        json!({ "datasetId": dataset_id, "datasetHash": dataset_hash })
    );
    assert_eq!(
        result["sourceStrategy"],
        json!({ "strategyId": strategy_id, "strategyHash": strategy_hash })
    );
    // E3: the runner evaluates its own unmarked copy of the strategy.
    let evaluated_hash = result["evaluatedStrategy"]["strategyHash"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(evaluated_hash, strategy_hash);
    assert_ne!(result["evaluatedStrategy"]["strategyId"], strategy_id);

    // E4: the outcome is the record THIS run's attempt links to.
    let linked: i64 = database(&dir)
        .query_row(
            "SELECT json_extract(outcome_json, '$.recordId') FROM research_attempts
              WHERE discovery_run_id = ?1",
            [run_id],
            |row| row.get(0),
        )
        .unwrap();
    let outcome = &result["outcome"];
    assert_eq!(outcome["validationRecordId"], linked);
    let stored = ok(
        &dir,
        "validation.get",
        json!({ "validationRecordId": linked }),
    );
    assert_eq!(outcome["train"], stored["record"]["trainMetrics"]);
    assert_eq!(outcome["validation"], stored["record"]["validationMetrics"]);
    assert_eq!(outcome["gatePassed"], stored["gatePassed"]);
    assert_eq!(outcome["score"], stored["score"]);
    assert_eq!(
        outcome["gatePassed"] == false,
        outcome["score"].is_null(),
        "D3: a failing gate has no score"
    );
    assert!(
        outcome["train"]["values"]["tradeCount"].is_number(),
        "{outcome}"
    );
    // B1: no Test or full-range evidence anywhere in the answer.
    assert!(
        !has_key(result, &["test", "full", "testMetrics", "fullMetrics"]),
        "{result}"
    );

    // B4: the evaluation is one effective trial on this dataset.
    assert_eq!(result["trials"]["datasetTrialCount"], 1);
    let events = result["trials"]["eventIds"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert!(
        events[0].as_str().unwrap().starts_with("trial-event-v1:"),
        "{events:?}"
    );

    // B8: the reproducibility record.
    let record = &result["record"];
    assert_eq!(record["recordVersion"], cli::EVALUATION_RECORD_VERSION);
    let evidence = json!({
        "gatePassed": outcome["gatePassed"],
        "score": outcome["score"],
        "train": outcome["train"],
        "validation": outcome["validation"],
    });
    assert_eq!(record["outcome"], evidence);
    assert_eq!(record["outcomeDigest"], digest(&evidence));
    let seed = cli::evaluation_root_seed(&strategy_hash, &dataset_hash);
    let inputs = &record["inputs"];
    assert_eq!(inputs["datasetHash"], dataset_hash);
    assert_eq!(inputs["sourceStrategyHash"], strategy_hash);
    assert_eq!(inputs["evaluatedStrategyHash"], evaluated_hash);
    assert_eq!(inputs["rootSeed"], seed, "the derived default seed");
    assert_eq!(inputs["holdingAllowanceBars"], 0);
    let config = &inputs["config"];
    assert_eq!(
        config["dataset"],
        json!({ "contentHash": dataset_hash }),
        "no workspace serial"
    );
    assert_eq!(config["rootSeed"], seed);
    assert_eq!(config["randomEntry"]["runs"], 200);
    assert_eq!(config["execution"]["startEquity"], 10_000);
    assert_eq!(config["caps"]["candidates"], 256);
    assert!(config["maxConcurrency"].is_null());
    assert_eq!(
        config["gateConfig"],
        serde_json::to_value(DEFAULT_GATE_CONFIG).unwrap()
    );
    assert_eq!(config["bases"][0]["id"], cli::EVALUATION_BASE_ID);
    assert_eq!(config["bases"][0]["axes"], json!([]));
    assert_eq!(config["bases"][0]["strategy"], inputs["strategy"]);
    let mut library =
        ok(&dir, "strategy.get", json!({ "strategyId": strategy_id }))["definition"].clone();
    library.as_object_mut().unwrap().remove("definitionVersion");
    library.as_object_mut().unwrap().remove("numericPolicy");
    assert_eq!(
        inputs["strategy"], library,
        "the library strategy without its markers"
    );
    assert_eq!(record["trials"], json!({ "datasetTrialCount": 1 }));
    assert_eq!(record["engine"]["catalogVersion"], cli::CATALOG_VERSION);
    assert_eq!(record["engine"]["contracts"], config["contracts"]);
    assert!(
        !has_key(
            record,
            &[
                "datasetId",
                "strategyId",
                "runId",
                "validationRecordId",
                "createdAt"
            ]
        ),
        "{record}"
    );
    let hex = |hash: &str| hash.split_once(':').unwrap().1[..12].to_owned();
    assert_eq!(
        cli::evaluation_record_path(record).unwrap(),
        format!(
            "research-runs/agent/{}/{}-{seed}.json",
            hex(&dataset_hash),
            hex(&evaluated_hash)
        )
    );

    // A repeat of the same request replays it: same answer, nothing new.
    let replay = evaluate(&dir, payload.clone(), "eval-1");
    assert_eq!(replay["result"], *result);

    // Another seed is another evaluation: a new run, record and trial.
    let other_seed = seed.wrapping_add(1);
    let second = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id, "rootSeed": other_seed }),
        "eval-2",
    );
    let second = &second["result"];
    assert_ne!(second["runId"], run_id);
    assert_ne!(second["outcome"]["validationRecordId"], linked);
    assert_eq!(second["trials"]["datasetTrialCount"], 2);
    assert_eq!(second["record"]["inputs"]["rootSeed"], other_seed);

    // Replaying the first request now still answers with the first run's
    // own outcome, not the latest record; only the live count moved.
    let late = evaluate(&dir, payload, "eval-1");
    let late = &late["result"];
    assert_eq!(late["runId"], run_id);
    assert_eq!(late["outcome"], *outcome);
    assert_eq!(late["record"]["outcomeDigest"], record["outcomeDigest"]);
    assert_eq!(late["record"]["inputs"], *inputs);
    assert_eq!(
        late["trials"]["datasetTrialCount"], 2,
        "a replay adds no trial"
    );
    assert_eq!(late["trials"]["eventIds"], result["trials"]["eventIds"]);

    // The same request id with other inputs is refused, and starts nothing.
    let (reused, _) = call(
        &dir,
        "evaluation.run",
        json!({ "strategyId": strategy_id, "datasetId": dataset_id, "rootSeed": other_seed }),
        Some("eval-1"),
    );
    assert_eq!(reused.exit_code, EXIT_REFUSED);
    assert_eq!(reused.document["error"]["code"], "DuplicateRequest");
    assert_eq!(count(&database(&dir), "discovery_runs"), 2);

    // The count is per dataset: another dataset starts from its own first trial.
    let (other_dataset, _) = imported_dataset(&dir, &alternating_candles(240, 1_700_000_000_000));
    let other = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": other_dataset }),
        "eval-other",
    );
    assert_eq!(other["result"]["trials"]["datasetTrialCount"], 1);
    assert_eq!(late_count(&dir, &payload_for(strategy_id, dataset_id)), 2);

    // validation.list sees both assessments, newest first.
    let evaluated_id = result["evaluatedStrategy"]["strategyId"].as_i64().unwrap();
    let listed = ok(&dir, "validation.list", json!({ "datasetId": dataset_id }));
    let ids: Vec<i64> = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["validationRecordId"].as_i64().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&linked));
    assert!(ids[0] > ids[1], "newest first");
    let first_row = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["validationRecordId"] == linked)
        .unwrap();
    assert_eq!(first_row["datasetId"], dataset_id);
    assert!(
        first_row.get("record").is_none(),
        "list rows carry no document"
    );
    let none = ok(
        &dir,
        "validation.list",
        json!({ "strategyId": strategy_id }),
    );
    assert_eq!(
        none["records"],
        json!([]),
        "the library row itself was never assessed"
    );
    assert_eq!(
        ok(
            &dir,
            "validation.list",
            json!({ "strategyId": evaluated_id, "limit": 1 })
        )["records"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn payload_for(strategy_id: i64, dataset_id: i64) -> Value {
    json!({ "strategyId": strategy_id, "datasetId": dataset_id })
}

/// The live count, read by replaying the first request (which adds none).
fn late_count(dir: &std::path::Path, payload: &Value) -> Value {
    evaluate(dir, payload.clone(), "eval-1")["result"]["trials"]["datasetTrialCount"].clone()
}

#[test]
fn the_default_seed_is_the_frozen_formula() {
    use sha2::{Digest, Sha256};
    let strategy = "strategy-v2:aa";
    let dataset = "dataset-content-v2:bb";
    let mut bytes = b"agent-evaluation-seed-v1".to_vec();
    bytes.push(0);
    bytes.extend_from_slice(strategy.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(dataset.as_bytes());
    let digest = Sha256::digest(&bytes);
    let expected = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    assert_eq!(cli::evaluation_root_seed(strategy, dataset), expected);
    assert_ne!(
        cli::evaluation_root_seed(dataset, strategy),
        expected,
        "the two identities are not interchangeable"
    );
}

#[test]
fn the_same_inputs_in_two_workspaces_give_the_same_record_and_digest() {
    let candles = alternating_candles(240, 1_600_000_000_000);
    let (_a_guard, a, _, _) = workspace_with_dataset();
    let (_b_guard, b, _, _) = workspace_with_dataset();
    // Workspace b holds one more dataset first, so every serial differs.
    imported_dataset(&b, &alternating_candles(120, 1_500_000_000_000));
    let (a_dataset, a_hash) = imported_dataset(&a, &candles);
    let (b_dataset, b_hash) = imported_dataset(&b, &candles);
    assert_eq!(a_hash, b_hash, "same content, same identity");
    assert_ne!(a_dataset, b_dataset);
    let (a_strategy, _) = saved_strategy(&a);
    let (b_strategy, _) = saved_strategy(&b);

    let a_record = evaluate(
        &a,
        json!({ "strategyId": a_strategy, "datasetId": a_dataset }),
        "same",
    )["result"]["record"]
        .clone();
    let b_record = evaluate(
        &b,
        json!({ "strategyId": b_strategy, "datasetId": b_dataset }),
        "same",
    )["result"]["record"]
        .clone();
    assert_eq!(a_record["inputs"], b_record["inputs"]);
    assert_eq!(a_record["outcome"], b_record["outcome"]);
    assert_eq!(a_record["outcomeDigest"], b_record["outcomeDigest"]);
    assert_eq!(a_record["engine"], b_record["engine"]);
    assert_eq!(
        cli::record_file_text(&a_record),
        cli::record_file_text(&b_record),
        "the committed file is byte-identical"
    );
    let text = cli::record_file_text(&a_record);
    assert!(text.ends_with("}\n") && !text.contains('\r'));
    assert_eq!(cli::parse_stored_json(&text).unwrap(), a_record);
}

#[test]
fn refused_evaluations_start_no_run_and_register_no_trial() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, dataset_hash) =
        imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, _) = saved_strategy(&dir);
    let with = |key: &str, value: Value| {
        let mut payload = json!({ "strategyId": strategy_id, "datasetId": dataset_id });
        payload[key] = value;
        payload
    };
    // B5: no part of the frozen profile can be supplied.
    for key in [
        "gateConfig",
        "scoreConfig",
        "randomEntry",
        "runs",
        "execution",
        "startEquity",
        "caps",
        "maxConcurrency",
        "benchmarkCosts",
        "axes",
        "config",
    ] {
        let error = refusal(&dir, with(key, json!({})));
        assert_eq!(error["code"], "Validation", "{key}");
        assert!(
            error["message"].as_str().unwrap().contains("B5"),
            "{key}: {error}"
        );
    }
    for (key, value) in [
        ("rootSeed", json!(-1)),
        ("rootSeed", json!(4_294_967_296_i64)),
        ("rootSeed", json!(1.5)),
        ("rootSeed", json!("1")),
        ("holdingAllowanceBars", json!(-1)),
        ("holdingAllowanceBars", json!(0.5)),
        ("strategyId", json!(0)),
        ("datasetId", json!("1")),
    ] {
        assert_eq!(
            refusal(&dir, with(key, value.clone()))["code"],
            "Validation",
            "{key} {value}"
        );
    }
    assert_eq!(
        refusal(&dir, json!({ "strategyId": strategy_id }))["code"],
        "Validation"
    );
    assert_eq!(
        refusal(&dir, with("strategyId", json!(99_999)))["code"],
        "NotFound"
    );
    assert_eq!(
        refusal(&dir, with("datasetId", json!(99_999)))["code"],
        "NotFound"
    );

    // B6: a person's code strategy is never evaluated by an agent.
    let code_id = {
        let conn = database(&dir);
        conn.execute(
            "INSERT INTO strategy_def (name, type, original_definition_json, source, strategy_hash)
             VALUES ('a person''s code', 'code', '{\"mode\":\"code\",\"code\":\"x\"}', 'manual', 'strategy-v2:00')",
            [],
        )
        .unwrap();
        conn.last_insert_rowid()
    };
    let error = refusal(&dir, with("strategyId", json!(code_id)));
    assert_eq!(error["code"], "Validation");
    assert!(error["message"].as_str().unwrap().contains("B6"), "{error}");

    let conn = database(&dir);
    for table in ["discovery_runs", "research_attempts", "validation_records"] {
        assert_eq!(count(&conn, table), 0, "{table}");
    }
    drop(conn);
    let workspace =
        open_workspace(&dir.join(crate::db::DB_FILE_NAME), HolderKind::Service).unwrap();
    let ledger = workspace.discovery.trial_ledger().expect("bound registry");
    assert_eq!(ledger.effective_dataset_trials(&dataset_hash).unwrap(), 0);
    assert!(ledger
        .workspace_event_ids(&workspace.workspace_id)
        .unwrap()
        .is_empty());
}

#[test]
fn result_queries_never_return_test_or_full_evidence() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (dataset_id, _) = imported_dataset(&dir, &alternating_candles(240, 1_600_000_000_000));
    let (strategy_id, _) = saved_strategy(&dir);
    let result = evaluate(
        &dir,
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        "r",
    )["result"]
        .clone();
    let evaluated = result["evaluatedStrategy"]["strategyId"].as_i64().unwrap();
    let record_id = result["outcome"]["validationRecordId"].as_i64().unwrap();

    // Rows a desktop user could have: Test and full summaries, and a record
    // document carrying Test metrics.
    let conn = database(&dir);
    for segment in ["test", "full"] {
        conn.execute(
            "INSERT INTO backtest_summary (strategy_id, dataset_id, segment, start_time, end_time, net_return)
             VALUES (?1, ?2, ?3, 0, 1, 0.5)",
            rusqlite::params![evaluated, dataset_id, segment],
        )
        .unwrap();
    }
    let text: String = conn
        .query_row(
            "SELECT record_json FROM validation_records WHERE id = ?1",
            [record_id],
            |row| row.get(0),
        )
        .unwrap();
    let mut leaking: Value = serde_json::from_str(&text).unwrap();
    leaking["testMetrics"] = leaking["validationMetrics"].clone();
    conn.execute(
        "INSERT INTO validation_records (strategy_id, dataset_id, record_version, gate_passed, score, record_json)
         VALUES (?1, ?2, 'validation-record-v2', 0, NULL, ?3)",
        rusqlite::params![evaluated, dataset_id, leaking.to_string()],
    )
    .unwrap();
    let leaking_id = conn.last_insert_rowid();
    assert_eq!(count(&conn, "backtest_summary"), 4);
    drop(conn);

    for payload in [
        json!({}),
        json!({ "strategyId": evaluated }),
        json!({ "datasetId": dataset_id, "limit": 200 }),
    ] {
        let listed = ok(&dir, "result.list", payload.clone());
        let segments: Vec<&str> = listed["summaries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["segment"].as_str().unwrap())
            .collect();
        assert_eq!(segments.len(), 2, "{payload}: {listed}");
        assert!(
            segments.contains(&"train") && segments.contains(&"validation"),
            "{segments:?}"
        );
    }
    let row = &ok(&dir, "result.list", json!({ "limit": 1 }))["summaries"][0];
    assert_eq!(row["metrics"].as_object().unwrap().len(), 16);
    assert!(row["metrics"]["tradeCount"].is_i64(), "{row}");

    // B7: a document with any key outside the allowlist is refused whole.
    let (refused, _) = call(
        &dir,
        "validation.get",
        json!({ "validationRecordId": leaking_id }),
        None,
    );
    assert_eq!(refused.exit_code, EXIT_REFUSED);
    assert_eq!(refused.document["error"]["code"], "Validation");
    let message = refused.document["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("testMetrics") && message.contains("B7"),
        "{message}"
    );
    assert!(refused.document.get("result").is_none());
    // The clean record is still readable; a missing one is NotFound.
    assert_eq!(
        ok(
            &dir,
            "validation.get",
            json!({ "validationRecordId": record_id })
        )["validationRecordId"],
        record_id
    );
    let (missing, _) = call(
        &dir,
        "validation.get",
        json!({ "validationRecordId": 99_999 }),
        None,
    );
    assert_eq!(missing.document["error"]["code"], "NotFound");
    for (command, payload) in [
        ("result.list", json!({ "segment": "test" })),
        ("result.list", json!({ "limit": 201 })),
        ("validation.list", json!({ "limit": 0 })),
        ("validation.list", json!({ "strategyId": -1 })),
        ("validation.get", json!({})),
    ] {
        let (output, _) = call(&dir, command, payload.clone(), None);
        assert_eq!(
            output.document["error"]["code"], "Validation",
            "{command} {payload}"
        );
    }
}

#[test]
fn the_record_allowlist_is_exactly_the_runner_record() {
    // E7: what the runner writes is exactly the allowlist, in either order.
    let mut keys = cli::VALIDATION_RECORD_KEYS.to_vec();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), cli::VALIDATION_RECORD_KEYS.len());
    let record: Value = cli::VALIDATION_RECORD_KEYS
        .iter()
        .map(|key| (key.to_string(), Value::Null))
        .collect::<serde_json::Map<_, _>>()
        .into();
    assert!(cli::check_record_keys(1, &record).is_ok());
    for extra in ["testMetrics", "fullMetrics", "test", "full", "segments"] {
        let mut leaking = record.clone();
        leaking[extra] = json!({});
        assert!(cli::check_record_keys(1, &leaking).is_err(), "{extra}");
    }
    assert!(cli::check_record_keys(1, &json!([])).is_err());
}

/// RAW-SPLIT-GUARD-001: the steps of QUICKUSDT, 74.2 to 0.0742, at a chosen bar.
fn redenominated(count: usize, at: usize) -> Vec<Candle> {
    let mut candles = alternating_candles(count, 1_600_000_000_000);
    for candle in &mut candles[at..] {
        for price in [
            &mut candle.open,
            &mut candle.high,
            &mut candle.low,
            &mut candle.close,
        ] {
            *price /= 1000.0;
        }
    }
    candles
}

#[test]
fn a_run_refuses_a_price_jump_before_test_and_does_not_mention_one_in_test() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let (strategy_id, _) = saved_strategy(&dir);
    // Of 240 bars, Test cannot start before bar 192.
    assert_eq!(cli::agent_visible_bars(240), 192);
    let with = |dataset_id: i64| json!({ "strategyId": strategy_id, "datasetId": dataset_id });

    for at in [1, 150, 191] {
        let (dataset_id, dataset_hash) = imported_dataset(&dir, &redenominated(240, at));
        let request = format!("jump-{at}");
        let (output, _) = call(&dir, "evaluation.run", with(dataset_id), Some(&request));
        assert_eq!(output.exit_code, EXIT_REFUSED, "{}", output.document);
        let error = &output.document["error"];
        assert_eq!(error["code"], "Validation", "{error}");
        let message = error["message"].as_str().unwrap();
        let time = 1_600_000_000_000 + at as i64 * 86_400_000;
        let day = chrono::DateTime::from_timestamp_millis(time).unwrap();
        for part in [
            format!("dataset {dataset_id}: the price jumps from "),
            format!("at {}", day.format("%Y-%m-%d %H:%M UTC")),
            "RAW-SPLIT-GUARD-001".into(),
        ] {
            assert!(message.contains(&part), "{part}: {message}");
        }
        let conn = database(&dir);
        for table in ["discovery_runs", "research_attempts", "validation_records"] {
            assert_eq!(count(&conn, table), 0, "{table}");
        }
        drop(conn);
        let workspace =
            open_workspace(&dir.join(crate::db::DB_FILE_NAME), HolderKind::Service).unwrap();
        let ledger = workspace.discovery.trial_ledger().expect("bound registry");
        assert_eq!(ledger.effective_dataset_trials(&dataset_hash).unwrap(), 0);
    }

    // The first bar that can belong to Test: the run says nothing about it.
    let (dataset_id, _) = imported_dataset(&dir, &redenominated(240, 192));
    let answer = evaluate(&dir, with(dataset_id), "jump-in-test");
    assert_eq!(answer["result"]["status"], "completed");
    assert!(!answer.to_string().contains("RAW-SPLIT-GUARD-001"));
}

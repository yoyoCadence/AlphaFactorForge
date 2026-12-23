//! Gate v2 S3 (`docs/plans/gate-v2-v1.md`): a run judged by `gate-v2` ends with
//! evidence for every candidate, also for one that never traded.

use super::*;

/// RSI never falls below 0, so `rsiBuy` 0 never trades. These candles take the
/// RSI across 50 again and again.
fn config(dataset: &(i64, String), rsi_buys: &[i64], judge: (&str, &str)) -> Value {
    let mut config = runner_config(dataset.0, &dataset.1, 1);
    config["contracts"]["gate"] = json!(judge.0);
    config["contracts"]["randomEntry"] = json!(judge.1);
    let strategy = &mut config["bases"][0]["strategy"];
    strategy["entrySig"] = json!("rsiOversold");
    strategy["rsiBuy"] = json!(rsi_buys[0]);
    strategy["rsiSell"] = json!(100);
    if let [min, max] = rsi_buys {
        config["bases"][0]["axes"] =
            json!([{ "key": "rsiBuy", "min": min, "max": max, "step": max - min }]);
    }
    config
}

const V1: (&str, &str) = ("gate-v1", "random-entry-v1");
const V2: (&str, &str) = ("gate-v2", "random-entry-v2");

fn dataset(db: &SharedDb) -> (i64, String) {
    import_dataset(db, &alternating_candles(240, 1_577_836_800_000))
}

/// `(record_version, record)` of every candidate, in candidate order.
fn records(db: &SharedDb, run_id: i64) -> Vec<(String, Value)> {
    let conn = db.lock().unwrap();
    let mut query = conn
        .prepare(
            "SELECT record_version, record_json FROM validation_records
             WHERE discovery_run_id = ?1 ORDER BY id",
        )
        .unwrap();
    let rows = query
        .query_map([run_id], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
        .unwrap();
    rows.map(|row| row.unwrap())
        .map(|(version, text)| (version, serde_json::from_str(&text).unwrap()))
        .collect()
}

fn run(db: &SharedDb, config: Value, expected: RunStatus) -> (i64, DiscoveryProgressSnapshot) {
    let runner = DiscoveryRunner::default();
    let sink = Arc::new(RecordingSink::new(db.clone()));
    let run_id = runner.start(db.clone(), sink, config).expect("start run");
    let progress = wait_for_status(&runner, db, run_id, expected);
    wait_for_coordinator_exit(&runner, run_id);
    (run_id, progress)
}

#[test]
fn a_candidate_without_trades_is_rejected_and_the_run_completes() {
    let db = migrated_db();
    let dataset = dataset(&db);
    let (run_id, progress) = run(&db, config(&dataset, &[0, 50], V2), RunStatus::Completed);
    assert_eq!(progress.counts.completed_candidates, 2);
    let found = records(&db, run_id);
    assert_eq!(found.len(), 2);

    let (version, idle) = &found[0];
    assert_eq!(version, "validation-record-v3");
    assert_eq!(idle["validationMetrics"]["values"]["tradeCount"], 0.0);
    assert_eq!(idle["benchmark"]["version"], "bench-record-v2");
    assert_eq!(idle["benchmark"]["randomEntry"], Value::Null);
    assert_eq!(idle["gate"]["version"], "gate-v2");
    let last = &idle["gate"]["criteria"][7];
    assert_eq!(last["id"], "randomEntryPercentile");
    assert_eq!(last["pass"], false);
    assert_eq!(last["value"], Value::Null);
    assert_eq!(last["detail"], "the candidate closed no trades");
    assert_eq!(idle["score"], Value::Null);
    assert_eq!(idle["gatePassed"], false);

    let (version, trading) = &found[1];
    assert_eq!(version, "validation-record-v3");
    assert_eq!(trading["contracts"]["gate"], "gate-v2");
    assert_eq!(trading["contracts"]["randomEntry"], "random-entry-v2");
    assert_eq!(trading["benchmark"]["randomEntry"]["runs"], 5);

    // The attempt says what the engine used, not only what the config asked.
    let conn = db.lock().unwrap();
    let filter = crate::research::history::AttemptFilter {
        discovery_run_id: Some(run_id),
        ..Default::default()
    };
    let attempts = crate::research::history::list_attempts(&conn, &filter).unwrap();
    assert_eq!(attempts.len(), 2);
    for attempt in attempts {
        let engine = &attempt.engine_fingerprint;
        assert_eq!(engine["gate"], "gate-v2");
        assert_eq!(engine["configContracts"]["randomEntry"], "random-entry-v2");
        assert_eq!(engine["validationRecord"], "validation-record-v3");
        assert_eq!(engine["benchmarkRecord"], "bench-record-v2");
    }
}

/// The benchmark risks what the strategy risks: with a quarter of the capital
/// no simulated run can win or lose as much as with all of it.
#[test]
fn the_random_benchmark_uses_the_position_size_of_the_strategy() {
    let db = migrated_db();
    let dataset = dataset(&db);
    let widest = |size_pct: i64, judge| {
        let mut config = config(&dataset, &[50], judge);
        config["bases"][0]["strategy"]["sizePct"] = json!(size_pct);
        let (run_id, _) = run(&db, config, RunStatus::Completed);
        let record = &records(&db, run_id)[0].1;
        let returns = record["benchmark"]["randomEntry"]["netReturns"].clone();
        let returns: Vec<f64> = serde_json::from_value(returns).unwrap();
        returns.into_iter().map(f64::abs).fold(0.0, f64::max)
    };
    assert!(widest(25, V2) < 0.5 * widest(100, V2));
    assert_eq!(widest(25, V1), widest(100, V1), "gate-v1 ignored the size");
}

#[test]
fn a_run_without_any_trade_completes() {
    let db = migrated_db();
    let dataset = dataset(&db);
    let (run_id, progress) = run(&db, config(&dataset, &[0], V2), RunStatus::Completed);
    assert_eq!(progress.counts.completed_candidates, 1);
    assert_eq!(records(&db, run_id)[0].1["score"], Value::Null);
}

/// Runs of the old contract keep their old behaviour, also this one.
#[test]
fn a_gate_v1_run_still_ends_at_a_candidate_without_trades() {
    let db = migrated_db();
    let dataset = dataset(&db);
    let (run_id, _) = run(&db, config(&dataset, &[0, 50], V1), RunStatus::Failed);
    assert!(records(&db, run_id).is_empty());
    let error: String = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT error_message FROM discovery_runs WHERE id = ?1",
            [run_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(error.contains("Random Entry"), "{error}");

    let (run_id, _) = run(&db, config(&dataset, &[50], V1), RunStatus::Completed);
    let (version, record) = &records(&db, run_id)[0];
    assert_eq!(version, "validation-record-v2");
    assert_eq!(record["contracts"].get("randomEntry"), None);
    assert_eq!(record["benchmark"]["version"], "bench-record-v1");
    assert_eq!(record["gate"]["version"], "gate-v1");
}

/// The fingerprint is part of a trial's identity: the text for the old pins
/// must stay what it was before `gate-v2` existed.
#[test]
fn the_engine_fingerprint_of_a_gate_v1_run_did_not_change() {
    let dataset = (7, format!("dataset-content-v2:{}", "a".repeat(64)));
    let fingerprint = |judge| {
        let config = parse_discovery_config(&config(&dataset, &[50], judge), 4.0).unwrap();
        let mut value = execution::engine_fingerprint(&config);
        assert_eq!(value["package"], env!("CARGO_PKG_VERSION"));
        value.as_object_mut().unwrap().remove("package");
        serde_json::to_string(&value).unwrap()
    };
    let v1 = concat!(
        r#"{"benchmarkRecord":"bench-record-v1","benchmarks":"benchmark-suite-v1","#,
        r#""configContracts":{"backtest":"backtest-execution-v1","benchmarks":"benchmark-suite-v1","#,
        r#""datasetHash":"dataset-content-v2","embargo":"embargo-derivation-v1","#,
        r#""enumeration":"discovery-enumeration-v1","gate":"gate-v1","metrics":"metrics-v2","#,
        r#""randomEntry":"random-entry-v1","score":"score-v1","seed":"seed-v1","#,
        r#""split":"validation-split-v1","strategyHash":"strategy-v2"},"#,
        r#""execution":"backtest-execution-v1","gate":"gate-v1","metrics":"metrics-v2","#,
        r#""score":"score-v1","validationRecord":"validation-record-v2"}"#
    );
    assert_eq!(fingerprint(V1), v1);
    let v2 = v1
        .replace("bench-record-v1", "bench-record-v2")
        .replace("gate-v1", "gate-v2")
        .replace("random-entry-v1", "random-entry-v2")
        .replace("validation-record-v2", "validation-record-v3");
    assert_eq!(fingerprint(V2), v2);
}

/// A paused run keeps its pins, and gives what an uninterrupted run gives.
#[test]
fn a_resumed_run_gives_the_same_records() {
    let whole = migrated_db();
    let whole_dataset = dataset(&whole);
    let (run_id, _) = run(
        &whole,
        config(&whole_dataset, &[0, 50], V2),
        RunStatus::Completed,
    );
    let expected = records(&whole, run_id);

    let db = migrated_db();
    let dataset = dataset(&db);
    let sink = Arc::new(RecordingSink::new(db.clone()));
    let (started, starts) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let runner = runner_with_executor(Arc::new(PermittedProductionExecutor {
        started,
        gate: gate.clone(),
    }));
    let run_id = runner
        .start(db.clone(), sink.clone(), config(&dataset, &[0, 50], V2))
        .expect("start run");
    assert_eq!(starts.recv_timeout(TEST_TIMEOUT).unwrap(), 0);
    let pausing = {
        let (runner, db) = (runner.clone(), db.clone());
        thread::spawn(move || runner.pause(&db, run_id))
    };
    wait_for_phase(&runner, run_id, ControlPhase::PauseRequested);
    gate.release();
    pausing
        .join()
        .unwrap()
        .expect("pause after the first candidate");
    wait_for_status(&runner, &db, run_id, RunStatus::Paused);
    assert_eq!(records(&db, run_id), expected[..1]);

    runner.resume(db.clone(), sink, run_id).expect("resume");
    gate.release();
    wait_for_status(&runner, &db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(&runner, run_id);
    assert_eq!(records(&db, run_id), expected);
}

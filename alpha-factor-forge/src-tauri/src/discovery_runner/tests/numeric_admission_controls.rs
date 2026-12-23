//! NUMERIC-JSON-002b-1 (docs/plans/numeric-json-002b-v1.md §5): a new run and
//! an agent save refuse the numbers the runner's own storage would change,
//! before anything is written; everything else is admitted; resume is not
//! touched.
use super::super::numeric_admission::{
    first_unstorable_number, same_number, ADMIT_UNSTORABLE_NUMBERS_FOR_TESTS,
};
use super::agent_cli::{call, params_strategy, workspace_with_dataset};
use super::*;
use crate::runtime::agent_cli::{self as cli, EXIT_OK, EXIT_REFUSED};

/// F3: serde_json's default parse of this legal 17-digit token drifts again
/// once it is written and re-read.
const TRANSPORTED: &str = "0.0097041736903000409";
/// F4/F5: this correctly rounded value is changed by one write and re-read.
const IN_PROCESS: f64 = 0.0076775681202877035;

/// The tables a refused start must leave empty.
const RUN_TABLES: [&str; 5] = [
    "discovery_runs",
    "discovery_jobs",
    "strategy_def",
    "research_attempts",
    "hypotheses",
];

/// Independent of the guard: does one default write and re-read keep `value`?
fn survives(value: f64) -> bool {
    let reread: f64 = serde_json::from_str(&serde_json::to_string(&value).unwrap()).unwrap();
    reread.to_bits() == value.to_bits()
}

/// Fixed-seed xorshift64*.
struct Samples(u64);

impl Samples {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A uniform binary64 in `[low, low + width)`, using all 53 bits.
    fn value(&mut self, low: f64, width: f64) -> f64 {
        low + (self.next() >> 11) as f64 / (1u64 << 53) as f64 * width
    }
}

fn with_slpct_axis(mut config: Value, min: f64, max: f64, step: f64) -> Value {
    config["bases"][0]["axes"] = json!([{ "key": "slPct", "min": min, "max": max, "step": step }]);
    config
}

fn refused_start(db: &SharedDb, config: Value) -> String {
    let sink = Arc::new(RecordingSink::new(db.clone()));
    DiscoveryRunner::default()
        .start(db.clone(), sink, config)
        .expect_err("the start is refused")
        .to_string()
}

fn admitting_unstorable_numbers<T>(run: impl FnOnce() -> T) -> T {
    ADMIT_UNSTORABLE_NUMBERS_FOR_TESTS.with(|admit| admit.set(true));
    let result = run();
    ADMIT_UNSTORABLE_NUMBERS_FOR_TESTS.with(|admit| admit.set(false));
    result
}

#[test]
fn a_new_run_refuses_a_config_number_its_storage_would_change() {
    let candles = alternating_candles(240, 1_577_836_800_000);
    let db = migrated_db();
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);

    let mut transported = runner_config(dataset_id, &dataset_hash, 1);
    transported["bases"][0]["strategy"]["feePct"] = json!("__FEE__");
    transported["benchmarkCosts"]["feePct"] = json!("__FEE__");
    let transported: Value =
        serde_json::from_str(&transported.to_string().replace("\"__FEE__\"", TRANSPORTED)).unwrap();
    let mut in_process = runner_config(dataset_id, &dataset_hash, 1);
    in_process["bases"][0]["strategy"]["feePct"] = json!(IN_PROCESS);
    in_process["benchmarkCosts"]["feePct"] = json!(IN_PROCESS);

    for (config, shown) in [
        (transported, "0.009704173690300041"),
        (in_process, "0.0076775681202877035"),
    ] {
        let message = refused_start(&db, config);
        assert!(
            message.contains(&format!(
                "discoveryConfig.bases[0].strategy.feePct {shown} does not survive storage"
            )) && message.contains("15 significant digits"),
            "{message}"
        );
    }
    for table in RUN_TABLES {
        assert_eq!(table_count(&db, table), 0, "{table}");
    }
}

#[test]
fn a_new_run_refuses_an_axis_value_its_storage_would_change_and_leaves_no_candidates() {
    let candles = alternating_candles(240, 1_577_836_800_000);
    for (min, max, step) in [(0.5, 2.0, 0.1), (1.0, 2.0, 0.05)] {
        assert!(survives(min) && survives(max) && survives(step));
        let db = migrated_db();
        let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
        let config = with_slpct_axis(runner_config(dataset_id, &dataset_hash, 1), min, max, step);

        let message = refused_start(&db, config.clone());
        assert!(
            message.contains("strategy.slPct")
                && message.contains("computed from its axis")
                && message.contains(
                    "change that axis's min or step, or pin contracts.enumeration \"discovery-enumeration-v3\""
                )
                && message.contains(config["bases"][0]["id"].as_str().unwrap()),
            "{message}"
        );
        for table in RUN_TABLES {
            assert_eq!(table_count(&db, table), 0, "{table}");
        }

        // What the guard replaces: an identity error that names no field,
        // raised after the candidates before it were already saved.
        let without = admitting_unstorable_numbers(|| refused_start(&db, config));
        assert!(without.contains("strategy identity mismatch"), "{without}");
        assert!(table_count(&db, "strategy_def") > 0);
        assert_eq!(table_count(&db, "discovery_runs"), 0);
    }
}

/// NUMERIC-SWEEP-001: under `discovery-enumeration-v3` the sweeps refused above
/// start, survive a pause and resume, complete, and test exactly the decimals
/// the axis describes, including a maximum the older grid skipped.
#[test]
fn a_fractional_sweep_runs_pauses_resumes_and_completes_under_v3() {
    let candles = alternating_candles(240, 1_577_836_800_000);
    for (min, max, step, expected) in [
        (
            0.5,
            2.0,
            0.1,
            (5..=20).map(|n| format!("{n}e-1")).collect::<Vec<_>>(),
        ),
        (
            1.0,
            2.0,
            0.05,
            (20..=40).map(|n| format!("{}e-2", n * 5)).collect(),
        ),
        (0.0, 1.9, 0.1, (0..=19).map(|n| format!("{n}e-1")).collect()),
    ] {
        let expected: Vec<f64> = expected.iter().map(|text| text.parse().unwrap()).collect();
        let db = migrated_db();
        let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
        let mut config =
            with_slpct_axis(runner_config(dataset_id, &dataset_hash, 1), min, max, step);
        config["contracts"]["enumeration"] = json!("discovery-enumeration-v3");

        let sink = Arc::new(RecordingSink::new(db.clone()));
        let (started_tx, started_rx) = mpsc::channel();
        let gate = Arc::new(PermitGate::new());
        let runner = runner_with_executor(Arc::new(PermittedProductionExecutor {
            started: started_tx,
            gate: gate.clone(),
        }));
        let run_id = runner
            .start(db.clone(), sink.clone(), config)
            .expect("starts");
        started_rx.recv_timeout(TEST_TIMEOUT).unwrap();
        let (pause_tx, pause_rx) = mpsc::channel();
        let (pause_runner, pause_db) = (runner.clone(), db.clone());
        thread::spawn(move || {
            let _ = pause_tx.send(pause_runner.pause(&pause_db, run_id));
        });
        wait_for_phase(&runner, run_id, ControlPhase::PauseRequested);
        gate.release();
        pause_rx.recv_timeout(TEST_TIMEOUT).unwrap().unwrap();
        wait_for_status(&runner, &db, run_id, RunStatus::Paused);

        // A fresh runner, as after a restart: everything is read from storage.
        let restarted = DiscoveryRunner::default();
        restarted.resume(db.clone(), sink, run_id).expect("resumes");
        let completed = wait_for_status(&restarted, &db, run_id, RunStatus::Completed);
        wait_for_coordinator_exit(&restarted, run_id);
        assert_eq!(completed.counts.completed_candidates, expected.len() as i64);

        let conn = db.lock().unwrap();
        let mut tested: Vec<f64> = repositories::list_strategies(&conn)
            .unwrap()
            .iter()
            .map(|saved| {
                let definition: Value =
                    serde_json::from_str(&saved.original_definition_json).unwrap();
                definition["slPct"].as_f64().unwrap()
            })
            .collect();
        tested.sort_by(f64::total_cmp);
        assert_eq!(tested, expected);
    }
}

#[test]
fn an_ordinary_number_or_sweep_is_never_refused() {
    let fixture: Value = serde_json::from_str(RUNNER_CONFIG_FIXTURE).unwrap();
    for case in fixture["enumerationCases"].as_array().unwrap() {
        assert_eq!(first_unstorable_number(&case["input"]).unwrap(), None);
    }

    // Up to 15 significant digits, magnitudes 1e-17 .. 1e12.
    let mut samples = Samples(0x9E37_79B9_7F4A_7C15);
    for _ in 0..20_000 {
        let digits = 1 + (samples.next() % 15) as u32;
        let significand = samples.next() % 10u64.pow(digits);
        let exponent = (samples.next() % 15) as i32 - 17;
        let value: f64 = format!("{significand}e{exponent}").parse().unwrap();
        assert_eq!(
            first_unstorable_number(&json!({ "value": value })).unwrap(),
            None,
            "{significand}e{exponent}"
        );
    }

    // A fractional sweep whose values all survive still runs.
    let db = migrated_db();
    let (dataset_id, dataset_hash) =
        import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    let config = with_slpct_axis(runner_config(dataset_id, &dataset_hash, 1), 1.0, 1.5, 0.25);
    let sink = Arc::new(RecordingSink::new(db.clone()));
    let runner = DiscoveryRunner::default();
    let run_id = runner.start(db.clone(), sink, config).expect("starts");
    let completed = wait_for_status(&runner, &db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(&runner, run_id);
    assert_eq!(completed.counts.completed_candidates, 3);
}

/// The guard is the storage check itself, neither stricter nor weaker: it
/// admits a candidate exactly when the repository can verify it, and an
/// admitted configuration re-reads to the same candidates.
#[test]
fn the_guard_agrees_with_repository_verification_and_with_resume() {
    let mut samples = Samples(0xD1B5_4A32_D192_ED03);
    let (mut admitted, mut refused) = (0, 0);
    for _ in 0..400 {
        let mut raw = runner_config(1, &format!("dataset-content-v2:{}", "a".repeat(64)), 1);
        let fee = json!(samples.value(0.0, 1.0));
        raw["bases"][0]["strategy"]["feePct"] = fee.clone();
        raw["benchmarkCosts"]["feePct"] = fee;
        let step = samples.value(0.1, 1.0);
        raw["bases"][0]["axes"] =
            json!([{ "key": "slPct", "min": samples.value(0.1, 1.0), "max": 3.0, "step": step }]);
        let config = parse_discovery_config(&raw, 4.0).unwrap();
        let plan = enumerate_candidates(&config).unwrap();
        for candidate in &plan.candidates {
            let verified = crate::identity::verify_strategy_identity(
                &candidate_strategy_def(candidate).unwrap(),
            )
            .is_ok();
            let guarded = first_unstorable_number(&candidate.strategy).unwrap();
            assert_eq!(guarded.is_none(), verified, "{guarded:?}");
        }
        if numeric_admission::refuse_unstorable_numbers(&raw, &plan.candidates).is_err() {
            refused += 1;
            continue;
        }
        admitted += 1;
        let stored: Value = serde_json::from_str(&serde_json::to_string(&raw).unwrap()).unwrap();
        let resumed = enumerate_candidates(&parse_discovery_config(&stored, 4.0).unwrap()).unwrap();
        assert_eq!(resumed.candidates, plan.candidates);
        assert_eq!(
            canonical_json(&stored).unwrap(),
            canonical_json(&raw).unwrap()
        );
    }
    assert!(admitted > 50 && refused > 50, "{admitted} / {refused}");
}

#[test]
fn the_comparison_covers_every_number_and_its_bits() {
    let changed = first_unstorable_number(&json!({
        "a": [1, 2.5, { "b": 18_446_744_073_709_551_615u64 }],
        "z": [[0.5, { "deep": IN_PROCESS }]],
    }))
    .unwrap()
    .expect("a later, nested number is found");
    assert_eq!(changed.path, "z[0][1].deep");
    assert_eq!(changed.value.as_f64(), Some(IN_PROCESS));
    assert_eq!(
        changed.reread,
        serde_json::from_str::<Value>("0.0076775681202877035").unwrap()
    );
    for kept in [
        json!(-0.0),
        json!(0.0),
        json!(5),
        json!(5.0),
        json!(null),
        json!("0.1"),
    ] {
        assert_eq!(first_unstorable_number(&kept).unwrap(), None, "{kept}");
    }
    // Bits, not `==`: an equal value under another spelling is a change.
    let same = |left: Value, right: Value| {
        same_number(left.as_number().unwrap(), right.as_number().unwrap())
    };
    assert!(same(json!(-0.0), json!(-0.0)));
    assert!(!same(json!(-0.0), json!(0.0)));
    assert!(!same(json!(5), json!(5.0)));
}

/// F7, reproduced: an axis bound reaches no candidate, so without the guard
/// the run starts, but the re-read bound gives a different configuration and
/// the paused run can never resume.
#[test]
fn a_config_only_number_would_strand_a_paused_run_so_the_start_refuses_it() {
    let db = migrated_db();
    let (dataset_id, dataset_hash) =
        import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    let config = with_config_only_drift(dataset_id, &dataset_hash);

    let message = refused_start(&db, config.clone());
    assert!(
        message.contains("discoveryConfig.bases[0].axes[0].max"),
        "{message}"
    );
    assert_eq!(table_count(&db, "discovery_runs"), 0);

    let sink = Arc::new(RecordingSink::new(db.clone()));
    let (started_tx, started_rx) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let runner = runner_with_executor(Arc::new(PermittedProductionExecutor {
        started: started_tx,
        gate: gate.clone(),
    }));
    let run_id = admitting_unstorable_numbers(|| {
        runner
            .start(db.clone(), sink.clone(), config)
            .expect("no candidate holds the bound, so the unguarded start succeeds")
    });
    started_rx.recv_timeout(TEST_TIMEOUT).unwrap();
    let (pause_tx, pause_rx) = mpsc::channel();
    let (pause_runner, pause_db) = (runner.clone(), db.clone());
    thread::spawn(move || {
        let _ = pause_tx.send(pause_runner.pause(&pause_db, run_id));
    });
    wait_for_phase(&runner, run_id, ControlPhase::PauseRequested);
    gate.release();
    pause_rx.recv_timeout(TEST_TIMEOUT).unwrap().unwrap();
    wait_for_status(&runner, &db, run_id, RunStatus::Paused);

    let stranded = runner
        .resume(db.clone(), sink, run_id)
        .expect_err("the re-read configuration is not the one the attempts froze")
        .to_string();
    println!("STRANDED {stranded}");
}

/// Resume continues an existing run as is. This one predates research lineage
/// (migration 0007), so nothing else about its configuration is compared, and
/// its stored text holds a step the guard would refuse once it is read.
#[test]
fn resume_never_applies_the_guard() {
    let db = migrated_db();
    let (dataset_id, dataset_hash) =
        import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    let mut raw = with_slpct_axis(runner_config(dataset_id, &dataset_hash, 1), 1.0, 1.0, 1.0);
    raw["bases"][0]["axes"][0]["step"] = json!("__STEP__");
    let config_json = raw.to_string().replace("\"__STEP__\"", TRANSPORTED);
    let raw: Value = serde_json::from_str(&config_json).unwrap();
    assert!(
        first_unstorable_number(&raw).unwrap().is_some(),
        "premise: a guard on resume would refuse this configuration"
    );
    let plan = enumerate_candidates(&parse_discovery_config(&raw, 4.0).unwrap()).unwrap();
    let run_id = {
        let mut conn = db.lock().unwrap();
        let specs = plan
            .candidates
            .iter()
            .map(|candidate| CandidateJobSpec {
                candidate_index: candidate.index,
                strategy_id: repositories::get_or_insert_verified_runner_strategy(
                    &conn,
                    None,
                    &candidate_strategy_def(candidate).unwrap(),
                )
                .unwrap(),
                dataset_id,
            })
            .collect::<Vec<_>>();
        let run_id =
            discovery::create_discovery_run(&conn, None, "pre-0007 run", &config_json).unwrap();
        discovery::start_discovery_run(&mut conn, None, run_id, &specs).unwrap();
        discovery::transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();
        run_id
    };

    let runner = DiscoveryRunner::default();
    runner
        .resume(db.clone(), Arc::new(RecordingSink::new(db.clone())), run_id)
        .expect("resume continues the run as is");
    let completed = wait_for_status(&runner, &db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(&runner, run_id);
    assert_eq!(completed.counts.completed_candidates, 1);
}

/// F5: an agent could save this fee under the rounded policy and then never
/// evaluate it. Now validate and save both say so, and nothing is saved.
#[test]
fn an_agent_save_refuses_a_number_the_runner_could_not_evaluate() {
    let (_guard, dir, dataset_id, _) = workspace_with_dataset();
    let mut strategy = params_strategy();
    strategy["feePct"] = json!(IN_PROCESS);

    let (validated, _) = call(
        &dir,
        "strategy.validate",
        json!({ "strategy": strategy }),
        None,
    );
    assert_eq!(validated.exit_code, EXIT_OK, "{}", validated.document);
    assert_eq!(validated.document["result"]["valid"], false);
    let (saved, _) = call(
        &dir,
        "strategy.save",
        json!({ "name": "drifts", "strategy": strategy }),
        None,
    );
    assert_eq!(saved.exit_code, EXIT_REFUSED, "{}", saved.document);
    assert_eq!(saved.document["error"]["code"], "Validation");
    for message in [
        validated.document["result"]["errors"][0].as_str().unwrap(),
        saved.document["error"]["message"].as_str().unwrap(),
    ] {
        assert!(
            message.contains("strategy.feePct 0.0076775681202877035 does not survive storage")
                && message.contains("15 significant digits"),
            "{message}"
        );
    }

    // A person's desktop save of the same number is untouched; evaluating it
    // is refused by the runner's guard, before any run or candidate exists.
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    assert!(repositories::list_strategies(&conn).unwrap().is_empty());
    let mut document = strategy.clone();
    document["definitionVersion"] = json!("manual-strategy-definition-v1");
    document["numericPolicy"] = json!("json-f64-roundtrip-v1");
    let definition = document.to_string();
    let strategy_id = repositories::insert_verified_strategy(
        &conn,
        &StrategyDef {
            id: None,
            name: "desktop save".into(),
            kind: "params".into(),
            dsl_json: None,
            original_definition_json: definition.clone(),
            param_schema_json: None,
            source: "manual".into(),
            ai_prompt_hash: None,
            strategy_hash: crate::identity::strategy_hash_from_definition_json(&definition)
                .unwrap(),
            lifecycle: "candidate".into(),
            parent_strategy_id: None,
        },
    )
    .unwrap();
    drop(conn);
    let (evaluated, _) = call(
        &dir,
        "evaluation.run",
        json!({ "strategyId": strategy_id, "datasetId": dataset_id }),
        Some("drifting-evaluation"),
    );
    assert_eq!(evaluated.exit_code, EXIT_REFUSED, "{}", evaluated.document);
    assert_eq!(evaluated.document["error"]["code"], "Validation");
    let message = evaluated.document["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("bases[0].strategy.feePct 0.0076775681202877035"),
        "{message}"
    );
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    assert_eq!(repositories::list_strategies(&conn).unwrap().len(), 1);
    let runs: i64 = conn
        .query_row("SELECT COUNT(*) FROM discovery_runs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(runs, 0);
}

#[test]
fn an_agent_validate_checks_a_dsl_candidates_numbers_too() {
    let (_guard, dir, dataset_id, dataset_hash) = workspace_with_dataset();
    let mut strategy = dsl_runner_config(dataset_id, &dataset_hash)["bases"][0]["strategy"].clone();
    let validate = |strategy: &Value| {
        let (output, _) = call(
            &dir,
            "strategy.validate",
            json!({ "strategy": strategy }),
            None,
        );
        assert_eq!(output.exit_code, EXIT_OK, "{}", output.document);
        output.document["result"].clone()
    };
    assert_eq!(validate(&strategy)["valid"], true);
    // The transport's default parse gives a value that drifts when stored.
    strategy["slPct"] = json!("__SL__");
    let payload = json!({ "strategy": strategy })
        .to_string()
        .replace("\"__SL__\"", TRANSPORTED);
    let mut progress = Vec::new();
    let output = cli::call(&dir, "strategy.validate", &payload, None, &mut progress).unwrap();
    let result = &output.document["result"];
    assert_eq!(result["valid"], false, "{result}");
    assert!(
        result["errors"][0]
            .as_str()
            .unwrap()
            .contains("strategy.slPct 0.009704173690300041 does not survive storage"),
        "{result}"
    );
}

/// Two candidates (slPct 1 and 2) under a bound that storage changes.
fn with_config_only_drift(dataset_id: i64, dataset_hash: &str) -> Value {
    let mut samples = Samples(0x2545_F491_4F6C_DD1D);
    let max = std::iter::repeat_with(|| samples.value(2.0, 0.9))
        .find(|max| !survives(*max))
        .unwrap();
    with_slpct_axis(runner_config(dataset_id, dataset_hash, 1), 1.0, max, 1.0)
}

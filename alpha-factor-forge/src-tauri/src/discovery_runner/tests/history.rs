//! P05: the research history the runner writes — a hypothesis frozen with
//! the enqueue, one attempt per candidate with its fingerprints, an
//! immutable artifact per completed candidate — and the acceptance of plan
//! phase P05: a re-run never overwrites an earlier attempt's detail, a
//! failure is traceable per attempt, and the latest projection agrees with
//! the latest attempt's artifact.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::db::ownership::{acquire, HolderKind};
use crate::research::artifacts::ArtifactStore;
use crate::research::history::{self, AttemptFilter, AttemptStatus, HypothesisDraft};
use crate::research::{CANDIDATE_RESULT_VERSION, CANDIDATE_RESULT_VERSION_V2};

fn fresh_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("aff-history-test-{}-{n}", std::process::id()))
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let registry = crate::research::trial_ledger_workspace::registry_dir(&self.0).ok();
        if self.0.exists() {
            std::fs::remove_dir_all(&self.0).unwrap_or_else(|error| {
                panic!("temp dir {} not removed: {error}", self.0.display())
            });
        }
        if let Some(registry) = registry.filter(|path| path.exists()) {
            std::fs::remove_dir_all(&registry).unwrap();
        }
    }
}

/// An owned in-memory workspace whose runner keeps artifacts under `dir`.
fn owned_runner(
    db: &SharedDb,
    dir: &std::path::Path,
    executor: Arc<dyn CandidateExecutor>,
) -> DiscoveryRunner {
    let epoch = acquire(&mut db.lock().unwrap(), HolderKind::DesktopEmbedded, 1)
        .unwrap()
        .epoch;
    DiscoveryRunner {
        executor,
        ..DiscoveryRunner::with_epoch(epoch)
    }
    .with_artifact_store(ArtifactStore::in_data_dir(dir))
}

fn run_to_completion(runner: &DiscoveryRunner, db: &SharedDb, config: Value) -> i64 {
    let run_id = runner
        .start(db.clone(), Arc::new(RecordingSink::new(db.clone())), config)
        .expect("start");
    wait_for_status(runner, db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(runner, run_id);
    run_id
}

fn attempts_of(db: &SharedDb, run_id: i64) -> Vec<history::AttemptRow> {
    let conn = db.lock().unwrap();
    let mut rows = history::list_attempts(
        &conn,
        &AttemptFilter {
            discovery_run_id: Some(run_id),
            ..Default::default()
        },
    )
    .unwrap();
    rows.sort_by_key(|row| row.candidate_index);
    rows
}

fn projection(
    db: &SharedDb,
    strategy_id: i64,
    dataset_id: i64,
    segment: &str,
) -> (i64, Option<f64>, Option<i64>, Option<f64>) {
    db.lock()
        .unwrap()
        .query_row(
            "SELECT id, net_return, trade_count, score FROM backtest_summary
             WHERE strategy_id = ?1 AND dataset_id = ?2 AND segment = ?3",
            rusqlite::params![strategy_id, dataset_id, segment],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

#[test]
fn v3_run_persists_train_only_folds_with_the_completed_attempt() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let db = migrated_db();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let runner = owned_runner(&db, &dir, Arc::new(ProductionExecutor));
    let config = walk_forward_runner_config(dataset_id, &dataset_hash);
    let run_id = run_to_completion(&runner, &db, config);
    let attempt = attempts_of(&db, run_id).remove(0);
    assert_eq!(attempt.status, AttemptStatus::Completed);
    let stored = attempt.result_artifact.unwrap();
    assert_eq!(stored.reference.kind, CANDIDATE_RESULT_VERSION_V2);
    let document: Value = serde_json::from_slice(
        &runner
            .artifact_store()
            .unwrap()
            .read(&stored.reference)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(document["version"], CANDIDATE_RESULT_VERSION_V2);
    assert_eq!(document["attemptKey"], attempt.attempt_key);
    assert_eq!(
        document["walkForward"]["version"],
        "walk-forward-evidence-v1"
    );
    assert_eq!(document["walkForward"]["strategyId"], attempt.strategy_id);
    assert_eq!(document["walkForward"]["datasetHash"], dataset_hash);
    assert_eq!(document["walkForward"]["plan"]["status"], "ELIGIBLE");
    let folds = document["walkForward"]["folds"].as_array().unwrap();
    assert_eq!(folds.len(), 3);
    let outer_end = document["walkForward"]["plan"]["outerTrain"]["to"]
        .as_u64()
        .unwrap();
    assert_eq!(
        folds[2]["window"]["validation"]["to"].as_u64(),
        Some(outer_end)
    );
    assert!(document["walkForward"]["plan"].get("test").is_none());
    assert!(folds.iter().all(
        |fold| fold["train"]["metrics"].is_object() && fold["validation"]["trades"].is_array()
    ));
}

#[test]
fn review_changed_embargo_cannot_replay_registered_trial() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    std::fs::create_dir_all(&dir).unwrap();
    let db = migrated_db();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let workspace_id = crate::db::runtime_ledger::workspace_id(&db.lock().unwrap()).unwrap();
    let bound = crate::research::trial_ledger_workspace::adopt(
        &mut db.lock().unwrap(),
        &dir,
        &workspace_id,
        None,
    )
    .unwrap();
    let raw = walk_forward_runner_config(dataset_id, &dataset_hash);
    let mut changed = raw.clone();
    changed["embargo"]["holdingAllowanceBars"] =
        json!(raw["embargo"]["holdingAllowanceBars"].as_i64().unwrap() + 1);
    let first = parse_discovery_config(&raw, 8.0).unwrap();
    let second = parse_discovery_config(&changed, 8.0).unwrap();
    let candidate = enumerate_candidates(&first).unwrap().candidates.remove(0);
    let other = enumerate_candidates(&second).unwrap().candidates.remove(0);
    assert_eq!(candidate.strategy_hash, other.strategy_hash);
    let first_plan = declared_walk_forward_plan(
        &first,
        &candidate,
        candles.len(),
        first.walk_forward.unwrap(),
    )
    .unwrap();
    let second_plan =
        declared_walk_forward_plan(&second, &other, candles.len(), second.walk_forward.unwrap())
            .unwrap();
    assert_ne!(first_plan.embargo_bars, second_plan.embargo_bars);
    let conn = db.lock().unwrap();
    let (dataset, _) = load_verified_dataset(&conn, &first).unwrap();
    let scheduled = vec![ScheduledCandidate {
        candidate,
        strategy_id: 1,
    }];
    let first_lineage = run_lineage(&first, &raw, 1, &dataset, &scheduled, None).unwrap();
    let second_lineage = run_lineage(&second, &changed, 1, &dataset, &scheduled, None).unwrap();
    register_lineage(
        &bound.ledger,
        &conn,
        &workspace_id,
        "same-request",
        &first,
        &dataset,
        &first_lineage,
    )
    .unwrap();
    let retry = register_lineage(
        &bound.ledger,
        &conn,
        &workspace_id,
        "same-request",
        &second,
        &dataset,
        &second_lineage,
    );
    assert!(
        retry.is_err(),
        "different actual windows must not replay the same event IDs: {retry:?}"
    );
}

/// trial-ledger-v1 §20: the registered event carries the candidate's derived
/// split identity; an identical retry replays, a changed fold plan conflicts.
#[test]
fn registered_trials_carry_the_candidate_split_identity() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    std::fs::create_dir_all(&dir).unwrap();
    let db = migrated_db();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let workspace_id = crate::db::runtime_ledger::workspace_id(&db.lock().unwrap()).unwrap();
    let bound = crate::research::trial_ledger_workspace::adopt(
        &mut db.lock().unwrap(),
        &dir,
        &workspace_id,
        None,
    )
    .unwrap();
    let raw = walk_forward_runner_config(dataset_id, &dataset_hash);
    let mut changed = raw.clone();
    changed["walkForward"]["foldCount"] = json!(2);
    let config = parse_discovery_config(&raw, 8.0).unwrap();
    let other = parse_discovery_config(&changed, 8.0).unwrap();
    let candidate = enumerate_candidates(&config).unwrap().candidates.remove(0);
    let conn = db.lock().unwrap();
    let (dataset, _) = load_verified_dataset(&conn, &config).unwrap();
    assert_eq!(dataset.candle_count, candles.len());
    let scheduled = vec![ScheduledCandidate {
        candidate: candidate.clone(),
        strategy_id: 1,
    }];
    let lineage = run_lineage(&config, &raw, 1, &dataset, &scheduled, None).unwrap();
    let register = |config: &ResolvedDiscoveryConfig, lineage: &history::RunLineage| {
        register_lineage(
            &bound.ledger,
            &conn,
            &workspace_id,
            "request",
            config,
            &dataset,
            lineage,
        )
    };
    let (ids, _) = register(&config, &lineage).unwrap();
    let payload: Value = {
        let registry = rusqlite::Connection::open(bound.ledger.path()).unwrap();
        let text: String = registry
            .query_row(
                "SELECT payload_json FROM trial_events WHERE event_id = ?1",
                [&ids[0]],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let expected = candidate_split_hashes(&config, candles.len()).unwrap()[&candidate.index]
        .1
        .clone();
    assert!(expected.starts_with("trial-split-v1:"), "{expected}");
    assert_eq!(payload["splitHash"], json!(expected));
    assert_eq!(
        register(&config, &lineage).unwrap().0,
        ids,
        "an identical retry replays"
    );
    let other_lineage = run_lineage(&other, &changed, 1, &dataset, &scheduled, None).unwrap();
    let error = register(&other, &other_lineage).unwrap_err();
    assert!(
        error.to_string().contains("idempotency_conflict"),
        "{error}"
    );
}

/// Every input that moves an evaluated window moves the split identity.
#[test]
fn trial_split_hash_binds_bars_embargo_and_fold_declaration() {
    let dataset_hash = format!("dataset-content-v2:{}", "a".repeat(64));
    let hash_of = |raw: &Value, bars: usize| {
        let config = parse_discovery_config(raw, 8.0).unwrap();
        candidate_split_hashes(&config, bars).unwrap()[&0].1.clone()
    };
    let base = walk_forward_runner_config(7, &dataset_hash);
    let reference = hash_of(&base, 240);
    assert_eq!(hash_of(&base, 240), reference, "deterministic");
    let mut seen = std::collections::BTreeSet::from([reference]);
    let mut variants = vec![
        ("one more bar", base.clone(), 241),
        (
            "no fold declaration",
            runner_config(7, &dataset_hash, 1),
            240,
        ),
    ];
    for (label, section, field, delta) in [
        ("holding allowance", "embargo", "holdingAllowanceBars", 1),
        ("minimum train", "walkForward", "minimumTrainBars", 1),
        ("fold validation", "walkForward", "foldValidationBars", 1),
        ("fold count", "walkForward", "foldCount", -1),
    ] {
        let mut changed = base.clone();
        changed[section][field] = json!(base[section][field].as_i64().unwrap() + delta);
        variants.push((label, changed, 240));
    }
    for (label, raw, bars) in variants {
        assert!(
            seen.insert(hash_of(&raw, bars)),
            "{label} must change splitHash"
        );
    }
}

#[test]
fn v3_ineligible_declaration_rejects_before_run_or_attempt_write() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let db = migrated_db();
    let candles = alternating_candles(96, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let runner = owned_runner(&db, &dir, Arc::new(ProductionExecutor));
    let mut config = walk_forward_runner_config(dataset_id, &dataset_hash);
    config["walkForward"]["foldValidationBars"] = json!(10);
    let error = runner
        .start(db.clone(), Arc::new(RecordingSink::new(db.clone())), config)
        .unwrap_err()
        .to_string();
    assert!(error.contains("NOT_ELIGIBLE"), "{error}");
    let conn = db.lock().unwrap();
    let runs: i64 = conn
        .query_row("SELECT COUNT(*) FROM discovery_runs", [], |r| r.get(0))
        .unwrap();
    let attempts: i64 = conn
        .query_row("SELECT COUNT(*) FROM research_attempts", [], |r| r.get(0))
        .unwrap();
    assert_eq!((runs, attempts), (0, 0));
}

struct NoFoldExecutor;

impl CandidateExecutor for NoFoldExecutor {
    fn execute(&self, work: &CandidateWork) -> Result<CandidateExecutionOutput, String> {
        execute_candidate(&ExecuteCandidateArgs {
            config: &work.config,
            candidate: &work.candidate,
            tested_combinations: work.tested_combinations,
            strategy_id: work.strategy_id,
            dataset: ExecutionDataset {
                id: work.dataset.id,
                content_hash: &work.dataset.content_hash,
                interval: &work.dataset.interval,
            },
            candles: &work.candles,
        })
        .map_err(|error| error.to_string())
    }
}

#[test]
fn v3_result_without_fold_evidence_cannot_complete_an_attempt() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let db = migrated_db();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let runner = owned_runner(&db, &dir, Arc::new(NoFoldExecutor));
    let run_id = runner
        .start(
            db.clone(),
            Arc::new(RecordingSink::new(db.clone())),
            walk_forward_runner_config(dataset_id, &dataset_hash),
        )
        .unwrap();
    wait_for_status(&runner, &db, run_id, RunStatus::Failed);
    wait_for_coordinator_exit(&runner, run_id);
    let run = discovery::get_discovery_run(&db.lock().unwrap(), run_id).unwrap();
    assert!(run
        .error_message
        .unwrap()
        .contains("walk-forward evidence does not match"));
    let attempt = attempts_of(&db, run_id).remove(0);
    assert_eq!(attempt.status, AttemptStatus::Failed);
    assert!(attempt.result_artifact.is_none());
}

#[test]
fn a_run_freezes_its_hypothesis_and_one_attempt_per_candidate_with_the_enqueue() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let candles = alternating_candles(240, 1_577_836_800_000);
    let db = migrated_db();
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let (started_tx, started_rx) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let runner = owned_runner(
        &db,
        &dir,
        Arc::new(PermittedProductionExecutor {
            started: started_tx,
            gate: gate.clone(),
        }),
    );

    let run_id = runner
        .start(
            db.clone(),
            Arc::new(RecordingSink::new(db.clone())),
            runner_config(dataset_id, &dataset_hash, 2),
        )
        .unwrap();
    // Before any candidate ran: the hypothesis and both attempts exist.
    assert_eq!(started_rx.recv_timeout(TEST_TIMEOUT).unwrap(), 0);
    let attempts = attempts_of(&db, run_id);
    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[0].status,
        AttemptStatus::Running,
        "candidate 0 is claimed"
    );
    assert_eq!(
        attempts[1].status,
        AttemptStatus::Submitted,
        "candidate 1 waits"
    );
    assert_eq!(attempts[0].attempt_key, "run:1:candidate:0");
    assert_eq!(
        attempts[0].hypothesis_id, attempts[1].hypothesis_id,
        "both candidates vary ONE base: one hypothesis"
    );
    assert_eq!(attempts[0].input_fingerprint["datasetHash"], dataset_hash);
    assert_ne!(
        attempts[0].input_fingerprint["strategyHash"],
        attempts[1].input_fingerprint["strategyHash"]
    );
    assert_eq!(
        attempts[0].input_fingerprint["configHash"],
        attempts[1].input_fingerprint["configHash"]
    );
    assert_eq!(
        attempts[0].engine_fingerprint["package"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(attempts[0].engine_fingerprint["configContracts"]["gate"].is_string());
    assert!(attempts[0].result_artifact.is_none());
    let hypothesis = {
        let conn = db.lock().unwrap();
        history::get_hypothesis(&conn, attempts[0].hypothesis_id)
            .unwrap()
            .expect("frozen before execution")
    };
    assert_eq!(hypothesis.source, "discovery");
    assert_eq!(
        hypothesis.variation_kind.as_deref(),
        Some("param-sweep:fastMA")
    );
    assert!(
        hypothesis.mechanism.contains("entry on priceAboveSlow"),
        "{}",
        hypothesis.mechanism
    );
    assert_eq!(hypothesis.applicability["datasetHash"], dataset_hash);
    assert!(hypothesis.strategy_hash.starts_with("strategy-doc-v1:"));

    gate.release();
    assert_eq!(started_rx.recv_timeout(TEST_TIMEOUT).unwrap(), 1);
    gate.release();
    wait_for_status(&runner, &db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(&runner, run_id);

    // Completed: every attempt names its artifact, and the artifact is the
    // complete result, readable and checksum-verified.
    let attempts = attempts_of(&db, run_id);
    let store = runner.artifact_store().unwrap();
    for attempt in &attempts {
        assert_eq!(attempt.status, AttemptStatus::Completed);
        assert!(attempt.finished_at.is_some());
        let stored = attempt
            .result_artifact
            .as_ref()
            .expect("an artifact per completed attempt");
        assert_eq!(stored.reference.kind, CANDIDATE_RESULT_VERSION);
        let document: Value =
            serde_json::from_slice(&store.read(&stored.reference).unwrap()).unwrap();
        assert_eq!(document["version"], CANDIDATE_RESULT_VERSION);
        assert!(document.get("walkForward").is_none());
        assert_eq!(document["attemptKey"], attempt.attempt_key);
        assert_eq!(document["strategy"]["id"], attempt.strategy_id);
        assert!(document["train"]["summary"]["trade_count"].is_number());
        assert!(document["validation"]["trades"].is_array());
        assert_eq!(document["record"]["strategy_id"], attempt.strategy_id);
        let outcome = attempt.outcome.as_ref().unwrap();
        assert_eq!(outcome["gatePassed"], document["digest"]["gatePassed"]);
        assert!(outcome["recordId"].is_number());
    }
    // Nothing unreferenced is left behind by a clean run.
    let referenced = history::referenced_artifact_paths(&db.lock().unwrap()).unwrap();
    assert_eq!(referenced.len(), 2);
    assert_eq!(
        store.unreferenced(&referenced).unwrap(),
        Vec::<String>::new()
    );
}

/// P05 acceptance: "a re-run does not overwrite the old detail; old and new
/// projections agree". The projection tables are upserted by the second run
/// (same strategy, dataset, segment → same summary id); the first run's
/// attempt, artifact, and full trades are still there, byte for byte.
#[test]
fn a_rerun_replaces_the_projection_but_keeps_the_earlier_attempts_artifact() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let candles = alternating_candles(240, 1_577_836_800_000);
    let db = migrated_db();
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let runner = owned_runner(&db, &dir, Arc::new(ProductionExecutor));
    let store = runner.artifact_store().unwrap().clone();

    let first_run = run_to_completion(&runner, &db, runner_config(dataset_id, &dataset_hash, 1));
    let first = attempts_of(&db, first_run).remove(0);
    let first_artifact = first.result_artifact.clone().unwrap();
    let first_bytes = store.read(&first_artifact.reference).unwrap();
    let first_projection = projection(&db, first.strategy_id, dataset_id, "train");

    let second_run = run_to_completion(&runner, &db, runner_config(dataset_id, &dataset_hash, 1));
    assert_ne!(second_run, first_run);
    let second = attempts_of(&db, second_run).remove(0);
    assert_eq!(
        second.strategy_id, first.strategy_id,
        "the same candidate strategy row"
    );
    assert_eq!(
        second.hypothesis_id, first.hypothesis_id,
        "the same hypothesis, not a second copy"
    );
    assert_ne!(second.id, first.id, "a new attempt");
    let second_artifact = second.result_artifact.clone().unwrap();
    assert_ne!(
        second_artifact.reference.sha256, first_artifact.reference.sha256,
        "each attempt's own record"
    );

    // The projection was overwritten in place (same row id, same key)...
    let second_projection = projection(&db, first.strategy_id, dataset_id, "train");
    assert_eq!(
        second_projection.0, first_projection.0,
        "the projection row is reused"
    );
    // ...and the first attempt's record is untouched and still readable.
    assert_eq!(store.read(&first_artifact.reference).unwrap(), first_bytes);
    let refreshed = {
        let conn = db.lock().unwrap();
        history::get_attempt(&conn, first.id).unwrap().unwrap()
    };
    assert_eq!(refreshed, first, "the earlier attempt row did not change");
    let hypotheses = history::list_hypotheses(&db.lock().unwrap(), 10).unwrap();
    assert_eq!(hypotheses.len(), 1);

    // Old and new projections agree with their attempts: the projection now
    // shows what the SECOND attempt's artifact holds, and the first artifact
    // holds what the projection showed after the first run.
    let second_document: Value =
        serde_json::from_slice(&store.read(&second_artifact.reference).unwrap()).unwrap();
    let first_document: Value = serde_json::from_slice(&first_bytes).unwrap();
    let field = |document: &Value, name: &str| document["train"]["summary"][name].clone();
    assert_eq!(
        field(&second_document, "net_return").as_f64(),
        second_projection.1
    );
    assert_eq!(
        field(&second_document, "trade_count").as_i64(),
        second_projection.2
    );
    assert_eq!(
        field(&second_document, "score").as_f64(),
        second_projection.3
    );
    assert_eq!(
        field(&first_document, "net_return").as_f64(),
        first_projection.1
    );
    assert_eq!(
        field(&first_document, "trade_count").as_i64(),
        first_projection.2
    );
    // Deterministic engine: the two attempts computed the same numbers, and
    // only their identity differs — which is exactly why both must be kept.
    assert_eq!(first_document["train"], second_document["train"]);
    assert_ne!(first_document["attemptKey"], second_document["attemptKey"]);
}

/// P05 acceptance: "a failure is traceable". The candidate that failed and
/// the ones the run's failure took with it each keep the reason; a
/// cancelled run's unfinished attempts are skipped with theirs. Terminal
/// rows never change afterwards.
#[test]
fn failed_and_cancelled_attempts_keep_their_reasons_and_stay_frozen() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    let candles = alternating_candles(240, 1_577_836_800_000);
    let db = migrated_db();
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);

    // Failure: candidate 0 fails, the run fails, candidate 1 never ran.
    let (started_tx, started_rx) = mpsc::channel();
    let fail_gate = Arc::new(PermitGate::new());
    let late_gate = Arc::new(PermitGate::new());
    let runner = owned_runner(
        &db,
        &dir,
        Arc::new(FailThenLateExecutor {
            started: started_tx,
            fail_gate: fail_gate.clone(),
            late_gate: late_gate.clone(),
        }),
    );
    let mut config = runner_config(dataset_id, &dataset_hash, 2);
    config["maxConcurrency"] = json!(1);
    let run_id = runner
        .start(db.clone(), Arc::new(RecordingSink::new(db.clone())), config)
        .unwrap();
    assert_eq!(started_rx.recv_timeout(TEST_TIMEOUT).unwrap(), 0);
    fail_gate.release();
    wait_for_status(&runner, &db, run_id, RunStatus::Failed);
    wait_for_coordinator_exit(&runner, run_id);
    let attempts = attempts_of(&db, run_id);
    assert_eq!(attempts.len(), 2);
    for attempt in &attempts {
        assert_eq!(attempt.status, AttemptStatus::Failed, "{attempt:?}");
        let reason = attempt.outcome.as_ref().unwrap()["error"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            reason.contains("candidate 0 execution failed")
                && reason.contains("injected candidate failure"),
            "{reason}"
        );
        assert!(attempt.result_artifact.is_none());
    }
    late_gate.release();

    // Cancel: a paused run's remaining candidates are skipped with the reason.
    let (started_tx, started_rx) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let runner = DiscoveryRunner {
        executor: Arc::new(PermittedProductionExecutor {
            started: started_tx,
            gate: gate.clone(),
        }),
        ..runner
    };
    let run_id = runner
        .start(
            db.clone(),
            Arc::new(RecordingSink::new(db.clone())),
            runner_config(dataset_id, &dataset_hash, 2),
        )
        .unwrap();
    assert_eq!(started_rx.recv_timeout(TEST_TIMEOUT).unwrap(), 0);
    runner
        .cancel(&db, Arc::new(RecordingSink::new(db.clone())), run_id)
        .unwrap();
    gate.release();
    wait_for_status(&runner, &db, run_id, RunStatus::Cancelled);
    wait_for_coordinator_exit(&runner, run_id);
    let attempts = attempts_of(&db, run_id);
    assert!(
        attempts
            .iter()
            .all(|attempt| attempt.status == AttemptStatus::Skipped),
        "{attempts:?}"
    );
    assert_eq!(
        attempts[1].outcome.as_ref().unwrap()["reason"],
        "run cancelled before this candidate ran"
    );

    // Frozen: the triggers refuse every edit of a terminal row, of a frozen
    // column, and every delete — for attempts, hypotheses, and artifacts.
    let conn = db.lock().unwrap();
    let refused = |sql: &str| conn.execute(sql, []).expect_err(sql).to_string();
    assert!(
        refused("UPDATE research_attempts SET status = 'completed' WHERE status = 'skipped'")
            .contains("frozen")
    );
    assert!(
        refused("UPDATE research_attempts SET status = 'submitted' WHERE status = 'failed'")
            .contains("frozen")
    );
    assert!(
        refused("UPDATE research_attempts SET input_fingerprint_json = '{}'").contains("frozen")
    );
    assert!(refused("DELETE FROM research_attempts").contains("never deleted"));
    assert!(
        refused("UPDATE hypotheses SET mechanism = 'rewritten after the fact'")
            .contains("immutable")
    );
    assert!(refused("DELETE FROM hypotheses").contains("never deleted"));
}

/// The hypothesis is registered once per content; the same draft is the
/// same row, a different one is a new row, and a draft without a mechanism
/// or failure modes is refused.
#[test]
fn a_hypothesis_registers_once_per_content_and_must_state_its_mechanism_and_failure_modes() {
    let db = migrated_db();
    let conn = db.lock().unwrap();
    let draft = HypothesisDraft {
        source: "manual".into(),
        mechanism: "trend persistence after a breakout".into(),
        applicability: json!({ "interval": "1d" }),
        failure_modes: "range-bound regimes; fee drag on frequent exits".into(),
        strategy_hash: "strategy-v2:abc".into(),
        strategy_id: None,
        parent_strategy_id: None,
        variation_kind: Some("manual".into()),
    };
    let (id, created) = history::register_hypothesis(&conn, &draft).unwrap();
    assert!(created);
    let (again, created_again) = history::register_hypothesis(&conn, &draft).unwrap();
    assert_eq!(
        (again, created_again),
        (id, false),
        "a repeated request adds nothing"
    );
    let mut varied = draft.clone();
    varied.failure_modes.push_str("; and low liquidity");
    let (other, _) = history::register_hypothesis(&conn, &varied).unwrap();
    assert_ne!(other, id);
    assert_eq!(history::list_hypotheses(&conn, 10).unwrap().len(), 2);
    let row = history::get_hypothesis(&conn, id).unwrap().unwrap();
    assert_eq!(row.hypothesis_hash, draft.hash().unwrap());
    assert_eq!(row.version, crate::research::HYPOTHESIS_VERSION);

    let mut blank = draft.clone();
    blank.failure_modes = "  ".into();
    assert!(history::register_hypothesis(&conn, &blank).is_err());
    let mut bad_source = draft.clone();
    bad_source.source = "oracle".into();
    assert!(history::register_hypothesis(&conn, &bad_source).is_err());
}

/// Crash recovery requeues an interrupted attempt with its jobs: the same
/// attempt (same key, same fingerprints) is submitted again, not a new one.
#[test]
fn recovery_requeues_an_interrupted_attempt_as_the_same_attempt() {
    let db = migrated_db();
    {
        let conn = db.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO datasets (exchange, symbol, interval, start_time, end_time, candle_count, source, dataset_hash)
             VALUES ('t', 'T', '1h', 1, 2, 0, 'import', 'dataset-content-v2:aa');
             INSERT INTO strategy_def (name, type, original_definition_json, source, strategy_hash)
             VALUES ('s', 'params', '{}', 'manual', 'strategy-v2:bb');
             INSERT INTO discovery_runs (id, name, status, config_json, started_at)
             VALUES (7, 'orphan', 'running', '{}', datetime('now'));
             INSERT INTO discovery_jobs (discovery_run_id, strategy_id, dataset_id, segment, status, candidate_index)
             VALUES (7, 1, 1, 'train', 'running', 0), (7, 1, 1, 'validation', 'running', 0);
             INSERT INTO hypotheses (hypothesis_hash, version, source, mechanism, applicability_json, failure_modes, strategy_hash, content_json)
             VALUES ('h', 'hypothesis-v1', 'discovery', 'm', '{}', 'f', 'strategy-doc-v1:x', '{}');
             INSERT INTO research_attempts (attempt_key, hypothesis_id, strategy_id, dataset_id, discovery_run_id, candidate_index, status, input_fingerprint_json, engine_fingerprint_json)
             VALUES ('run:7:candidate:0', 1, 1, 1, 7, 0, 'running', '{\"k\":1}', '{\"e\":1}');",
        )
        .unwrap();
    }
    let report = DiscoveryRunner::default().recover_orphans(&db).unwrap();
    assert_eq!(
        report,
        RecoveryReport {
            runs_paused: 1,
            jobs_requeued: 2
        }
    );
    let conn = db.lock().unwrap();
    let attempt = history::get_attempt_by_key(&conn, "run:7:candidate:0")
        .unwrap()
        .unwrap();
    assert_eq!(attempt.status, AttemptStatus::Submitted);
    assert_eq!(
        attempt.input_fingerprint,
        json!({ "k": 1 }),
        "the same attempt, fingerprints intact"
    );
    assert_eq!(
        history::list_attempts(&conn, &AttemptFilter::default())
            .unwrap()
            .len(),
        1,
        "no second attempt"
    );
}

/// A database upgraded from 0006 can contain a paused run and queued jobs but
/// no P05 rows. It must not execute invisibly: a direct production claim
/// fails closed, while resume freezes the reconstructible queued lineage in
/// the same transaction that makes the run claimable.
#[test]
fn a_pre_0007_paused_run_gets_lineage_before_resume_and_cannot_bypass_it() {
    let dir = fresh_dir();
    let _guard = TempDir(dir.clone());
    std::fs::create_dir_all(&dir).unwrap();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let db = migrated_db();
    let (dataset_id, dataset_hash) = import_dataset(&db, &candles);
    let runner = owned_runner(&db, &dir, Arc::new(ProductionExecutor));
    let epoch = runner.epoch();
    let raw = runner_config(dataset_id, &dataset_hash, 2);
    let config = parse_discovery_config(&raw, logical_cores() as f64).unwrap();
    let plan = enumerate_candidates(&config).unwrap();

    let run_id = {
        let mut conn = db.lock().unwrap();
        let mut specs = Vec::new();
        for candidate in &plan.candidates {
            let strategy = StrategyDef {
                id: None,
                name: format!("legacy candidate {}", candidate.index),
                kind: "params".into(),
                dsl_json: None,
                original_definition_json: serde_json::to_string(&candidate.strategy).unwrap(),
                param_schema_json: None,
                source: "sweep".into(),
                ai_prompt_hash: None,
                strategy_hash: candidate.strategy_hash.clone(),
                lifecycle: "candidate".into(),
                parent_strategy_id: None,
            };
            let strategy_id =
                repositories::get_or_insert_verified_runner_strategy(&conn, epoch, &strategy)
                    .unwrap();
            specs.push(CandidateJobSpec {
                candidate_index: candidate.index,
                strategy_id,
                dataset_id,
            });
        }
        let run_id = discovery::create_discovery_run(
            &conn,
            epoch,
            "pre-0007 paused run",
            &serde_json::to_string(&raw).unwrap(),
        )
        .unwrap();
        discovery::start_discovery_run(&mut conn, epoch, run_id, &specs).unwrap();
        assert!(history::list_attempts(&conn, &AttemptFilter::default())
            .unwrap()
            .is_empty());

        let error = discovery::claim_candidate_jobs_with_attempt(&conn, epoch, run_id, 0)
            .expect_err("production claim without an attempt must roll back");
        assert!(
            error.to_string().contains("no submitted research attempt"),
            "{error}"
        );
        assert!(discovery::list_discovery_jobs(&conn, run_id)
            .unwrap()
            .iter()
            .all(|job| job.status == JobStatus::Queued));

        discovery::transition_run(&conn, epoch, run_id, RunStatus::Paused).unwrap();
        run_id
    };

    let workspace_id = crate::db::runtime_ledger::workspace_id(&db.lock().unwrap()).unwrap();
    let bound = crate::research::trial_ledger_workspace::adopt(
        &mut db.lock().unwrap(),
        &dir,
        &workspace_id,
        None,
    )
    .unwrap();
    let ledger = bound.ledger;
    let runner = runner.with_trial_ledger(ledger.clone(), &workspace_id);

    runner
        .resume(db.clone(), Arc::new(RecordingSink::new(db.clone())), run_id)
        .expect("resume backfills queued lineage before executing");
    wait_for_status(&runner, &db, run_id, RunStatus::Completed);
    wait_for_coordinator_exit(&runner, run_id);

    let attempts = attempts_of(&db, run_id);
    assert_eq!(attempts.len(), 2);
    let event_ids: Vec<String> = {
        let conn = db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT trial_event_id FROM research_attempts WHERE discovery_run_id = ?1 ORDER BY candidate_index"
        ).unwrap();
        stmt.query_map([run_id], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    assert_eq!(event_ids.len(), 2);
    assert!(event_ids
        .iter()
        .all(|event| ledger.contains_event(event).unwrap()));
    assert!(attempts.iter().all(|attempt| {
        attempt.status == AttemptStatus::Completed && attempt.result_artifact.is_some()
    }));
    let store = runner.artifact_store().unwrap();
    let referenced = history::referenced_artifact_paths(&db.lock().unwrap()).unwrap();
    assert_eq!(referenced.len(), 2);
    assert_eq!(
        store.unreferenced(&referenced).unwrap(),
        Vec::<String>::new()
    );
}

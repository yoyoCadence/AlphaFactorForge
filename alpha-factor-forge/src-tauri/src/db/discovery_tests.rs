//! RUNNER-STORE-001 store behaviour: state machine, the atomic candidate
//! commit, crash recovery, and idempotency.
//!
//! `status = 'done'` is the runner's only checkpoint, so a partially applied
//! assessment would make a resumed run skip work that never actually landed.
//!
//! Reading order matters here. EVERY guard in the store rejects BEFORE writing
//! anything, so a test that triggers a guard and then asserts "nothing was
//! written" passes whether or not the rollback works. The single rollback
//! proof is `a_failure_at_the_last_write_rolls_back_jobs_lifecycle_and_progress`,
//! which injects its failure at the LAST write in the transaction; it is
//! mutation-verified against a commit-on-drop transaction. Guard tests are
//! named so they cannot be mistaken for atomicity evidence.

use rusqlite::{params, Connection};

use super::discovery::*;
use crate::db::repositories::{
    insert_validation_record_for_run, BacktestSummary, TradeRow, ValidationRecordRow,
};

fn mem_db() -> Connection {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    conn.pragma_update(None, "foreign_keys", "ON")
        .expect("enable foreign keys");
    crate::db::apply_migrations(&conn).expect("apply migrations");
    conn
}

#[test]
fn every_run_mutation_is_fenced_and_the_current_epoch_still_succeeds() {
    use crate::db::ownership::{acquire, HolderKind};
    use crate::error::AppError;

    fn snapshot(conn: &Connection) -> Vec<Vec<Vec<rusqlite::types::Value>>> {
        [
            "discovery_runs",
            "discovery_jobs",
            "strategy_def",
            "backtest_summary",
            "trades",
            "validation_records",
            "workspace_ownership",
        ]
        .iter()
        .map(|table| {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
                .unwrap();
            let columns = stmt.column_count();
            stmt.query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        })
        .collect()
    }

    for operation in [
        "create",
        "start",
        "claim",
        "progress",
        "transition",
        "complete",
        "recover",
        "cancel",
        "fail",
    ] {
        let mut conn = mem_db();
        let (dataset_id, strategies) = parents(&conn, 1);
        let run_id = if operation == "start" {
            create_discovery_run(&conn, None, "idle", "{}").unwrap()
        } else {
            started_run(&mut conn, dataset_id, &strategies)
        };
        if operation == "complete" {
            commit(
                &mut conn,
                run_id,
                0,
                &bundle(strategies[0], dataset_id, true, 50.0),
                None,
            )
            .unwrap();
        }
        if operation == "recover" {
            claim_candidate_jobs(&conn, None, run_id, 0).unwrap();
        }
        let old = acquire(&mut conn, HolderKind::DesktopEmbedded, 1).unwrap();
        let current = acquire(&mut conn, HolderKind::Service, 2).unwrap();
        let before = snapshot(&conn);
        let apply = |conn: &mut Connection, epoch| -> crate::error::AppResult<()> {
            match operation {
                "create" => create_discovery_run(conn, epoch, "new run", "{}").map(|_| ()),
                "start" => start_discovery_run(
                    conn,
                    epoch,
                    run_id,
                    &[CandidateJobSpec {
                        candidate_index: 0,
                        strategy_id: strategies[0],
                        dataset_id,
                    }],
                ),
                "claim" => claim_candidate_jobs(conn, epoch, run_id, 0).map(|_| ()),
                "progress" => update_discovery_progress(
                    conn,
                    epoch,
                    run_id,
                    RunStatus::Running,
                    &format!("{{\"version\":\"{DISCOVERY_PROGRESS_VERSION}\"}}"),
                ),
                "transition" => transition_run(conn, epoch, run_id, RunStatus::Paused),
                "complete" => complete_discovery_run(conn, epoch, run_id).map(|_| ()),
                "recover" => recover_orphaned_runs(conn, epoch).map(|_| ()),
                "cancel" => cancel_discovery_run(conn, epoch, run_id).map(|_| ()),
                "fail" => fail_discovery_run(conn, epoch, run_id, "engine failure").map(|_| ()),
                _ => unreachable!(),
            }
        };
        let stale = apply(&mut conn, Some(old.epoch));
        assert!(
            matches!(stale, Err(AppError::StaleOwner(_))),
            "{operation}: {stale:?}"
        );
        assert_eq!(
            snapshot(&conn),
            before,
            "{operation} changed rows under the old epoch"
        );
        apply(&mut conn, Some(current.epoch))
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
        assert_ne!(
            snapshot(&conn),
            before,
            "{operation} must be a real successful mutation"
        );
    }
}

/// One dataset plus `count` distinct candidate strategies.
fn parents(conn: &Connection, count: usize) -> (i64, Vec<i64>) {
    conn.execute(
        "INSERT INTO datasets
            (exchange, symbol, interval, start_time, end_time, candle_count, source, dataset_hash)
         VALUES ('test','BTCUSDT','1h',1,10,10,'test','dataset-content-v2:store-test')",
        [],
    )
    .unwrap();
    let dataset_id = conn.last_insert_rowid();
    let mut strategies = Vec::new();
    for index in 0..count {
        conn.execute(
            "INSERT INTO strategy_def
                (name, type, original_definition_json, source, strategy_hash, lifecycle)
             VALUES (?1, 'params', '{}', 'manual', ?2, 'candidate')",
            params![format!("s{index}"), format!("strategy-v2:{index:064}")],
        )
        .unwrap();
        strategies.push(conn.last_insert_rowid());
    }
    (dataset_id, strategies)
}

/// A bundle the PERSIST-001 validator accepts, carrying the given verdict.
fn bundle(
    strategy_id: i64,
    dataset_id: i64,
    passed: bool,
    score: f64,
) -> (BacktestSummary, BacktestSummary, ValidationRecordRow) {
    let output = crate::discovery_runner::execution::tests::representative_output();
    let mut train = output.train_summary;
    let mut validation = output.validation_summary;
    let mut record = output.record;
    train.strategy_id = strategy_id;
    train.dataset_id = dataset_id;
    validation.strategy_id = strategy_id;
    validation.dataset_id = dataset_id;
    record.strategy_id = strategy_id;
    record.dataset_id = dataset_id;
    let mut envelope: serde_json::Value = serde_json::from_str(&record.record_json).unwrap();
    envelope["strategyId"] = serde_json::json!(strategy_id);
    envelope["datasetId"] = serde_json::json!(dataset_id);

    if passed {
        let score_record = envelope["score"].as_object_mut().unwrap();
        for list in ["components", "penalties"] {
            for entry in score_record[list].as_array_mut().unwrap() {
                entry["weight"] = serde_json::json!(0.0);
                entry["contribution"] = serde_json::json!(0.0);
            }
        }
        score_record["components"][0]["normalized"] = serde_json::json!(1.0);
        score_record["components"][0]["weight"] = serde_json::json!(score);
        score_record["components"][0]["contribution"] = serde_json::json!(score);
        for value in score_record["config"]["weights"]
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            *value = serde_json::json!(0.0);
        }
        score_record["config"]["weights"]["cagr"] = serde_json::json!(score);
        score_record["score"] = serde_json::json!(score);
        validation.score = Some(score);
        validation.score_breakdown_json = Some(serde_json::to_string(&envelope["score"]).unwrap());
        record.score = Some(score);
    } else {
        envelope["gatePassed"] = serde_json::json!(false);
        envelope["gate"]["pass"] = serde_json::json!(false);
        envelope["gate"]["criteria"][0]["pass"] = serde_json::json!(false);
        envelope["gate"]["criteria"][0]["value"] = serde_json::json!(0.0);
        envelope["contracts"]["score"] = serde_json::Value::Null;
        envelope["score"] = serde_json::Value::Null;
        validation.gate_passed = Some(false);
        validation.score = None;
        validation.score_breakdown_json = None;
        record.gate_passed = false;
        record.score = None;
    }
    record.record_json = serde_json::to_string(&envelope).unwrap();
    (train, validation, record)
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn lifecycle(conn: &Connection, strategy_id: i64) -> String {
    conn.query_row(
        "SELECT lifecycle FROM strategy_def WHERE id = ?1",
        [strategy_id],
        |r| r.get(0),
    )
    .unwrap()
}

fn started_run(conn: &mut Connection, dataset_id: i64, strategies: &[i64]) -> i64 {
    let run_id = create_discovery_run(conn, None, "run", "{}").unwrap();
    let specs: Vec<CandidateJobSpec> = strategies
        .iter()
        .enumerate()
        .map(|(index, strategy_id)| CandidateJobSpec {
            candidate_index: index as i64,
            strategy_id: *strategy_id,
            dataset_id,
        })
        .collect();
    start_discovery_run(conn, None, run_id, &specs).unwrap();
    run_id
}

// A hand-written `trade()` helper and a `NO_TRADES` constant used to live here.
// Both are gone: PERSIST-INVARIANT-001 requires a summary's `trade_count` to
// equal the rows committed with it, and PERSIST-AUDIT-001 requires it to equal
// the immutable record's metric snapshot, so no hand-made slice can be paired
// with these real fixture summaries. `fixture_trades()` below is the only
// self-consistent source.

/// The trade rows that belong to `bundle()`'s summaries.
///
/// These state-machine tests used to commit token trade slices — usually none at
/// all — beside summaries taken from `representative_output()`, a real assessment
/// whose `trade_count` is the real 179. That pairing is impossible data, and two
/// validators now say so from different directions: PERSIST-INVARIANT-001 requires
/// `trade_count` to equal the rows committed with it, and PERSIST-AUDIT-001
/// already required it to equal the immutable record's metric snapshot. Together
/// they leave exactly one self-consistent choice — commit the assessment's OWN
/// trades — which is also what the real runner does, since
/// `CandidateExecutionOutput` carries the trades belonging to each summary and the
/// coordinator commits both in one transaction. Restating the count to match a
/// token slice was tried and rejected: it satisfies one validator by
/// contradicting the other.
fn fixture_trades() -> (Vec<TradeRow>, Vec<TradeRow>) {
    let output = crate::discovery_runner::execution::tests::representative_output();
    (output.train_trades, output.validation_trades)
}

/// The same self-consistent trades, tagged so a test can tell WHICH commit's
/// rows survived. Only `reason` changes, so the count still matches the summary
/// and the immutable record.
fn labelled_fixture_trades(label: &str) -> (Vec<TradeRow>, Vec<TradeRow>) {
    let (mut train, mut validation) = fixture_trades();
    for trade in train.iter_mut().chain(validation.iter_mut()) {
        trade.reason = Some(label.to_owned());
    }
    (train, validation)
}

fn commit(
    conn: &mut Connection,
    run_id: i64,
    candidate_index: i64,
    bundle: &(BacktestSummary, BacktestSummary, ValidationRecordRow),
    progress_json: Option<&str>,
) -> crate::error::AppResult<i64> {
    let (train_trades, validation_trades) = fixture_trades();
    commit_candidate_assessment(
        conn,
        &CandidateAssessment {
            run_id,
            candidate_index,
            train_summary: &bundle.0,
            train_trades: &train_trades,
            validation_summary: &bundle.1,
            validation_trades: &validation_trades,
            record: &bundle.2,
            progress_json,
            epoch: None,
        },
    )
}

// ---------- run lifecycle ----------

#[test]
fn starting_a_run_queues_both_segment_rows_per_candidate() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    let jobs = list_discovery_jobs(&conn, run_id).unwrap();
    assert_eq!(jobs.len(), 4, "two candidates x train+validation");
    assert!(jobs.iter().all(|j| j.status == JobStatus::Queued));
    // A Test row cannot exist: Segment has no Test variant to construct.
    assert_eq!(
        jobs.iter().filter(|j| j.segment == Segment::Train).count(),
        2
    );
    assert_eq!(
        jobs.iter()
            .filter(|j| j.segment == Segment::Validation)
            .count(),
        2
    );
    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(run.status, RunStatus::Running);
    assert!(run.started_at.is_some());
}

#[test]
fn claiming_a_candidate_moves_its_paired_jobs_together_and_returns_their_ids() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    let claimed = claim_candidate_jobs(&conn, None, run_id, 0).unwrap();
    assert_eq!(claimed.run_id, run_id);
    assert_eq!(claimed.candidate_index, 0);
    assert_eq!(claimed.strategy_id, strategies[0]);
    assert_eq!(claimed.dataset_id, dataset_id);
    assert_ne!(claimed.train_job_id, claimed.validation_job_id);

    let jobs = list_discovery_jobs(&conn, run_id).unwrap();
    let candidate_zero: Vec<_> = jobs.iter().filter(|job| job.candidate_index == 0).collect();
    assert_eq!(candidate_zero.len(), 2);
    assert!(candidate_zero
        .iter()
        .all(|job| job.status == JobStatus::Running));
    assert!(candidate_zero
        .iter()
        .any(|job| { job.segment == Segment::Train && job.id == claimed.train_job_id }));
    assert!(candidate_zero
        .iter()
        .any(|job| { job.segment == Segment::Validation && job.id == claimed.validation_job_id }));
    assert!(jobs
        .iter()
        .filter(|job| job.candidate_index == 1)
        .all(|job| job.status == JobStatus::Queued));
}

#[test]
fn a_claim_failure_rolls_back_both_job_updates() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    conn.execute_batch(
        "CREATE TRIGGER reject_validation_claim
         AFTER UPDATE OF status ON discovery_jobs
         WHEN OLD.segment = 'validation' AND NEW.status = 'running'
         BEGIN SELECT RAISE(ABORT, 'injected validation claim failure'); END;",
    )
    .unwrap();

    assert!(claim_candidate_jobs(&conn, None, run_id, 0).is_err());
    assert!(
        list_discovery_jobs(&conn, run_id)
            .unwrap()
            .iter()
            .all(|job| job.status == JobStatus::Queued),
        "the Train row cannot remain claimed when Validation aborts"
    );

    conn.execute_batch("DROP TRIGGER reject_validation_claim;")
        .unwrap();
    claim_candidate_jobs(&conn, None, run_id, 0).unwrap();
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .all(|job| job.status == JobStatus::Running));
}

#[test]
fn a_claim_rejects_broken_nonqueued_and_nonrunning_pairs() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    conn.execute(
        "DELETE FROM discovery_jobs
         WHERE discovery_run_id = ?1 AND candidate_index = 0 AND segment = 'validation'",
        [run_id],
    )
    .unwrap();
    assert!(claim_candidate_jobs(&conn, None, run_id, 0).is_err());
    let survivor = list_discovery_jobs(&conn, run_id)
        .unwrap()
        .into_iter()
        .find(|job| job.candidate_index == 0)
        .unwrap();
    assert_eq!(survivor.status, JobStatus::Queued);

    transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();
    assert!(
        claim_candidate_jobs(&conn, None, run_id, 1).is_err(),
        "a paused run cannot accept a late claim"
    );
    transition_run(&conn, None, run_id, RunStatus::Running).unwrap();
    claim_candidate_jobs(&conn, None, run_id, 1).unwrap();
    assert!(
        claim_candidate_jobs(&conn, None, run_id, 1).is_err(),
        "an already-running pair cannot be claimed twice"
    );

    cancel_discovery_run(&conn, None, run_id).unwrap();
    assert!(
        claim_candidate_jobs(&conn, None, run_id, 1).is_err(),
        "a terminal run cannot accept a late claim"
    );
}

#[test]
fn progress_updates_require_the_version_and_expected_active_status() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    let running = r#"{"version":"discovery-progress-v1","completedCandidates":0}"#;
    update_discovery_progress(&conn, None, run_id, RunStatus::Running, running).unwrap();
    assert_eq!(
        get_discovery_run(&conn, run_id)
            .unwrap()
            .progress_json
            .as_deref(),
        Some(running)
    );

    assert!(update_discovery_progress(
        &conn,
        None,
        run_id,
        RunStatus::Running,
        r#"{"version":"wrong"}"#
    )
    .is_err());
    transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();
    let stale = r#"{"version":"discovery-progress-v1","completedCandidates":1}"#;
    assert!(
        update_discovery_progress(&conn, None, run_id, RunStatus::Running, stale).is_err(),
        "a stale running writer cannot overwrite paused progress"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id)
            .unwrap()
            .progress_json
            .as_deref(),
        Some(running)
    );

    update_discovery_progress(&conn, None, run_id, RunStatus::Paused, stale).unwrap();
    assert_eq!(
        get_discovery_run(&conn, run_id)
            .unwrap()
            .progress_json
            .as_deref(),
        Some(stale)
    );
    assert!(
        update_discovery_progress(&conn, None, run_id, RunStatus::Completed, stale).is_err(),
        "terminal statuses are not valid progress-writer expectations"
    );
}

#[test]
fn only_one_non_terminal_run_may_exist_globally() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let first = started_run(&mut conn, dataset_id, &strategies);

    // A second idle draft is fine — idle holds no slot.
    let second = create_discovery_run(&conn, None, "second", "{}").unwrap();
    let specs = [CandidateJobSpec {
        candidate_index: 0,
        strategy_id: strategies[0],
        dataset_id,
    }];
    assert!(
        start_discovery_run(&mut conn, None, second, &specs).is_err(),
        "a second running run must be refused"
    );

    // Pausing keeps the slot occupied.
    transition_run(&conn, None, first, RunStatus::Paused).unwrap();
    assert!(start_discovery_run(&mut conn, None, second, &specs).is_err());

    // Only a terminal first run frees the slot. A paused run cancels too.
    cancel_discovery_run(&conn, None, first).unwrap();
    start_discovery_run(&mut conn, None, second, &specs).unwrap();
    assert_eq!(
        active_discovery_run(&conn).unwrap().map(|r| r.id),
        Some(second)
    );
}

#[test]
fn a_refused_start_leaves_no_partial_job_set() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    started_run(&mut conn, dataset_id, &strategies);
    let blocked = create_discovery_run(&conn, None, "blocked", "{}").unwrap();

    let specs = [CandidateJobSpec {
        candidate_index: 0,
        strategy_id: strategies[0],
        dataset_id,
    }];
    assert!(start_discovery_run(&mut conn, None, blocked, &specs).is_err());
    assert_eq!(
        list_discovery_jobs(&conn, blocked).unwrap().len(),
        0,
        "the whole start rolled back"
    );
    assert_eq!(
        get_discovery_run(&conn, blocked).unwrap().status,
        RunStatus::Idle
    );
}

#[test]
fn completion_is_reachable_only_through_the_deriving_path() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // `running -> completed` is absent from the transition table, so a caller
    // cannot mark a run complete while skipping the best-strategy derivation.
    assert!(
        transition_run(&conn, None, run_id, RunStatus::Completed).is_err(),
        "completion must go through complete_discovery_run"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running
    );
}

#[test]
fn a_run_with_unfinished_jobs_cannot_be_completed() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // Only candidate 0 finished; candidate 1 is still queued.
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();
    let blocked = complete_discovery_run(&mut conn, None, run_id);
    assert!(blocked.is_err(), "a draining queue blocks completion");
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running,
        "the refused completion left the run running"
    );

    // Cancelling is terminal, so completion is refused — but note this is the
    // STATUS guard talking, not the job-state one. The skipped-job rule is
    // proved separately below, where the run is still running.
    cancel_discovery_run(&conn, None, run_id).unwrap();
    assert!(complete_discovery_run(&mut conn, None, run_id).is_err());
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Cancelled,
        "cancel is terminal; completion never overwrites it"
    );
}

/// `skipped` is NOT `done`: a run that assessed only some of its candidates
/// must not masquerade as completed, or its derived winner would be the best
/// of a partial field.
///
/// The job is skipped by direct SQL while the run is still RUNNING. Going
/// through `cancel_discovery_run` would make the run terminal, and completion
/// would then be refused by the status guard — passing without ever reaching
/// the rule under test. Today `skipped` only arises from cancellation, so this
/// guard is defence in depth against a tampered row or a future code path.
#[test]
fn a_skipped_candidate_does_not_count_as_assessed() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();
    conn.execute(
        "UPDATE discovery_jobs SET status = 'skipped'
         WHERE discovery_run_id = ?1 AND candidate_index = 1",
        [run_id],
    )
    .unwrap();

    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running,
        "the status guard must not be what refuses this"
    );
    let error = complete_discovery_run(&mut conn, None, run_id)
        .expect_err("a skipped candidate is not an assessed one");
    assert!(
        error.to_string().contains("skipped"),
        "the refusal names the skipped jobs: {error}"
    );
}

/// Completion means every candidate was assessed, so all jobs must be `done`.
#[test]
fn completion_requires_every_job_done() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    for (index, strategy_id) in strategies.iter().enumerate() {
        commit(
            &mut conn,
            run_id,
            index as i64,
            &bundle(*strategy_id, dataset_id, index == 0, 1.5),
            None,
        )
        .unwrap();
    }
    assert_eq!(
        complete_discovery_run(&mut conn, None, run_id).unwrap(),
        Some(strategies[0])
    );
}

#[test]
fn illegal_state_transitions_are_refused() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    assert!(transition_run(&conn, None, run_id, RunStatus::Idle).is_err());
    transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();
    // paused reaches a terminal state only via running or cancel.
    assert!(transition_run(&conn, None, run_id, RunStatus::Completed).is_err());
    assert!(transition_run(&conn, None, run_id, RunStatus::Failed).is_err());
    transition_run(&conn, None, run_id, RunStatus::Running).unwrap();
    cancel_discovery_run(&conn, None, run_id).unwrap();
    for target in [RunStatus::Running, RunStatus::Paused, RunStatus::Completed] {
        assert!(
            transition_run(&conn, None, run_id, target).is_err(),
            "a terminal run must not move to {}",
            target.as_str()
        );
    }
}

#[test]
fn duplicate_candidate_segment_jobs_are_impossible() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    let duplicate = conn.execute(
        "INSERT INTO discovery_jobs
            (discovery_run_id, candidate_index, strategy_id, dataset_id, segment, status)
         VALUES (?1, 0, ?2, ?3, 'train', 'queued')",
        params![run_id, strategies[0], dataset_id],
    );
    assert!(duplicate.is_err(), "(run, candidate, segment) is unique");

    // The same candidate index in a DIFFERENT run stays legal.
    cancel_discovery_run(&conn, None, run_id).unwrap();
    let other = create_discovery_run(&conn, None, "other", "{}").unwrap();
    start_discovery_run(
        &mut conn,
        None,
        other,
        &[CandidateJobSpec {
            candidate_index: 0,
            strategy_id: strategies[0],
            dataset_id,
        }],
    )
    .unwrap();
}

#[test]
fn start_rejects_empty_duplicate_or_negative_candidate_indexes() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = create_discovery_run(&conn, None, "run", "{}").unwrap();
    let spec = |index: i64| CandidateJobSpec {
        candidate_index: index,
        strategy_id: strategies[0],
        dataset_id,
    };
    assert!(start_discovery_run(&mut conn, None, run_id, &[]).is_err());
    assert!(start_discovery_run(&mut conn, None, run_id, &[spec(-1)]).is_err());
    assert!(start_discovery_run(&mut conn, None, run_id, &[spec(0), spec(0)]).is_err());
    assert_eq!(list_discovery_jobs(&conn, run_id).unwrap().len(), 0);
}

// ---------- the atomic candidate commit ----------

/// P03a (contract §1.3): a result produced under an epoch the workspace has
/// since left is refused INSIDE the commit transaction — no summary, trade,
/// record, job, or lifecycle write happens — while the current epoch's
/// identical commit succeeds.
#[test]
fn a_candidate_from_a_previous_epoch_is_refused_before_any_write() {
    use crate::db::ownership::{acquire, HolderKind};

    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    let b = bundle(strategies[0], dataset_id, true, 1.5);
    let (train_trades, validation_trades) = fixture_trades();

    let old = acquire(&mut conn, HolderKind::DesktopEmbedded, 1).unwrap();
    let new = acquire(&mut conn, HolderKind::Service, 2).unwrap();
    assert_eq!((old.epoch, new.epoch), (1, 2));

    let assessment = |epoch: Option<i64>| CandidateAssessment {
        run_id,
        candidate_index: 0,
        train_summary: &b.0,
        train_trades: &train_trades,
        validation_summary: &b.1,
        validation_trades: &validation_trades,
        record: &b.2,
        progress_json: Some("{\"done\":1}"),
        epoch,
    };

    let stale = commit_candidate_assessment(&mut conn, &assessment(Some(old.epoch)));
    assert!(
        matches!(stale, Err(crate::error::AppError::StaleOwner(_))),
        "got {stale:?}"
    );
    assert_eq!(count(&conn, "backtest_summary"), 0, "no summary written");
    assert_eq!(count(&conn, "trades"), 0, "no trade written");
    assert_eq!(count(&conn, "validation_records"), 0, "no record written");
    assert!(
        list_discovery_jobs(&conn, run_id)
            .unwrap()
            .iter()
            .all(|j| j.status == JobStatus::Queued),
        "jobs untouched"
    );
    assert_eq!(lifecycle(&conn, strategies[0]), "candidate", "no promotion");

    commit_candidate_assessment(&mut conn, &assessment(Some(new.epoch)))
        .expect("the current epoch commits the same assessment");
    assert_eq!(count(&conn, "validation_records"), 1);
}

#[test]
fn committing_a_candidate_writes_the_whole_assessment() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    let b = bundle(strategies[0], dataset_id, true, 1.5);

    let record_id = commit(&mut conn, run_id, 0, &b, Some("{\"done\":1}")).unwrap();

    assert!(record_id > 0);
    assert_eq!(count(&conn, "backtest_summary"), 2);
    assert_eq!(count(&conn, "validation_records"), 1);

    let jobs = list_discovery_jobs(&conn, run_id).unwrap();
    assert!(jobs.iter().all(|j| j.status == JobStatus::Done));
    assert!(
        jobs.iter().all(|j| j.result_id.is_some()),
        "each job points at its own summary"
    );
    assert_ne!(jobs[0].result_id, jobs[1].result_id);

    let linked: i64 = conn
        .query_row(
            "SELECT discovery_run_id FROM validation_records WHERE id = ?1",
            [record_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(linked, run_id);
    // P01: the typed read path exposes the same link, so the Results Explorer
    // can label a runner assessment with its work id without a raw query.
    let read = crate::db::repositories::get_validation_record(&conn, record_id).unwrap();
    assert_eq!(read.discovery_run_id, Some(run_id));
    assert_eq!(lifecycle(&conn, strategies[0]), "validated");
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().progress_json,
        Some("{\"done\":1}".into())
    );
}

/// P05 acceptance follow-up: the production commit path may never turn jobs
/// into a durable checkpoint when the corresponding attempt is missing. The
/// artifact row is inserted before the history update, so this also proves the
/// entire transaction rolls back at that final audit-integrity guard.
#[test]
fn a_production_commit_without_an_attempt_rolls_back_every_write() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    let bundle = bundle(strategies[0], dataset_id, true, 1.5);
    let (train_trades, validation_trades) = fixture_trades();
    let artifact = crate::research::artifacts::ArtifactRef {
        kind: crate::research::CANDIDATE_RESULT_VERSION.into(),
        sha256: "a".repeat(64),
        byte_len: 2,
        relative_path: format!("aa/{}.json", "a".repeat(64)),
    };

    let error = commit_candidate_assessment_with_artifact(
        &mut conn,
        &CandidateAssessment {
            run_id,
            candidate_index: 0,
            train_summary: &bundle.0,
            train_trades: &train_trades,
            validation_summary: &bundle.1,
            validation_trades: &validation_trades,
            record: &bundle.2,
            progress_json: Some("{\"done\":1}"),
            epoch: None,
        },
        Some(&artifact),
    )
    .expect_err("a missing research attempt must fail the production commit");

    assert!(
        error.to_string().contains("no unfinished research attempt"),
        "{error}"
    );
    assert_eq!(count(&conn, "backtest_summary"), 0);
    assert_eq!(count(&conn, "trades"), 0);
    assert_eq!(count(&conn, "validation_records"), 0);
    assert_eq!(count(&conn, "research_artifacts"), 0);
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .all(|job| job.status == JobStatus::Queued && job.result_id.is_none()));
    assert_eq!(lifecycle(&conn, strategies[0]), "candidate");
}

#[test]
fn a_broken_job_pair_is_rejected_before_anything_is_written() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // Remove one paired row. This fails the identity pre-check, which runs
    // BEFORE any write — so this proves the guard, NOT the rollback. The
    // rollback is proven by `a_failure_after_the_writes_rolls_everything_back`.
    conn.execute(
        "DELETE FROM discovery_jobs
         WHERE discovery_run_id = ?1 AND candidate_index = 0 AND segment = 'validation'",
        [run_id],
    )
    .unwrap();

    let b = bundle(strategies[0], dataset_id, true, 1.5);
    assert!(commit(&mut conn, run_id, 0, &b, Some("{\"done\":1}")).is_err());

    assert_eq!(count(&conn, "backtest_summary"), 0);
    assert_eq!(count(&conn, "validation_records"), 0);
    assert_eq!(lifecycle(&conn, strategies[0]), "candidate", "no promotion");
    let remaining = list_discovery_jobs(&conn, run_id).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].status, JobStatus::Queued, "no half checkpoint");
}

/// A re-commit of an already-`done` candidate is rejected by the job-status
/// pre-check, which runs BEFORE any write.
///
/// This WAS the rollback proof, back when the earliest rejection for this
/// input was the per-run uniqueness rule on the record INSERT. Adding that
/// pre-check (PR #74 review) moved the failure earlier and silently downgraded
/// this into a guard test — caught only by re-running the commit-on-drop
/// mutation, under which it now passes. The rollback proof is
/// `a_failure_at_the_last_write_rolls_back_jobs_lifecycle_and_progress`.
#[test]
fn re_committing_a_done_candidate_is_rejected_before_any_write() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    let first = bundle(strategies[0], dataset_id, true, 1.5);
    let first_net_return = first.0.net_return.unwrap();
    // Tagged copies of the assessment's OWN trades: a token slice would
    // contradict `trade_count` and the immutable record's metric snapshot, so it
    // would be rejected up front and this test would never reach the write it
    // means to exercise.
    let (first_train_trades, first_validation_trades) = labelled_fixture_trades("first");
    let expected_trade_rows = (first_train_trades.len() + first_validation_trades.len()) as i64;
    commit_candidate_assessment(
        &mut conn,
        &CandidateAssessment {
            run_id,
            candidate_index: 0,
            train_summary: &first.0,
            train_trades: &first_train_trades,
            validation_summary: &first.1,
            validation_trades: &first_validation_trades,
            record: &first.2,
            progress_json: Some("{\"done\":1}"),
            epoch: None,
        },
    )
    .unwrap();

    // A second assessment of the same candidate with DIFFERENT payloads. The
    // summaries upsert and the trades are replaced before the record insert
    // violates the uniqueness rule.
    let mut second = bundle(strategies[0], dataset_id, true, 9.9);
    second.0.net_return = Some(-42.0);
    second.1.net_return = Some(-42.0);
    let (second_train_trades, second_validation_trades) = labelled_fixture_trades("second");
    let outcome = commit_candidate_assessment(
        &mut conn,
        &CandidateAssessment {
            run_id,
            candidate_index: 0,
            train_summary: &second.0,
            train_trades: &second_train_trades,
            validation_summary: &second.1,
            validation_trades: &second_validation_trades,
            record: &second.2,
            progress_json: Some("{\"done\":2}"),
            epoch: None,
        },
    );
    assert!(outcome.is_err(), "the second assessment must be refused");

    // Everything the failed transaction touched must show the FIRST values.
    let net: f64 = conn
        .query_row(
            "SELECT net_return FROM backtest_summary WHERE segment = 'train'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(net, first_net_return, "the stored summary is untouched");

    let reason: String = conn
        .query_row("SELECT reason FROM trades LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(reason, "first", "the stored trades are untouched");
    assert_eq!(
        count(&conn, "trades"),
        expected_trade_rows,
        "both segments' trade rows, unchanged"
    );
    assert_eq!(count(&conn, "validation_records"), 1);
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().progress_json,
        Some("{\"done\":1}".into())
    );
}

/// THE rollback proof. Every guard in this module rejects BEFORE writing, so
/// the only way to exercise the transaction's rollback is to fail at the LAST
/// write — here a trigger on the progress update. Everything written earlier
/// (summaries, trades, record, BOTH job rows, and the lifecycle promotion)
/// must be undone. Mutation-verified: setting the transaction's drop behaviour
/// to `Commit` makes this test fail.
#[test]
fn a_failure_at_the_last_write_rolls_back_jobs_lifecycle_and_progress() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // AFTER, not BEFORE: a BEFORE trigger fires while the progress row is
    // still unwritten, so it could not prove that a WRITTEN progress value
    // rolls back. Firing after the update means every write in the
    // transaction has landed before the abort.
    conn.execute_batch(
        "CREATE TRIGGER boom AFTER UPDATE OF progress_json ON discovery_runs
         WHEN NEW.progress_json = '{\"boom\":1}'
         BEGIN SELECT RAISE(ABORT, 'test-injected failure'); END;",
    )
    .unwrap();

    // The assessment's own trades, on BOTH segments, so the trade rows are
    // genuinely covered rather than trivially absent. They have to be the real
    // ones: a token slice would contradict the summary's `trade_count` and the
    // immutable record's metric snapshot, and be rejected before any write —
    // which would silently turn this rollback proof into a rejection proof.
    let b = bundle(strategies[0], dataset_id, true, 1.5);
    let (train_trades, validation_trades) = fixture_trades();
    let expected_trade_rows = (train_trades.len() + validation_trades.len()) as i64;
    assert!(expected_trade_rows > 0, "the fixture must carry trade rows");
    assert!(commit(&mut conn, run_id, 0, &b, Some("{\"boom\":1}")).is_err());

    assert_eq!(count(&conn, "backtest_summary"), 0, "summaries rolled back");
    assert_eq!(count(&conn, "trades"), 0, "trade rows rolled back");
    assert_eq!(count(&conn, "validation_records"), 0, "record rolled back");
    assert_eq!(
        lifecycle(&conn, strategies[0]),
        "candidate",
        "the lifecycle promotion rolled back"
    );
    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(run.progress_json, None, "the written progress rolled back");
    for job in list_discovery_jobs(&conn, run_id).unwrap() {
        assert_eq!(job.status, JobStatus::Queued, "job rows rolled back");
        assert_eq!(job.result_id, None);
    }

    // The assertions above are only meaningful if this input WOULD have
    // written those rows. Drop the trigger and commit the same bundle: the
    // trades and progress must now appear, proving neither assertion was
    // trivially satisfied by an empty input.
    conn.execute_batch("DROP TRIGGER boom;").unwrap();
    commit(&mut conn, run_id, 0, &b, Some("{\"done\":1}")).unwrap();
    assert_eq!(
        count(&conn, "trades"),
        expected_trade_rows,
        "the trade rows really do write"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().progress_json,
        Some("{\"done\":1}".into()),
        "the progress value really does write"
    );
}

#[test]
fn a_candidate_cannot_be_committed_twice() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    let b = bundle(strategies[0], dataset_id, true, 1.5);

    commit(&mut conn, run_id, 0, &b, None).unwrap();
    assert!(
        commit(&mut conn, run_id, 0, &b, None).is_err(),
        "the per-run uniqueness rule blocks a second assessment"
    );
    assert_eq!(count(&conn, "validation_records"), 1);
    assert_eq!(count(&conn, "backtest_summary"), 2, "no extra summary rows");
}

#[test]
fn commits_are_refused_outside_a_running_run_or_for_a_foreign_candidate() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // Candidate 0's rows name strategies[0]; another strategy is a different
    // candidate and must not be committed under this index.
    let foreign = bundle(strategies[1], dataset_id, true, 1.5);
    assert!(commit(&mut conn, run_id, 0, &foreign, None).is_err());

    // An unknown candidate index has no queued pair.
    let own = bundle(strategies[0], dataset_id, true, 1.5);
    assert!(commit(&mut conn, run_id, 99, &own, None).is_err());

    // A paused run must not absorb results.
    transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();
    assert!(commit(&mut conn, run_id, 0, &own, None).is_err());
    assert_eq!(count(&conn, "validation_records"), 0);
}

// ---------- D6 lifecycle + promotion ----------

#[test]
fn lifecycle_follows_the_gate_and_never_demotes_a_validated_strategy() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    let failing = bundle(strategies[1], dataset_id, false, 0.0);
    commit(&mut conn, run_id, 1, &failing, None).unwrap();
    assert_eq!(lifecycle(&conn, strategies[1]), "rejected");

    let passing = bundle(strategies[0], dataset_id, true, 2.0);
    commit(&mut conn, run_id, 0, &passing, None).unwrap();
    assert_eq!(lifecycle(&conn, strategies[0]), "validated");

    // A later FAILING assessment in another run must not demote it (D6).
    cancel_discovery_run(&conn, None, run_id).unwrap();
    let second = create_discovery_run(&conn, None, "second", "{}").unwrap();
    start_discovery_run(
        &mut conn,
        None,
        second,
        &[CandidateJobSpec {
            candidate_index: 0,
            strategy_id: strategies[0],
            dataset_id,
        }],
    )
    .unwrap();
    let later_failure = bundle(strategies[0], dataset_id, false, 0.0);
    commit(&mut conn, second, 0, &later_failure, None).unwrap();
    assert_eq!(
        lifecycle(&conn, strategies[0]),
        "validated",
        "a validated strategy is never demoted by a later failure"
    );
}

#[test]
fn a_rejected_strategy_is_promoted_when_it_later_passes() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let first = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        first,
        0,
        &bundle(strategies[0], dataset_id, false, 0.0),
        None,
    )
    .unwrap();
    assert_eq!(lifecycle(&conn, strategies[0]), "rejected");

    cancel_discovery_run(&conn, None, first).unwrap();
    let second = create_discovery_run(&conn, None, "second", "{}").unwrap();
    start_discovery_run(
        &mut conn,
        None,
        second,
        &[CandidateJobSpec {
            candidate_index: 0,
            strategy_id: strategies[0],
            dataset_id,
        }],
    )
    .unwrap();
    commit(
        &mut conn,
        second,
        0,
        &bundle(strategies[0], dataset_id, true, 1.0),
        None,
    )
    .unwrap();
    assert_eq!(lifecycle(&conn, strategies[0]), "validated");
}

#[test]
fn completion_picks_the_highest_scoring_gate_passer() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 3);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    for (index, (passed, score)) in [(true, 1.0), (false, 0.0), (true, 3.0)]
        .into_iter()
        .enumerate()
    {
        let b = bundle(strategies[index], dataset_id, passed, score);
        commit(&mut conn, run_id, index as i64, &b, None).unwrap();
    }

    let best = complete_discovery_run(&mut conn, None, run_id).unwrap();
    assert_eq!(best, Some(strategies[2]), "highest finite score wins");
    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(run.status, RunStatus::Completed);
    assert_eq!(run.best_strategy_id, Some(strategies[2]));
    assert!(run.completed_at.is_some());
}

#[test]
fn completion_breaks_score_ties_by_candidate_index() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    for (index, strategy_id) in strategies.iter().enumerate() {
        let b = bundle(*strategy_id, dataset_id, true, 2.0);
        commit(&mut conn, run_id, index as i64, &b, None).unwrap();
    }
    assert_eq!(
        complete_discovery_run(&mut conn, None, run_id).unwrap(),
        Some(strategies[0]),
        "an equal score resolves to the lower candidate index"
    );
}

/// D6 says the winner is the highest FINITE-score passer. `score IS NOT NULL`
/// is not that test: SQLite stores NaN as NULL but keeps +/-Infinity, and an
/// infinite score would outrank every real candidate. The commit path's
/// validator rejects non-finite scores, so this row is inserted directly —
/// which is exactly the case a public, documented-as-finite selector must
/// still survive.
#[test]
fn an_infinite_score_never_wins() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 5.0),
        None,
    )
    .unwrap();
    conn.execute(
        "INSERT INTO validation_records
            (strategy_id, dataset_id, record_version, gate_passed, score, record_json,
             discovery_run_id)
         VALUES (?1, ?2, 'validation-record-v1', 1, 9e999, '{}', ?3)",
        params![strategies[1], dataset_id, run_id],
    )
    .unwrap();

    let stored: f64 = conn
        .query_row(
            "SELECT score FROM validation_records WHERE strategy_id = ?1",
            [strategies[1]],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!stored.is_finite(), "the fixture really is infinite");
    assert_eq!(
        select_best_strategy(&conn, run_id).unwrap(),
        Some(strategies[0]),
        "the finite 5.0 wins; an infinite score is not a ranking"
    );
}

/// D5: "engine/system failure fails the run with evidence; it is not silently
/// retried." A `failed` job is finished, so a queue-drained check alone would
/// let a run whose engine broke be recorded as `completed` with no winner —
/// indistinguishable from a clean run where nothing passed.
#[test]
fn a_run_containing_failed_jobs_cannot_be_completed() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();
    fail_candidate_jobs(&conn, run_id, 1, "engine crash").unwrap();

    assert!(
        complete_discovery_run(&mut conn, None, run_id).is_err(),
        "a run carrying failure evidence must not be marked completed"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running
    );
    // The honest terminal state for it is `failed`, and failing the run
    // stamps its reason onto the still-unfinished jobs in one transaction.
    fail_discovery_run(&conn, None, run_id, "engine crash").unwrap();
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Failed
    );
}

#[test]
fn completion_records_no_winner_when_nothing_passes() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, false, 0.0),
        None,
    )
    .unwrap();
    assert_eq!(
        complete_discovery_run(&mut conn, None, run_id).unwrap(),
        None
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().best_strategy_id,
        None
    );
}

// ---------- crash recovery ----------

#[test]
fn recovery_pauses_orphaned_runs_and_requeues_only_in_flight_jobs() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // Candidate 0 committed before the crash; candidate 1 was in flight.
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();
    conn.execute(
        "UPDATE discovery_jobs SET status = 'running'
         WHERE discovery_run_id = ?1 AND candidate_index = 1",
        [run_id],
    )
    .unwrap();

    let report = recover_orphaned_runs(&mut conn, None).unwrap();
    assert_eq!(report.runs_paused, 1);
    assert_eq!(
        report.jobs_requeued, 2,
        "the in-flight pair returns to queued"
    );

    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(
        run.status,
        RunStatus::Paused,
        "CPU work is never auto-resumed"
    );
    for job in list_discovery_jobs(&conn, run_id).unwrap() {
        let expected = if job.candidate_index == 0 {
            JobStatus::Done
        } else {
            JobStatus::Queued
        };
        assert_eq!(job.status, expected, "done checkpoints survive recovery");
    }

    // Idempotent: a second pass finds nothing to do.
    assert_eq!(
        recover_orphaned_runs(&mut conn, None).unwrap(),
        RecoveryReport::default()
    );
}

#[test]
fn recovery_leaves_paused_and_terminal_runs_alone() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let paused = started_run(&mut conn, dataset_id, &strategies);
    transition_run(&conn, None, paused, RunStatus::Paused).unwrap();

    assert_eq!(
        recover_orphaned_runs(&mut conn, None).unwrap(),
        RecoveryReport::default(),
        "an already-paused run is not an orphan"
    );
    assert_eq!(
        get_discovery_run(&conn, paused).unwrap().status,
        RunStatus::Paused
    );
}

// ---------- cancellation / failure bookkeeping ----------

#[test]
fn skipping_and_failing_never_rewrite_a_done_checkpoint() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();

    assert_eq!(cancel_discovery_run(&conn, None, run_id).unwrap(), 2);
    let jobs = list_discovery_jobs(&conn, run_id).unwrap();
    assert!(jobs
        .iter()
        .filter(|j| j.candidate_index == 0)
        .all(|j| j.status == JobStatus::Done));
    assert!(jobs
        .iter()
        .filter(|j| j.candidate_index == 1)
        .all(|j| j.status == JobStatus::Skipped));

    assert!(
        fail_candidate_jobs(&conn, run_id, 1, "  ").is_err(),
        "a failure must carry evidence"
    );
    assert_eq!(
        fail_candidate_jobs(&conn, run_id, 0, "engine crash").unwrap(),
        0,
        "a done candidate is not retroactively failed"
    );
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .filter(|j| j.candidate_index == 0)
        .all(|j| j.status == JobStatus::Done && j.error_message.is_none()));
}

#[test]
fn a_terminal_job_is_never_resurrected_or_stripped_of_its_evidence() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    // Candidate 1 failed with evidence. A late-arriving result must NOT flip
    // it to done and erase why it failed.
    assert_eq!(
        fail_candidate_jobs(&conn, run_id, 1, "engine crash").unwrap(),
        2
    );
    let late = bundle(strategies[1], dataset_id, true, 1.5);
    assert!(
        commit(&mut conn, run_id, 1, &late, None).is_err(),
        "a failed candidate must not be completed by a late result"
    );
    for job in list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .filter(|j| j.candidate_index == 1)
    {
        assert_eq!(job.status, JobStatus::Failed);
        assert_eq!(job.error_message.as_deref(), Some("engine crash"));
    }
    assert_eq!(count(&conn, "validation_records"), 0);

    // A second failure must not overwrite the first one's evidence either.
    assert_eq!(
        fail_candidate_jobs(&conn, run_id, 1, "a later, different reason").unwrap(),
        0
    );
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .filter(|j| j.candidate_index == 1)
        .all(|j| j.error_message.as_deref() == Some("engine crash")));

    // Skipped is terminal too.
    cancel_discovery_run(&conn, None, run_id).unwrap();
    let skipped = bundle(strategies[0], dataset_id, true, 1.5);
    assert!(
        commit(&mut conn, run_id, 0, &skipped, None).is_err(),
        "a skipped candidate must not be completed"
    );
}

#[test]
fn two_candidates_may_not_share_one_strategy_and_dataset() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = create_discovery_run(&conn, None, "run", "{}").unwrap();

    // Enumeration deduplicates by strategy hash, so this can only come from a
    // caller building the queue wrong. It must fail at enqueue, not after the
    // second candidate's backtests have already run.
    let duplicated = [
        CandidateJobSpec {
            candidate_index: 0,
            strategy_id: strategies[0],
            dataset_id,
        },
        CandidateJobSpec {
            candidate_index: 1,
            strategy_id: strategies[0],
            dataset_id,
        },
    ];
    assert!(start_discovery_run(&mut conn, None, run_id, &duplicated).is_err());
    assert_eq!(list_discovery_jobs(&conn, run_id).unwrap().len(), 0);
}

// ---------- schema integrity ----------

/// The job-status pre-check now rejects a re-commit before the record INSERT
/// is ever reached, so no store-level test exercises 0003's per-run
/// uniqueness index any more. It is still the last line of defence if a job
/// row is manipulated directly, so it is asserted at the schema level here.
#[test]
fn per_run_assessment_uniqueness_is_enforced_by_the_schema() {
    let conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    conn.execute(
        "INSERT INTO discovery_runs (name, status, config_json) VALUES ('r','idle','{}')",
        [],
    )
    .unwrap();
    let run_id = conn.last_insert_rowid();
    let (_, _, record) = bundle(strategies[0], dataset_id, true, 1.5);

    insert_validation_record_for_run(&conn, &record, Some(run_id)).unwrap();
    assert!(
        insert_validation_record_for_run(&conn, &record, Some(run_id)).is_err(),
        "a run may hold at most one assessment per (strategy, dataset)"
    );
    assert_eq!(count(&conn, "validation_records"), 1);
}

#[test]
fn a_run_that_produced_records_cannot_be_deleted() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();

    // ON DELETE RESTRICT: nulling the linkage would silently erase which run
    // produced an immutable audit record.
    assert!(
        conn.execute("DELETE FROM discovery_runs WHERE id = ?1", [run_id])
            .is_err(),
        "a run with validation records must not be deletable"
    );
    let linked: Option<i64> = conn
        .query_row(
            "SELECT discovery_run_id FROM validation_records LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(linked, Some(run_id), "provenance survives");
}

#[test]
fn an_unreadable_database_is_an_error_not_an_empty_migration_record() {
    let dir = std::env::temp_dir().join(format!("aff-unreadable-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("locked.sqlite3");
    let _ = std::fs::remove_file(&path);
    let reader = Connection::open(&path).unwrap();
    reader.busy_timeout(std::time::Duration::ZERO).unwrap();
    assert!(crate::db::applied_versions(&reader).unwrap().is_empty());

    crate::db::apply_migrations(&reader).unwrap();
    let applied = crate::db::applied_versions(&reader).unwrap();
    assert_eq!(applied.len(), crate::db::MIGRATIONS.len());

    // Another process holds the file. "Nothing applied" would be wrong here.
    let writer = Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let error = crate::db::applied_versions(&reader).unwrap_err();
    assert!(error.to_string().contains("locked"), "{error}");
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(crate::db::applied_versions(&reader).unwrap(), applied);
    drop((reader, writer));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_migration_records_no_version_and_leaves_no_partial_schema() {
    // The DDL and its version row must commit together. Simulate a migration
    // whose second statement fails: without one transaction the first ALTER
    // would survive unrecorded, and every retry would then die on
    // "duplicate column name".
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE probe (id INTEGER PRIMARY KEY);",
    )
    .unwrap();

    // Drive the REAL helper the migration runner uses. Hand-rolling a
    // transaction here would only test this test's own copy: the production
    // path could lose its transaction entirely and this would still pass.
    let broken = "ALTER TABLE probe ADD COLUMN added INTEGER; \
                  ALTER TABLE nonexistent ADD COLUMN boom INTEGER;";
    assert!(crate::db::apply_one_migration(&conn, "9999_broken", broken).is_err());

    assert!(
        conn.prepare("SELECT added FROM probe").is_err(),
        "the partial DDL rolled back, so a retry is not stuck on a duplicate column"
    );
    let recorded: i64 = conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        recorded, 0,
        "no version was recorded for a failed migration"
    );

    // The point of rolling back: the retry is not stuck. A fixed migration
    // now applies and records its version.
    crate::db::apply_one_migration(
        &conn,
        "9999_broken",
        "ALTER TABLE probe ADD COLUMN added INTEGER;",
    )
    .unwrap();
    assert!(conn.prepare("SELECT added FROM probe").is_ok());
    let recorded: i64 = conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(recorded, 1, "the successful retry recorded its version");
}

// ---------- PERSIST-001 compatibility ----------

#[test]
fn manual_records_stay_outside_the_per_run_uniqueness_rule() {
    let conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let (_, _, record) = bundle(strategies[0], dataset_id, true, 1.5);
    // Two manual assessments of the same strategy/dataset remain legal: the
    // 0003 index is partial on a non-null run id.
    for _ in 0..2 {
        insert_validation_record_for_run(&conn, &record, None).unwrap();
    }
    assert_eq!(count(&conn, "validation_records"), 2);
}

/// Cancel must move the run AND the fate of its jobs in one commit. A split
/// would let a crash strand a cancelled run holding queued jobs, and recovery
/// deliberately ignores terminal runs, so nothing would ever repair it.
#[test]
fn cancelling_moves_the_run_and_its_jobs_together() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();

    assert_eq!(cancel_discovery_run(&conn, None, run_id).unwrap(), 2);
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Cancelled
    );
    let jobs = list_discovery_jobs(&conn, run_id).unwrap();
    // The committed candidate keeps its checkpoint; only unfinished work skips.
    assert!(jobs
        .iter()
        .filter(|j| j.candidate_index == 0)
        .all(|j| j.status == JobStatus::Done));
    assert!(jobs
        .iter()
        .filter(|j| j.candidate_index == 1)
        .all(|j| j.status == JobStatus::Skipped));
    assert!(
        !jobs.iter().any(|j| j.status == JobStatus::Queued),
        "a cancelled run must never be left holding queued jobs"
    );
}

/// Failing a run must land its evidence in the same commit. `discovery_runs`
/// has no reason column, so the unfinished jobs carry it.
#[test]
fn failing_a_run_records_evidence_in_the_same_commit() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    assert!(
        fail_discovery_run(&conn, None, run_id, "   ").is_err(),
        "a failed run must record why it failed"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running,
        "the refused failure left the run untouched"
    );

    assert_eq!(
        fail_discovery_run(&conn, None, run_id, "engine crash").unwrap(),
        4
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Failed
    );
    for job in list_discovery_jobs(&conn, run_id).unwrap() {
        assert_eq!(job.status, JobStatus::Failed);
        assert_eq!(job.error_message.as_deref(), Some("engine crash"));
    }
}

/// Terminal states are reachable only through their own transactional
/// functions, so no caller can write the status and the jobs separately.
#[test]
fn terminal_states_are_unreachable_through_transition_run() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);

    for target in [
        RunStatus::Completed,
        RunStatus::Cancelled,
        RunStatus::Failed,
    ] {
        assert!(
            transition_run(&conn, None, run_id, target).is_err(),
            "{} must go through its own transactional function",
            target.as_str()
        );
    }
    // The run is untouched, and its jobs are still queued.
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running
    );
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .all(|j| j.status == JobStatus::Queued));
}

/// The 0002 -> 0003 upgrade must preserve an EXISTING validation record, whose
/// new run linkage is null because no run produced it.
#[test]
fn upgrading_to_0003_preserves_an_existing_manual_validation_record() {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );",
    )
    .unwrap();
    // Apply only 0001 and 0002, the pre-slice state of a real database.
    for (version, sql) in crate::db::MIGRATIONS.iter().take(2) {
        crate::db::apply_one_migration(&conn, version, sql).unwrap();
    }
    let (dataset_id, strategies) = parents(&conn, 1);
    conn.execute(
        "INSERT INTO validation_records
            (strategy_id, dataset_id, record_version, gate_passed, score, record_json)
         VALUES (?1, ?2, 'validation-record-v1', 1, 2.5, '{\"manual\":true}')",
        params![strategies[0], dataset_id],
    )
    .unwrap();

    crate::db::apply_migrations(&conn).unwrap();

    let (json, linked): (String, Option<i64>) = conn
        .query_row(
            "SELECT record_json, discovery_run_id FROM validation_records",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(json, "{\"manual\":true}", "the record survived the upgrade");
    assert_eq!(linked, None, "a manual record has no run provenance");
    // And it stays outside the per-run uniqueness rule, so a second one is fine.
    conn.execute(
        "INSERT INTO validation_records
            (strategy_id, dataset_id, record_version, gate_passed, score, record_json)
         VALUES (?1, ?2, 'validation-record-v1', 0, NULL, '{}')",
        params![strategies[0], dataset_id],
    )
    .unwrap();
    assert_eq!(count(&conn, "validation_records"), 2);
}

/// Starting a run IS enqueueing its candidates. The generic transition must
/// not offer a second route, or a run could be marked running with no jobs —
/// skipping every candidate check — and then "completed", because a run with
/// zero jobs trivially has none outstanding.
#[test]
fn a_run_cannot_be_started_through_the_generic_transition() {
    let mut conn = mem_db();
    let run_id = create_discovery_run(&conn, None, "run", "{}").unwrap();

    assert!(
        transition_run(&conn, None, run_id, RunStatus::Running).is_err(),
        "idle -> running belongs to start_discovery_run"
    );
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Idle,
        "the refused transition left the run idle"
    );
    assert_eq!(list_discovery_jobs(&conn, run_id).unwrap().len(), 0);
    // And the bypass's payoff is gone: it can no longer reach completion.
    assert!(complete_discovery_run(&mut conn, None, run_id).is_err());
}

/// A run whose jobs are ALL done has no unfinished row to stamp, so job-level
/// evidence alone would silently drop the reason. The run keeps its own copy.
#[test]
fn failing_a_run_persists_its_reason_even_with_no_unfinished_jobs() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    commit(
        &mut conn,
        run_id,
        0,
        &bundle(strategies[0], dataset_id, true, 1.5),
        None,
    )
    .unwrap();

    // Zero jobs updated — the old job-only evidence would have vanished here.
    assert_eq!(
        fail_discovery_run(&conn, None, run_id, "disk full").unwrap(),
        0
    );
    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(
        run.error_message.as_deref(),
        Some("disk full"),
        "the run itself records why it failed"
    );
}

/// D5's table has no `paused -> failed` edge: a paused run resumes or cancels.
#[test]
fn a_paused_run_cannot_be_failed() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 1);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    transition_run(&conn, None, run_id, RunStatus::Paused).unwrap();

    assert!(fail_discovery_run(&conn, None, run_id, "engine crash").is_err());
    let run = get_discovery_run(&conn, run_id).unwrap();
    assert_eq!(run.status, RunStatus::Paused, "the run is untouched");
    assert_eq!(run.error_message, None);
    assert!(list_discovery_jobs(&conn, run_id)
        .unwrap()
        .iter()
        .all(|j| j.status == JobStatus::Queued && j.error_message.is_none()));
    // Cancelling a paused run remains legal.
    cancel_discovery_run(&conn, None, run_id).unwrap();
}

/// Cancel writes the jobs first and the run status last, so aborting ON the
/// status write proves the job updates roll back with it. Splitting the
/// function back into two commits makes this fail.
#[test]
fn cancel_rolls_back_its_job_updates_when_the_status_write_fails() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    conn.execute_batch(
        "CREATE TRIGGER boom_cancel BEFORE UPDATE OF status ON discovery_runs
         WHEN NEW.status = 'cancelled'
         BEGIN SELECT RAISE(ABORT, 'test-injected failure'); END;",
    )
    .unwrap();

    assert!(cancel_discovery_run(&conn, None, run_id).is_err());
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running
    );
    assert!(
        list_discovery_jobs(&conn, run_id)
            .unwrap()
            .iter()
            .all(|j| j.status == JobStatus::Queued),
        "the skip updates rolled back with the status write"
    );

    // Proof the input WOULD have skipped them, so the assertion is not vacuous.
    conn.execute_batch("DROP TRIGGER boom_cancel;").unwrap();
    assert_eq!(cancel_discovery_run(&conn, None, run_id).unwrap(), 4);
}

/// The same proof for failure, whose evidence write must be atomic too.
#[test]
fn failing_rolls_back_its_job_evidence_when_the_status_write_fails() {
    let mut conn = mem_db();
    let (dataset_id, strategies) = parents(&conn, 2);
    let run_id = started_run(&mut conn, dataset_id, &strategies);
    conn.execute_batch(
        "CREATE TRIGGER boom_fail BEFORE UPDATE OF status ON discovery_runs
         WHEN NEW.status = 'failed'
         BEGIN SELECT RAISE(ABORT, 'test-injected failure'); END;",
    )
    .unwrap();

    assert!(fail_discovery_run(&conn, None, run_id, "engine crash").is_err());
    assert_eq!(
        get_discovery_run(&conn, run_id).unwrap().status,
        RunStatus::Running
    );
    assert!(
        list_discovery_jobs(&conn, run_id)
            .unwrap()
            .iter()
            .all(|j| j.status == JobStatus::Queued && j.error_message.is_none()),
        "the evidence writes rolled back with the status write"
    );

    conn.execute_batch("DROP TRIGGER boom_fail;").unwrap();
    assert_eq!(
        fail_discovery_run(&conn, None, run_id, "engine crash").unwrap(),
        4
    );
}

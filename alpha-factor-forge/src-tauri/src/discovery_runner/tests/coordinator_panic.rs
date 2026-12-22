//! RUNNER-FAILSAFE-001: a panic in the coordinator ends its run as failed,
//! instead of leaving it `running` until the next start of the app.

use super::*;

/// Panics on the first `panics` events, with the database locked if asked to.
struct PanickingSink {
    inner: RecordingSink,
    panics: Mutex<usize>,
    with_db: bool,
}

impl DiscoveryEventSink for PanickingSink {
    fn emit(&self, event: &DiscoveryEvent) -> Result<(), String> {
        let first = matches!(event, DiscoveryEvent::Progress(progress) if progress.counts.completed_candidates == 0);
        let left = *self.panics.lock().expect("lock panics");
        if left > 0 && !first {
            *self.panics.lock().expect("lock panics") = left - 1;
            let _db = self
                .with_db
                .then(|| self.inner.db.lock().expect("lock db in the sink"));
            panic!("injected sink panic");
        }
        self.inner.emit(event)
    }
}

struct Setup {
    db: SharedDb,
    config: Value,
    sink: Arc<PanickingSink>,
}

fn setup(panics: usize, with_db: bool) -> Setup {
    let db = migrated_db();
    let (id, hash) = import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    Setup {
        config: runner_config(id, &hash, 2),
        sink: Arc::new(PanickingSink {
            inner: RecordingSink::new(db.clone()),
            panics: Mutex::new(panics),
            with_db,
        }),
        db,
    }
}

const MESSAGE: &str = "discovery coordinator panic: injected sink panic";

fn done_events(sink: &PanickingSink) -> Vec<(RunStatus, Option<String>)> {
    let done = |record: RecordedEvent| match record.event {
        DiscoveryEvent::Done(done) => Some((done.status, done.error_message)),
        _ => None,
    };
    sink.inner.snapshot().into_iter().filter_map(done).collect()
}

#[test]
fn a_panic_fails_the_run_and_the_next_one_works() {
    for with_db in [false, true] {
        let Setup { db, config, sink } = setup(1, with_db);
        let runner = DiscoveryRunner::default();
        let run_id = runner
            .start(db.clone(), sink.clone(), config.clone())
            .expect("start");
        wait_for_coordinator_exit(&runner, run_id);

        let failed = runner
            .progress(&db, run_id)
            .expect("the database works again");
        assert_eq!(
            (failed.status, failed.error_message.as_deref()),
            (RunStatus::Failed, Some(MESSAGE))
        );
        assert_eq!(
            done_events(&sink),
            [(RunStatus::Failed, Some(MESSAGE.to_string()))]
        );
        // The panic came after the first candidate's commit, which stays.
        assert_eq!(failed.counts.completed_candidates, 1);
        assert_eq!(table_count(&db, "validation_records"), 1);
        assert_eq!(
            runner.active_coordinator_run_ids().expect("ids"),
            Vec::<i64>::new()
        );

        let next = runner
            .start(db.clone(), sink.clone(), config)
            .expect("start again");
        wait_for_coordinator_exit(&runner, next);
        assert_eq!(
            runner.progress(&db, next).expect("progress").status,
            RunStatus::Completed
        );
        sink.inner.assert_all_observed_after_commit();
    }
}

#[test]
fn a_waiting_pause_is_answered_with_the_failure() {
    let Setup { db, config, sink } = setup(1, true);
    let (started_tx, started_rx) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let runner = runner_with_executor(Arc::new(PermittedProductionExecutor {
        started: started_tx,
        gate: gate.clone(),
    }));
    let run_id = runner.start(db.clone(), sink, config).expect("start");
    started_rx
        .recv_timeout(TEST_TIMEOUT)
        .expect("the first candidate runs");
    let (pause_tx, pause_rx) = mpsc::channel();
    let (pausing, pause_db) = (runner.clone(), db.clone());
    thread::spawn(move || pause_tx.send(pausing.pause(&pause_db, run_id)));
    wait_for_phase(&runner, run_id, ControlPhase::PauseRequested);
    gate.release();

    let answer = pause_rx
        .recv_timeout(TEST_TIMEOUT)
        .expect("the pause is answered");
    assert_eq!(
        answer.expect_err("failed").to_string(),
        pause_failed_message(run_id)
    );
    assert_eq!(
        runner.progress(&db, run_id).expect("progress").status,
        RunStatus::Failed
    );
}

#[test]
fn a_sink_that_panics_every_time_still_lets_the_run_end() {
    let Setup { db, config, sink } = setup(usize::MAX, false);
    let runner = DiscoveryRunner::default();
    let run_id = runner.start(db.clone(), sink, config).expect("start");
    wait_for_coordinator_exit(&runner, run_id);
    let failed = runner.progress(&db, run_id).expect("progress");
    assert_eq!(
        (failed.status, failed.error_message.as_deref()),
        (RunStatus::Failed, Some(MESSAGE))
    );
}

#[test]
fn a_database_with_an_open_transaction_stays_locked() {
    let db = migrated_db();
    let broken = db.clone();
    let panicked = thread::spawn(move || {
        let conn = broken.lock().expect("lock db");
        conn.execute_batch("BEGIN").expect("begin");
        panic!("injected panic inside a transaction");
    });
    assert!(panicked.join().is_err());
    let control = RunControl::new(0, None);
    fail_run_after_panic(&db, &RecordingSink::new(db.clone()), 1, &control, MESSAGE);
    assert!(db.is_poisoned());
    assert_eq!(
        control.state.lock().expect("usable").phase,
        ControlPhase::Failed
    );
}

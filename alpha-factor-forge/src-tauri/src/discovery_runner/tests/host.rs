//! P04b: the desktop's host modes over a REAL file-based workspace — own it
//! when it is free, connect when a service publishes it, hand an in-flight
//! run over to a service at a checkpoint and take it back, and refuse to
//! hand over while an embedded command is still running.
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread::JoinHandle;

use super::*;
use crate::db::ownership::HolderKind;
use crate::runtime::connect::LedgerEventSink;
use crate::runtime::host::{self, Admission, HostError, HostMode, ServiceLauncher};
use crate::runtime::service::{self, RunOptions, ServiceError};
use crate::runtime::{lease, open_workspace};
use crate::test_dir::TestDir;

fn fresh_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("aff-host-test-{}-{n}", std::process::id()))
}

/// Records what a window would have been told.
#[derive(Default)]
struct RecordingLedgerSink {
    events: Mutex<Vec<(String, Value)>>,
    lost: AtomicUsize,
    restored: AtomicUsize,
    resnapshots: Mutex<Vec<(String, i64)>>,
}

impl RecordingLedgerSink {
    fn channels(&self) -> Vec<String> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|(channel, _)| channel.clone())
            .collect()
    }

    fn wait_for_done(&self) -> Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some((_, payload)) = self
                .events
                .lock()
                .unwrap()
                .iter()
                .find(|(channel, _)| channel == DISCOVERY_DONE_EVENT)
            {
                return payload.clone();
            }
            assert!(
                Instant::now() < deadline,
                "no Done forwarded; got {:?}",
                self.channels()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl LedgerEventSink for RecordingLedgerSink {
    fn emit(&self, channel: &str, payload: &Value) -> Result<(), String> {
        self.events
            .lock()
            .unwrap()
            .push((channel.to_string(), payload.clone()));
        Ok(())
    }

    fn connection_lost(&self, _reason: &str) {
        self.lost.fetch_add(1, Ordering::SeqCst);
    }

    fn connection_restored(&self) {
        self.restored.fetch_add(1, Ordering::SeqCst);
    }

    fn resnapshot_needed(&self, reason: &str, state_version: i64) {
        self.resnapshots
            .lock()
            .unwrap()
            .push((reason.to_string(), state_version));
    }
}

fn fast_service() -> RunOptions {
    RunOptions {
        heartbeat_period: Duration::from_millis(50),
        drain_timeout: Duration::from_secs(10),
    }
}

/// The service, in this process, on a thread — the launcher the hand-over
/// is given in tests instead of spawning the binary.
#[derive(Default)]
struct InProcessLauncher {
    threads: Mutex<Vec<JoinHandle<Result<(), ServiceError>>>>,
}

impl InProcessLauncher {
    fn join_all(&self) -> Vec<Result<(), ServiceError>> {
        self.threads
            .lock()
            .unwrap()
            .drain(..)
            .map(|thread| thread.join().unwrap())
            .collect()
    }
}

impl ServiceLauncher for InProcessLauncher {
    fn launch(&self, data_dir: &std::path::Path) -> std::io::Result<()> {
        let dir = data_dir.to_path_buf();
        let thread = thread::spawn(move || service::run(&dir, fast_service()));
        self.threads.lock().unwrap().push(thread);
        Ok(())
    }
}

struct FailingLauncher;

impl ServiceLauncher for FailingLauncher {
    fn launch(&self, _data_dir: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no service binary here",
        ))
    }
}

type ServiceThread = JoinHandle<Result<(), ServiceError>>;

/// CI-HOST-STARTUP-001. How long a host test waits for an in-process service
/// to publish. Startup opens and migrates a real workspace file, so on a
/// loaded machine it is far slower than the in-memory waits `TEST_TIMEOUT`
/// covers: two CI runs whose desktop suite took ~190-210 s instead of ~45 s
/// lost the same three tests to the former 10 s limit. Finite and test-only;
/// `AFF_TEST_SERVICE_STARTUP_SECS` adjusts it. No production timeout uses it.
const SERVICE_STARTUP_ENV: &str = "AFF_TEST_SERVICE_STARTUP_SECS";
const DEFAULT_SERVICE_STARTUP: Duration = Duration::from_secs(30);

fn service_startup_timeout() -> Duration {
    match std::env::var(SERVICE_STARTUP_ENV) {
        Ok(text) => Duration::from_secs(text.trim().parse().unwrap_or_else(|_| {
            panic!("{SERVICE_STARTUP_ENV} must be whole seconds, got {text:?}")
        })),
        Err(_) => DEFAULT_SERVICE_STARTUP,
    }
}

fn is_published(dir: &std::path::Path) -> bool {
    matches!(
        crate::runtime::control_api::read_endpoint_files(dir),
        Ok(Some(_))
    )
}

/// How far startup got, as far as the workspace directory shows it: the
/// lock, the database and its sidecars, and the endpoint files appear in
/// that order.
fn startup_evidence(dir: &std::path::Path) -> String {
    let endpoint = match crate::runtime::control_api::read_endpoint_files(dir) {
        Ok(Some(_)) => "published".to_string(),
        Ok(None) => "no endpoint files".to_string(),
        Err(error) => format!("unreadable endpoint ({error})"),
    };
    let mut files = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| {
                format!(
                    "{} {}B",
                    entry.file_name().to_string_lossy(),
                    entry.metadata().map(|meta| meta.len()).unwrap_or(0)
                )
            })
            .collect(),
        Err(error) => vec![format!("unreadable directory ({error})")],
    };
    files.sort();
    format!("endpoint: {endpoint}; workspace: [{}]", files.join(", "))
}

fn service_outcome(service: ServiceThread) -> String {
    match service.join() {
        Ok(Ok(())) => "it returned Ok".to_string(),
        Ok(Err(error)) => format!("it failed: {error}"),
        Err(_) => "its thread panicked".to_string(),
    }
}

/// Cleanups of failed startup waits, by workspace, so a test can wait for one.
static STARTUP_CLEANUPS: Mutex<Vec<(PathBuf, JoinHandle<()>)>> = Mutex::new(Vec::new());

/// PR #135 review R2. A service whose startup wait has already failed stays
/// managed: an in-process `service::run` cannot be cancelled, so the workspace
/// is fenced (its lock taken, if the service has not taken it yet, so a late
/// start is refused as `NotOwner`) and a cleanup thread stops the service if
/// it publishes after all, joins it, releases the fence and removes the
/// directory. Nothing a failed wait started can own the workspace afterwards.
fn supervise_failed_startup(dir: &std::path::Path, service: ServiceThread) {
    let workspace = dir.to_path_buf();
    // Taken here, before the caller fails, so the order is not a race.
    let mut fence = lease::try_lock_workspace(&workspace).ok();
    let cleanup = thread::spawn(move || {
        while !service.is_finished() {
            if is_published(&workspace) {
                let _ = service::stop(&workspace, TEST_TIMEOUT);
            } else if fence.is_none() {
                fence = lease::try_lock_workspace(&workspace).ok();
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = service.join();
        drop(fence);
        let _ = std::fs::remove_dir_all(&workspace);
    });
    STARTUP_CLEANUPS
        .lock()
        .unwrap()
        .push((dir.to_path_buf(), cleanup));
}

/// Waits for the cleanup of every failed startup wait on `dir`.
fn wait_for_startup_cleanup(dir: &std::path::Path) {
    let cleanups: Vec<JoinHandle<()>> = {
        let mut all = STARTUP_CLEANUPS.lock().unwrap();
        let (mine, others): (Vec<_>, Vec<_>) = all
            .drain(..)
            .partition(|(workspace, _)| workspace.as_path() == dir);
        *all = others;
        mine.into_iter().map(|(_, cleanup)| cleanup).collect()
    };
    for cleanup in cleanups {
        cleanup.join().expect("the startup cleanup thread");
    }
}

/// Waits until `service` has published in `dir`. The service publishes a
/// moment after it starts; a desktop that opens before that would simply own
/// the free workspace.
///
/// A failure says why instead of only "never published": a service that
/// exits first is reported at once with its own error; at the deadline the
/// message records what the workspace shows, and the wait goes on for `grace`
/// so a late publication is timed. Whatever is still alive when the wait
/// fails is handed to [`supervise_failed_startup`], never dropped. There is
/// no retry: a miss still fails the test.
fn await_publication(
    dir: &std::path::Path,
    service: ServiceThread,
    timeout: Duration,
    grace: Duration,
) -> ServiceThread {
    let started = Instant::now();
    // The deadline is checked first, so "published" always means "seen
    // published before the limit".
    while started.elapsed() < timeout {
        if is_published(dir) {
            return service;
        }
        if service.is_finished() {
            panic!(
                "the service exited before publishing in {} after {:?}: {}; {}",
                dir.display(),
                started.elapsed(),
                service_outcome(service),
                startup_evidence(dir)
            );
        }
        thread::sleep(Duration::from_millis(20));
    }
    let at_deadline = startup_evidence(dir);
    let late = loop {
        if is_published(dir) {
            break Some(started.elapsed());
        }
        if service.is_finished() || started.elapsed() >= timeout + grace {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let aftermath = match late {
        Some(elapsed) => {
            let stopped = service::stop(dir, TEST_TIMEOUT);
            supervise_failed_startup(dir, service);
            format!("it published late, after {elapsed:?}, and was stopped ({stopped:?})")
        }
        None if service.is_finished() => format!("then {}", service_outcome(service)),
        None => {
            supervise_failed_startup(dir, service);
            format!("it still had not published {grace:?} later; the workspace is fenced and a cleanup thread stops the service if it ever publishes")
        }
    };
    panic!("the service never published in {} within {timeout:?} ({SERVICE_STARTUP_ENV}); at the deadline {at_deadline}; {aftermath}", dir.display());
}

/// The service, in this process, on a thread, once it has published.
fn published_service(dir: &std::path::Path) -> ServiceThread {
    let service_dir = dir.to_path_buf();
    let service = thread::spawn(move || service::run(&service_dir, fast_service()));
    let timeout = service_startup_timeout();
    await_publication(dir, service, timeout, timeout.max(TEST_TIMEOUT))
}

/// The message a startup wait fails with.
fn startup_failure(wait: impl FnOnce() -> ServiceThread) -> String {
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(wait))
        .expect_err("the startup wait must fail");
    panic
        .downcast_ref::<String>()
        .cloned()
        .expect("a formatted panic message")
}

/// CI-HOST-STARTUP-001: a service that cannot start is reported with its own
/// error as soon as it exits, not as a timeout.
#[test]
fn a_service_that_exits_before_publishing_is_reported_with_its_error() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    // Someone else owns the workspace, so the service refuses to start.
    let _foreign_lock = lease::try_lock_workspace(&dir).unwrap();
    let started = Instant::now();
    let message = startup_failure(|| published_service(&dir));
    assert!(
        message.starts_with("the service exited before publishing in "),
        "{message}"
    );
    assert!(
        message.contains(&format!(
            "it failed: {}",
            service::run(&dir, fast_service()).unwrap_err()
        )),
        "{message}"
    );
    assert!(message.contains("endpoint: no endpoint files"), "{message}");
    assert!(
        started.elapsed() < service_startup_timeout(),
        "an early exit must not wait out the limit"
    );
}

/// CI-HOST-STARTUP-001: a service slower than the limit still fails the test,
/// but the failure records how long startup really took and the service is
/// stopped, so the workspace is released.
#[test]
fn a_late_publication_is_timed_and_the_service_is_stopped() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let service_dir = dir.clone();
    let (outcome_tx, outcome_rx) = mpsc::channel();
    let message = startup_failure(|| {
        let service = thread::spawn(move || {
            let outcome = service::run(&service_dir, fast_service());
            let _ = outcome_tx.send(outcome.as_ref().map(|_| ()).map_err(ToString::to_string));
            outcome
        });
        // A zero limit is always already over, whatever the machine's speed.
        await_publication(&dir, service, Duration::ZERO, Duration::from_secs(60))
    });
    assert!(
        message.starts_with("the service never published in "),
        "{message}"
    );
    assert!(
        message.contains("within 0ns (AFF_TEST_SERVICE_STARTUP_SECS)"),
        "{message}"
    );
    assert!(message.contains("it published late, after "), "{message}");
    assert!(
        message.contains("and was stopped (Ok(Stopped))"),
        "{message}"
    );
    assert_eq!(
        outcome_rx
            .recv_timeout(TEST_TIMEOUT)
            .expect("the stopped service returned"),
        Ok(())
    );
    wait_for_startup_cleanup(&dir);
    assert_nothing_is_left(&dir);
}

/// After a failed startup wait and its cleanup: no endpoint, no workspace
/// directory, and nobody holding the workspace lock.
fn assert_nothing_is_left(dir: &std::path::Path) {
    assert!(
        !is_published(dir),
        "an endpoint is still published in {}",
        dir.display()
    );
    assert!(
        !dir.exists(),
        "the workspace directory was left behind: {}",
        startup_evidence(dir)
    );
    assert!(
        lease::try_lock_workspace(dir).is_ok(),
        "the workspace lock is still held"
    );
}

/// PR #135 review R2: a real service that starts only after the deadline AND
/// the grace have passed must not end up owning the workspace of a wait that
/// already failed — and nothing but the helper cleans up.
#[test]
fn a_service_that_starts_after_a_failed_wait_cannot_take_the_workspace() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let service_dir = dir.clone();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let (outcome_tx, outcome_rx) = mpsc::channel();
    let message = startup_failure(|| {
        let service = thread::spawn(move || {
            // Held back until the wait has given up for good.
            let _ = go_rx.recv();
            let outcome = service::run(&service_dir, fast_service());
            let _ = outcome_tx.send(outcome.as_ref().map(|_| ()).map_err(ToString::to_string));
            outcome
        });
        await_publication(
            &dir,
            service,
            Duration::from_millis(20),
            Duration::from_millis(20),
        )
    });
    assert!(
        message.starts_with("the service never published in "),
        "{message}"
    );
    assert!(
        message.ends_with(
            "the workspace is fenced and a cleanup thread stops the service if it ever publishes"
        ),
        "{message}"
    );

    // Now the service really starts. It is refused the fenced workspace.
    go_tx.send(()).unwrap();
    let outcome = outcome_rx
        .recv_timeout(TEST_TIMEOUT)
        .expect("the late service returned");
    assert!(
        outcome
            .as_ref()
            .is_err_and(|error| error.contains("another host owns this workspace")),
        "{outcome:?}"
    );
    wait_for_startup_cleanup(&dir);
    assert_nothing_is_left(&dir);
}

/// PR #135 review R2: a real service already starting when the wait fails is
/// either refused the fenced workspace or stopped once it publishes — the
/// race decides which, the end state is the same.
#[test]
fn a_service_already_starting_when_the_wait_fails_is_brought_down() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let service_dir = dir.clone();
    let (outcome_tx, outcome_rx) = mpsc::channel();
    let message = startup_failure(|| {
        let service = thread::spawn(move || {
            let outcome = service::run(&service_dir, fast_service());
            let _ = outcome_tx.send(outcome.as_ref().map(|_| ()).map_err(ToString::to_string));
            outcome
        });
        await_publication(&dir, service, Duration::ZERO, Duration::ZERO)
    });
    assert!(
        message.starts_with("the service never published in "),
        "{message}"
    );
    let outcome = outcome_rx
        .recv_timeout(TEST_TIMEOUT)
        .expect("the service returned");
    assert!(
        outcome == Ok(())
            || outcome
                .as_ref()
                .is_err_and(|error| error.contains("another host owns this workspace")),
        "{outcome:?}"
    );
    wait_for_startup_cleanup(&dir);
    assert_nothing_is_left(&dir);
}

/// CI-HOST-STARTUP-001: a service that never publishes is named as such,
/// with what its workspace shows, after a finite wait.
#[test]
fn a_service_that_never_publishes_fails_after_a_finite_wait_with_the_evidence() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("half-started.marker"), b"12345").unwrap();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let started = Instant::now();
    let message = startup_failure(|| {
        let stuck = thread::spawn(move || {
            let _ = release_rx.recv();
            Ok(())
        });
        await_publication(
            &dir,
            stuck,
            Duration::from_millis(100),
            Duration::from_millis(100),
        )
    });
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "both the limit and the grace were waited"
    );
    assert!(started.elapsed() < TEST_TIMEOUT, "the wait is finite");
    assert!(
        message.starts_with("the service never published in "),
        "{message}"
    );
    assert!(
        message.contains(
            "at the deadline endpoint: no endpoint files; workspace: [half-started.marker 5B]"
        ),
        "{message}"
    );
    assert!(message.ends_with("it still had not published 100ms later; the workspace is fenced and a cleanup thread stops the service if it ever publishes"), "{message}");
    // The stuck thread is still managed: once it ends, the cleanup finishes.
    drop(release_tx);
    wait_for_startup_cleanup(&dir);
    assert_nothing_is_left(&dir);
}

fn mode_kind(slot: &Mutex<HostMode>) -> &'static str {
    slot.lock().unwrap().kind()
}

fn embedded_epoch(slot: &Mutex<HostMode>) -> i64 {
    match &*slot.lock().unwrap() {
        HostMode::Embedded(workspace) => workspace.ownership.epoch,
        other => panic!("not embedded: {}", other.kind()),
    }
}

#[test]
fn the_desktop_owns_a_free_workspace_and_connects_to_a_published_service() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());

    // Free: own it (epoch 1), exactly as before P04b.
    let first = host::open_or_connect(&dir).unwrap();
    assert_eq!(first.kind(), host::DESKTOP_EMBEDDED);
    let HostMode::Embedded(workspace) = first else {
        unreachable!()
    };
    assert_eq!(workspace.ownership.epoch, 1);
    let workspace_id = workspace.workspace_id.clone();
    drop(workspace);

    // Owned by something that publishes nothing: refused with the reason.
    let foreign_lock = lease::try_lock_workspace(&dir).unwrap();
    let refused = host::open_or_connect(&dir)
        .err()
        .expect("owned without an endpoint");
    assert!(
        matches!(
            refused,
            HostError::CannotConnect(crate::runtime::connect::ConnectError::NotPublished)
        ),
        "{refused}"
    );
    drop(foreign_lock);

    // Owned by a service that answers: connect, proxy, follow.
    let service = published_service(&dir);
    let connected = match host::open_or_connect(&dir) {
        Ok(HostMode::Connected(connected)) => connected,
        Ok(other) => panic!("expected connect mode, got {}", other.kind()),
        Err(error) => panic!("never connected: {error}"),
    };
    let proxy = connected.proxy();
    assert_eq!(
        proxy.manifest.epoch, 2,
        "the service took the lease after the desktop"
    );
    assert_eq!(proxy.workspace_id(), workspace_id);
    assert_eq!(proxy.manifest.holder_kind, "service");
    assert_eq!(proxy.active().unwrap(), Value::Null);
    // The non-owner's database connection reads the same rows and may not migrate.
    let datasets: i64 = connected
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM datasets", [], |r| r.get(0))
        .unwrap();
    assert_eq!(datasets, 0);
    let sink = Arc::new(RecordingLedgerSink::default());
    connected
        .follow_events(sink.clone(), connected.ledger_end().unwrap())
        .unwrap();

    // The service goes away underneath: the window is told once.
    assert_eq!(
        service::stop(&dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    service.join().unwrap().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while sink.lost.load(Ordering::SeqCst) == 0 {
        assert!(
            Instant::now() < deadline,
            "the forwarder never reported the lost service"
        );
        thread::sleep(Duration::from_millis(20));
    }
    connected.stop_following();
    assert_eq!(sink.lost.load(Ordering::SeqCst), 1);
    drop(connected);

    // A stale endpoint left behind does not stop a free workspace being owned.
    assert_eq!(
        host::open_or_connect(&dir).unwrap().kind(),
        host::DESKTOP_EMBEDDED
    );
}

/// The P04 acceptance from the desktop's side: research started in the
/// desktop keeps going in a background service after the hand-over, at the
/// checkpoint the desktop committed (no orphan); the desktop follows it,
/// resumes it through the proxy, sees it finish, and takes the workspace
/// back afterwards.
#[test]
fn a_hand_over_moves_an_in_flight_run_to_the_service_at_a_checkpoint_and_the_take_back_returns_it()
{
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let mut workspace = open_workspace(
        &dir.join(crate::db::DB_FILE_NAME),
        HolderKind::DesktopEmbedded,
    )
    .unwrap();
    let candles = alternating_candles(240, 1_577_836_800_000);
    let (dataset_id, dataset_hash) = import_dataset(&workspace.db, &candles);
    // The desktop's runner, but with a worker we can hold at each candidate.
    let (started_tx, started_rx) = mpsc::channel();
    let gate = Arc::new(PermitGate::new());
    let mut gated = workspace.discovery.clone();
    gated.executor = Arc::new(PermittedProductionExecutor {
        started: started_tx,
        gate: gate.clone(),
    });
    workspace.discovery = gated.clone();
    let db = workspace.db.clone();
    let run_id = gated
        .start(
            db.clone(),
            Arc::new(RecordingSink::new(db.clone())),
            runner_config(dataset_id, &dataset_hash, 2),
        )
        .unwrap();
    let trial_ids = {
        let conn = db.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT trial_event_id FROM research_attempts WHERE discovery_run_id = ?1 ORDER BY candidate_index"
        ).unwrap();
        stmt.query_map([run_id], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    assert_eq!(
        trial_ids.len(),
        2,
        "every candidate was registered before dispatch"
    );
    let ledger = gated.trial_ledger.as_ref().unwrap();
    assert!(trial_ids
        .iter()
        .all(|id| ledger.contains_event(id).unwrap()));
    assert_eq!(
        started_rx.recv_timeout(TEST_TIMEOUT).unwrap(),
        0,
        "candidate 0 in flight in the desktop"
    );

    let slot = Mutex::new(HostMode::Embedded(workspace));
    let admission = Admission::default();
    let launcher = InProcessLauncher::default();
    let sink = Arc::new(RecordingLedgerSink::default());
    let (done_tx, done_rx) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            let _ = done_tx.send(host::hand_over_to_service(
                &slot,
                &admission,
                &launcher,
                sink.clone(),
                &dir,
            ));
        });
        // The hand-over asks the coordinator to checkpoint and waits for it.
        wait_for_phase(&gated, run_id, ControlPhase::PauseRequested);
        assert!(
            done_rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "waits for the checkpoint"
        );
        assert_eq!(mode_kind(&slot), host::SWITCHING);
        assert!(
            admission.admit().is_err(),
            "no new embedded work during the hand-over"
        );
        gate.release();
        done_rx
            .recv_timeout(TEST_TIMEOUT)
            .expect("hand-over finished")
            .unwrap_or_else(|error| panic!("{error}"));
    });
    assert_eq!(mode_kind(&slot), host::DESKTOP_CONNECT);
    assert!(admission.admit().is_ok(), "admission reopened");

    // The service owns the workspace (epoch 2) and found a PAUSED run — the
    // checkpoint the desktop committed — with one candidate done.
    let proxy = match &*slot.lock().unwrap() {
        HostMode::Connected(connected) => connected.proxy(),
        other => panic!("{}", other.kind()),
    };
    assert_eq!(proxy.manifest.epoch, 2);
    let active = proxy.active().unwrap();
    assert_eq!(active["runId"], run_id);
    assert_eq!(active["status"], "paused");
    assert_eq!(active["counts"]["completedCandidates"], 1);
    assert!(
        gated.active_coordinator_run_ids().unwrap().is_empty(),
        "the desktop's coordinator exited"
    );

    // Resume through the proxy: the service's own workers finish it, and the
    // forwarded ledger tells the (would-be) window.
    proxy.resume(run_id).unwrap();
    let done = sink.wait_for_done();
    assert_eq!(done["status"], "completed");
    assert_eq!(done["runId"], run_id);
    let channels = sink.channels();
    assert!(
        channels.iter().any(|c| c == DISCOVERY_RESULT_EVENT),
        "{channels:?}"
    );
    assert_eq!(
        proxy.progress(run_id).unwrap()["counts"]["completedCandidates"],
        2
    );

    // Take it back: the service drains and stops, the desktop owns again.
    host::take_back_from_service(&slot, &admission, &dir).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    assert_eq!(
        embedded_epoch(&slot),
        3,
        "desktop 1 → service 2 → desktop 3"
    );
    for outcome in launcher.join_all() {
        outcome.expect("the in-process service exited cleanly");
    }
    let HostMode::Embedded(workspace) = std::mem::replace(
        &mut *slot.lock().unwrap(),
        HostMode::Switching("test over".into()),
    ) else {
        unreachable!()
    };
    assert_eq!(
        workspace.recovery,
        RecoveryReport::default(),
        "nothing to repair after a clean take-back"
    );
    assert_eq!(
        workspace
            .discovery
            .progress(&workspace.db, run_id)
            .unwrap()
            .status,
        RunStatus::Completed
    );
    assert!(
        crate::runtime::control_api::read_endpoint_files(&dir)
            .unwrap()
            .is_none(),
        "endpoint withdrawn"
    );
    drop(workspace);
    drop(db);
}

#[test]
fn a_hand_over_waits_for_admitted_commands_and_a_failed_launch_returns_to_embedded() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let workspace = open_workspace(
        &dir.join(crate::db::DB_FILE_NAME),
        HolderKind::DesktopEmbedded,
    )
    .unwrap();
    let slot = Mutex::new(HostMode::Embedded(workspace));
    let admission = Admission::default();
    let sink = Arc::new(RecordingLedgerSink::default());

    // An embedded mutating command is still running: the hand-over waits.
    let in_flight = admission.admit().unwrap();
    let (done_tx, done_rx) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            let _ = done_tx.send(host::hand_over_to_service(
                &slot,
                &admission,
                &FailingLauncher,
                sink.clone(),
                &dir,
            ));
        });
        assert!(
            done_rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "blocked on the admitted command"
        );
        assert_eq!(
            mode_kind(&slot),
            host::DESKTOP_EMBEDDED,
            "the workspace was not taken yet"
        );
        assert!(admission.admit().is_err(), "but no NEW command gets in");
        drop(in_flight);
        // Drained → released → launch fails → re-owned.
        let error = done_rx
            .recv_timeout(TEST_TIMEOUT)
            .expect("finished")
            .expect_err("the launch failed");
        assert!(
            matches!(
                error,
                HostError::SwitchFailed {
                    now: host::DESKTOP_EMBEDDED,
                    ..
                }
            ),
            "{error}"
        );
        assert!(
            error.to_string().contains("no service binary here"),
            "{error}"
        );
    });
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    assert_eq!(embedded_epoch(&slot), 2, "released and re-owned");
    assert!(admission.admit().is_ok(), "admission reopened");
    assert!(
        matches!(
            lease::try_lock_workspace(&dir),
            Err(crate::error::AppError::NotOwner(_))
        ),
        "the desktop holds the lock again"
    );

    // Take-back is only for connect mode.
    let error = host::take_back_from_service(&slot, &admission, &dir).unwrap_err();
    assert!(
        matches!(
            error,
            HostError::SwitchFailed {
                now: host::DESKTOP_EMBEDDED,
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    drop(std::mem::replace(
        &mut *slot.lock().unwrap(),
        HostMode::Switching("test over".into()),
    ));
}

#[test]
fn a_take_back_after_the_service_died_still_re_owns_the_workspace() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let service = published_service(&dir);
    let connected = match host::open_or_connect(&dir) {
        Ok(HostMode::Connected(connected)) => connected,
        Ok(other) => panic!("expected connect mode, got {}", other.kind()),
        Err(error) => panic!("never connected: {error}"),
    };
    let slot = Mutex::new(HostMode::Connected(connected));
    let admission = Admission::default();
    // The service is stopped by someone else (or crashed) before the take-back.
    assert_eq!(
        service::stop(&dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    service.join().unwrap().unwrap();

    host::take_back_from_service(&slot, &admission, &dir).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    assert_eq!(embedded_epoch(&slot), 2);
    drop(std::mem::replace(
        &mut *slot.lock().unwrap(),
        HostMode::Switching("test over".into()),
    ));
}

/// The launcher the desktop really uses: the service BINARY, spawned
/// detached beside the test executable's own build output. When `cargo test`
/// built the binaries (it does whenever the package's integration tests are
/// in the plan) the whole hand-over runs against a real second process and
/// the take-back stops it; when the binary is absent the launcher must fail
/// with the reason and the desktop must fall back to embedded — either way
/// the assertion is exact.
#[test]
fn the_executable_launcher_hands_over_to_a_real_service_process_when_the_binary_is_built() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    // target/debug/deps/<test exe> -> target/debug/<service exe>
    let exe = std::env::current_exe()
        .ok()
        .and_then(|test_exe| {
            test_exe
                .parent()?
                .parent()
                .map(|debug| host::service_executable_beside(&debug.join("x")))
        })
        .expect("a build output directory");
    let launcher = host::ExecutableLauncher { exe: exe.clone() };
    let workspace = open_workspace(
        &dir.join(crate::db::DB_FILE_NAME),
        HolderKind::DesktopEmbedded,
    )
    .unwrap();
    let slot = Mutex::new(HostMode::Embedded(workspace));
    let admission = Admission::default();
    let sink = Arc::new(RecordingLedgerSink::default());

    let outcome = host::hand_over_to_service(&slot, &admission, &launcher, sink, &dir);
    if !exe.is_file() {
        let error = outcome.expect_err("no binary: the launch fails");
        assert!(
            error.to_string().contains("service binary not found"),
            "{error}"
        );
        assert_eq!(
            mode_kind(&slot),
            host::DESKTOP_EMBEDDED,
            "fell back to embedded"
        );
        eprintln!(
            "service binary absent at {}; only the failure path was exercised",
            exe.display()
        );
        drop(std::mem::replace(
            &mut *slot.lock().unwrap(),
            HostMode::Switching("test over".into()),
        ));
        return;
    }
    outcome.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(mode_kind(&slot), host::DESKTOP_CONNECT);
    let (pid, port) = match &*slot.lock().unwrap() {
        HostMode::Connected(connected) => (
            connected.proxy().manifest.pid,
            connected.proxy().manifest.port,
        ),
        other => panic!("{}", other.kind()),
    };
    assert_ne!(
        pid,
        std::process::id(),
        "a separate process owns the workspace"
    );
    assert!(
        dir.join(host::SERVICE_LOG_FILE_NAME).is_file(),
        "the service's output goes to its log"
    );

    host::take_back_from_service(&slot, &admission, &dir).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    assert_eq!(embedded_epoch(&slot), 3);
    let refused = std::net::TcpStream::connect_timeout(
        &(std::net::Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_secs(1),
    );
    assert!(refused.is_err(), "the service process stopped listening");
    let log = std::fs::read_to_string(dir.join(host::SERVICE_LOG_FILE_NAME)).unwrap();
    assert!(
        log.contains("shutdown requested") && log.contains("stopped"),
        "{log}"
    );
    drop(std::mem::replace(
        &mut *slot.lock().unwrap(),
        HostMode::Switching("test over".into()),
    ));
}

// ---------- 2026-09-18 acceptance regressions (H1, H2, M1) ----------

/// A workspace file with one dataset the service can run, created before
/// any owner (the desktop or the service) opens it.
fn seeded_workspace(dir: &std::path::Path) -> (i64, String) {
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    let db: SharedDb = Arc::new(Mutex::new(conn));
    let candles = alternating_candles(240, 1_577_836_800_000);
    import_dataset(&db, &candles)
}

/// A desktop connected to an in-process service on `dir`, following it.
fn connected_and_following(
    dir: &std::path::Path,
) -> (
    JoinHandle<Result<(), ServiceError>>,
    crate::runtime::connect::ConnectedHost,
    Arc<RecordingLedgerSink>,
) {
    let service = published_service(dir);
    let connected = match host::open_or_connect(dir) {
        Ok(HostMode::Connected(connected)) => connected,
        Ok(other) => panic!("expected connect mode, got {}", other.kind()),
        Err(error) => panic!("never connected: {error}"),
    };
    let sink = Arc::new(RecordingLedgerSink::default());
    connected
        .follow_events(sink.clone(), connected.ledger_end().unwrap())
        .unwrap();
    (service, connected, sink)
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// H1: a take-back whose `stop` is refused leaves the desktop connected —
/// and still FOLLOWING. The service keeps working; the window keeps seeing
/// what it does, including the run's Done.
#[test]
fn a_failed_take_back_keeps_forwarding_the_services_events() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let (dataset_id, dataset_hash) = seeded_workspace(&dir);
    let (service, connected, sink) = connected_and_following(&dir);
    let slot = Mutex::new(HostMode::Connected(connected));
    let admission = Admission::default();

    // The take-back's `stop` is refused (401): the token file names a token
    // the service does not know, while the desktop's own client still holds
    // the right one.
    let token_path = crate::runtime::control_api::token_path(&dir);
    let real_token = std::fs::read_to_string(&token_path).unwrap();
    std::fs::write(
        &token_path,
        "0".repeat(crate::runtime::control_api::TOKEN_HEX_LEN),
    )
    .unwrap();
    let error = host::take_back_from_service(&slot, &admission, &dir).unwrap_err();
    assert!(
        matches!(
            error,
            HostError::SwitchFailed {
                now: host::DESKTOP_CONNECT,
                ..
            }
        ),
        "{error}"
    );
    std::fs::write(&token_path, real_token).unwrap();
    assert_eq!(mode_kind(&slot), host::DESKTOP_CONNECT);

    // Still connected in every sense: commands work AND events arrive.
    let proxy = match &*slot.lock().unwrap() {
        HostMode::Connected(connected) => {
            assert!(
                connected.is_following(),
                "the forwarder must survive a failed take-back"
            );
            connected.proxy()
        }
        other => panic!("{}", other.kind()),
    };
    let run_id = proxy
        .start(runner_config(dataset_id, &dataset_hash, 1))
        .unwrap();
    let done = sink.wait_for_done();
    assert_eq!(done["runId"], run_id);
    assert_eq!(
        done["status"], "completed",
        "restored Connected mode must still forward the service's Done event"
    );

    // A take-back that can reach the service succeeds afterwards.
    host::take_back_from_service(&slot, &admission, &dir).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(mode_kind(&slot), host::DESKTOP_EMBEDDED);
    service.join().unwrap().unwrap();
    drop(std::mem::replace(
        &mut *slot.lock().unwrap(),
        HostMode::Switching("test over".into()),
    ));
}

/// H2: the service completes a run but the ledger refuses the Done row
/// (contract §3: an append failure records a gap). The rows the window got
/// cannot show the completion, so the bridge must tell it to re-read —
/// once for that gap, not on every poll.
#[test]
fn a_missing_terminal_ledger_row_makes_the_window_re_read_once() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let (dataset_id, dataset_hash) = seeded_workspace(&dir);
    let (service, connected, sink) = connected_and_following(&dir);
    let proxy = connected.proxy();
    // A persistent trigger: it applies to the service's connection too.
    connected
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER deny_done BEFORE INSERT ON runtime_events
             WHEN NEW.channel = 'discovery://done' BEGIN SELECT RAISE(ABORT, 'deny_done'); END;",
        )
        .unwrap();

    let run_id = proxy
        .start(runner_config(dataset_id, &dataset_hash, 1))
        .unwrap();
    wait_until("the run to complete in the database", || {
        proxy
            .progress(run_id)
            .map(|run| run["status"] == "completed")
            .unwrap_or(false)
    });
    wait_until("the window to be told to re-read the gap", || {
        sink.resnapshots
            .lock()
            .unwrap()
            .iter()
            .any(|(reason, _)| reason.contains("gap"))
    });
    let page = proxy.client.events(0, None, Duration::ZERO).unwrap();
    assert!(
        page["ledgerGap"].is_object(),
        "the refused append left a gap marker: {page}"
    );
    assert!(
        !sink.channels().iter().any(|c| c == DISCOVERY_DONE_EVENT),
        "no Done row could be forwarded"
    );
    let (reason, at) = sink
        .resnapshots
        .lock()
        .unwrap()
        .iter()
        .find(|(reason, _)| reason.contains("gap"))
        .unwrap()
        .clone();
    assert!(reason.contains("gap"), "{reason}");
    assert_eq!(at, page["stateVersion"].as_i64().unwrap());
    assert_eq!(
        proxy.progress(run_id).unwrap()["status"],
        "completed",
        "what the re-read returns"
    );

    // The same marker is not re-announced on later polls.
    thread::sleep(crate::runtime::connect::FORWARD_POLL + Duration::from_millis(500));
    let notifications = sink.resnapshots.lock().unwrap().clone();
    assert_eq!(
        notifications
            .iter()
            .filter(|(reason, _)| reason.contains("gap"))
            .count(),
        1,
        "{notifications:?}"
    );
    // The state can also move without a ledger row before the gap, which is one
    // more fact to re-read for. Each is announced once.
    let causes: HashSet<&str> = notifications
        .iter()
        .map(|(reason, _)| reason.as_str())
        .collect();
    assert_eq!(causes.len(), notifications.len(), "{notifications:?}");
    assert_eq!(sink.lost.load(Ordering::SeqCst), 0);

    connected
        .db
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER deny_done;")
        .unwrap();
    connected.stop_following();
    assert_eq!(
        service::stop(&dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    service.join().unwrap().unwrap();
    drop(connected);
}

/// M1: the service goes away and comes back (a restart, new epoch). The
/// desktop's forwarder rediscovers THIS workspace's endpoint — refusing a
/// stale one and another workspace's copied here — replaces the proxy the
/// commands use, tells the window, and follows the new service's rows.
#[test]
fn a_restarted_service_is_rediscovered_and_another_workspaces_endpoint_is_refused() {
    let dir = fresh_dir();
    let _guard = TestDir::at(dir.clone());
    let (dataset_id, dataset_hash) = seeded_workspace(&dir);
    let (first_service, connected, sink) = connected_and_following(&dir);
    let old_proxy = connected.proxy();
    assert_eq!(old_proxy.manifest.epoch, 1);

    // The service stops (its endpoint withdrawn): lost, once.
    assert_eq!(
        service::stop(&dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    first_service.join().unwrap().unwrap();
    wait_until("the lost notification", || {
        sink.lost.load(Ordering::SeqCst) == 1
    });

    // Another workspace's live endpoint copied into this directory must
    // not be mistaken for ours.
    let other_dir = fresh_dir();
    let _other_guard = TestDir::at(other_dir.clone());
    let other_service = published_service(&other_dir);
    for name in [
        crate::runtime::control_api::MANIFEST_FILE_NAME,
        crate::runtime::control_api::TOKEN_FILE_NAME,
    ] {
        std::fs::copy(other_dir.join(name), dir.join(name)).unwrap();
    }
    thread::sleep(crate::runtime::connect::RECONNECT_PAUSE * 3);
    assert_eq!(
        sink.restored.load(Ordering::SeqCst),
        0,
        "another workspace's endpoint was accepted"
    );
    assert_eq!(
        service::stop(&other_dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    other_service.join().unwrap().unwrap();
    crate::runtime::control_api::remove_endpoint_files(&dir).unwrap();

    // The workspace's own service restarts (epoch 2): rediscovered.
    let second_service = {
        let dir = dir.clone();
        thread::spawn(move || service::run(&dir, fast_service()))
    };
    wait_until("the restored notification", || {
        sink.restored.load(Ordering::SeqCst) == 1
    });
    let new_proxy = connected.proxy();
    assert_eq!(
        new_proxy.manifest.epoch, 2,
        "the host's proxy now names the restarted service"
    );
    assert_ne!(
        new_proxy.manifest.instance_id,
        old_proxy.manifest.instance_id
    );
    assert!(new_proxy.info().is_ok(), "desktop proxy live");
    assert!(
        sink.resnapshots
            .lock()
            .unwrap()
            .iter()
            .any(|(reason, _)| reason.contains("reconnected")),
        "the window re-reads after a reconnect"
    );
    assert!(
        old_proxy.info().is_err(),
        "the old endpoint is gone for good"
    );

    // Reads, commands, and events all flow through the new service.
    assert_eq!(new_proxy.active().unwrap(), Value::Null);
    let run_id = new_proxy
        .start(runner_config(dataset_id, &dataset_hash, 1))
        .unwrap();
    let done = sink.wait_for_done();
    assert_eq!(done["runId"], run_id);
    assert_eq!(done["status"], "completed");

    connected.stop_following();
    assert_eq!(
        service::stop(&dir, TEST_TIMEOUT).unwrap(),
        service::StopOutcome::Stopped
    );
    second_service.join().unwrap().unwrap();
    drop(connected);
}

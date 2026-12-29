//! RUNNER-EXEC-001: backend discovery orchestration.
//!
//! The pure computation stays in `execution`; this module owns the fixed CPU
//! worker pool, cooperative controls, the single SQLite coordinator/writer,
//! checkpointed progress, and post-commit events. Compute workers only
//! receive immutable owned/`Arc` data and never receive a database handle.
//!
//! P02 (docs/research-runtime-contract.md §0): this module is host-agnostic.
//! Events leave through the `DiscoveryEventSink` trait only; the desktop's
//! Tauri implementation lives in `crate::desktop::discovery_events`, and
//! `runtime::boundary_tests` asserts no `tauri` symbol re-enters here.

/// P13c-4b-2c-5b design-2a: the coupled corpus through the original producers.
#[cfg(test)]
mod coupled_corpus_controls;
/// RUNNER-UI-001a: asserts the emitted `discovery-event-v1` JSON against the
/// authored fixture the TypeScript client parses. Test-only; no runtime effect.
#[cfg(test)]
mod event_contract_tests;
pub(crate) mod execution;
pub(crate) mod numeric_admission;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trial_projection_controls;

use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use alpha_factor_forge::discovery_core::benchmarks::bars_per_year;
use alpha_factor_forge::discovery_core::config::{parse_discovery_config, ResolvedDiscoveryConfig};
use alpha_factor_forge::discovery_core::enumerate::{
    enumerate_candidates, CandidatePlan, EnumeratedCandidate, EnumerationCounts,
};
use alpha_factor_forge::discovery_core::market_data;
use alpha_factor_forge::discovery_core::price_jump::price_jumps;
use alpha_factor_forge::discovery_core::split::plan_validation_split;
use alpha_factor_forge::discovery_core::types::Candle as CoreCandle;
use alpha_factor_forge::discovery_core::walk_forward::{
    WalkForwardStatus, WALK_FORWARD_EVIDENCE_VERSION, WALK_FORWARD_VERSION,
};
use rusqlite::OptionalExtension;
use serde::Serialize;
use serde_json::{json, Value};

use crate::db::campaign::CampaignAdmissionRecord;
use crate::db::discovery::{
    self, CandidateAssessment, CandidateJobSpec, ClaimedCandidateJobs, DiscoveryJobRow,
    DiscoveryRunRow, JobStatus, RecoveryReport, RequestOutcome, RunStatus, Segment,
    DISCOVERY_PROGRESS_VERSION,
};
use crate::db::repositories::{self, StrategyDef};
use crate::error::{AppError, AppResult};
use crate::research::artifacts::{ArtifactRef, ArtifactStore};
use crate::research::campaign_admission::{
    evaluate_campaign_admission, validate_campaign_binding, CampaignAdmissionInput,
    CampaignAdmissionReport, CandidateFeasibility, LedgerInput,
};
use crate::research::campaign_snapshot::{resolve_campaign_instrument, ResolvedInstrument};
use crate::research::history::{self as history, AttemptDraft, HypothesisDraft};
use crate::research::trial_ledger::{
    split_hash_for, TrialBatchInput, TrialEventInput, TrialKind, TrialLedger, TrialOrigin,
};
use crate::research::trial_ledger_workspace::{self, unique_snapshot};
use crate::research::{
    canonical_json, sha256_hex, CANDIDATE_RESULT_VERSION, CANDIDATE_RESULT_VERSION_V2,
};
use alpha_factor_forge::discovery_core::campaign::{freeze_campaign, FrozenCampaignDeclaration};

use self::execution::{
    candidate_walk_forward_report, declared_walk_forward_plan, execute_candidate,
    execute_candidate_walk_forward, CandidateExecutionOutput, ExecuteCandidateArgs,
    ExecutionDataset,
};

pub const DISCOVERY_EVENT_VERSION: &str = "discovery-event-v1";
pub const DISCOVERY_PROGRESS_EVENT: &str = "discovery://progress";
pub const DISCOVERY_RESULT_EVENT: &str = "discovery://result";
pub const DISCOVERY_DONE_EVENT: &str = "discovery://done";

type SharedDb = Arc<Mutex<rusqlite::Connection>>;

/// The command names the runner records outcomes under (P03b R1). They are
/// the dispatcher's whitelist names; the runner only needs them as labels.
const START_COMMAND: &str = "discovery.start";
const CAMPAIGN_START_COMMAND: &str = "campaign.start";
const RESUME_COMMAND: &str = "discovery.resume";
const PAUSE_COMMAND: &str = "discovery.pause";
const CANCEL_COMMAND: &str = "discovery.cancel";

/// What `pause` answers when the coordinator failed / was cancelled while
/// draining. One definition, because the coordinator records the same text
/// as the request's outcome BEFORE `pause` returns it.
fn pause_failed_message(run_id: i64) -> String {
    format!("discovery run {run_id} failed while draining for pause")
}

fn pause_cancelled_message(run_id: i64) -> String {
    format!("discovery run {run_id} was cancelled while draining for pause")
}

/// DSL-WARMUP-NOT-001 S3 (docs/plans/dsl-warmup-not-v1.md §4.3, D3): a NEW
/// run refuses any DSL base whose document is v1 and uses `NOT`. Only the
/// start path calls this; resume re-reads the stored config without it, so a
/// run created before this rule continues unchanged.
fn refuse_legacy_negation(config: &ResolvedDiscoveryConfig) -> AppResult<()> {
    #[cfg(test)]
    if ADMIT_LEGACY_NEGATION_FOR_TESTS.with(std::cell::Cell::get) {
        return Ok(());
    }
    for (index, base) in config.bases.iter().enumerate() {
        if base.strategy["mode"] == "dsl"
            && alpha_factor_forge::discovery_core::dsl::uses_legacy_negation(&base.strategy["dsl"])
        {
            return Err(other(format!(
                "discoveryConfig.bases[{index}] (\"{}\") is a strategy-dsl-v1 document that uses NOT: \
                 under v1, NOT turns warm-up and missing values into signals, so new runs refuse it \
                 (DSL-WARMUP-NOT-001). Write it as strategy-dsl-v2 (same grammar, three-valued logic) \
                 and pin contracts.strategyDsl to strategy-dsl-v2",
                base.id
            )));
        }
    }
    Ok(())
}

/// RAW-SPLIT-GUARD-001: a NEW run refuses bars with a split or a similar step,
/// which every backtest would count as profit or loss. Only bars before any
/// possible Test bar are looked at, so the answer says nothing about Test. A
/// dataset too short to split is left to the check that names that problem.
fn refuse_price_jumps(dataset_id: i64, candles: &[CoreCandle]) -> AppResult<()> {
    let Ok(plan) = plan_validation_split(candles.len() as i64, 0) else {
        return Ok(());
    };
    let Some(jump) = price_jumps(&candles[..plan.test.from as usize]).next() else {
        return Ok(());
    };
    let day = chrono::DateTime::from_timestamp_millis(jump.time).map_or_else(
        || jump.time.to_string(),
        |time| time.format("%Y-%m-%d %H:%M UTC").to_string(),
    );
    Err(other(format!(
        "dataset {dataset_id}: the price jumps from {} to {} between two bars, at {day}. That looks like a \
         split, a redenominated token or another coin under the same symbol, and a backtest would count it \
         as profit or loss, so new runs refuse it (RAW-SPLIT-GUARD-001). Import prices adjusted for it, or \
         only the bars on one side of it",
        jump.from, jump.to,
    )))
}

#[cfg(test)]
thread_local! {
    /// Test seam only: lets a test create the kind of v1 run that existed
    /// before S3, to prove that resume still continues it.
    static ADMIT_LEGACY_NEGATION_FOR_TESTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn other(message: impl Into<String>) -> AppError {
    AppError::Other(message.into())
}

fn lock<'a, T>(mutex: &'a Mutex<T>, label: &str) -> AppResult<MutexGuard<'a, T>> {
    mutex
        .lock()
        .map_err(|_| other(format!("{label} lock poisoned")))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryProgressCounts {
    pub total_candidates: i64,
    pub queued_candidates: i64,
    pub running_candidates: i64,
    pub completed_candidates: i64,
    pub failed_candidates: i64,
    pub skipped_candidates: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryJobIds {
    pub train: i64,
    pub validation: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryCandidateDigest {
    pub candidate_index: i64,
    pub strategy_id: i64,
    pub dataset_id: i64,
    pub job_ids: DiscoveryJobIds,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryProgressEvent {
    pub event_version: &'static str,
    pub sequence: u64,
    pub run_id: i64,
    pub status: RunStatus,
    pub counts: DiscoveryProgressCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate: Option<DiscoveryCandidateDigest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_strategy_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResultEvent {
    pub event_version: &'static str,
    pub sequence: u64,
    pub run_id: i64,
    pub candidate_index: i64,
    pub job_ids: DiscoveryJobIds,
    pub strategy_id: i64,
    pub strategy_hash: String,
    pub dataset_id: i64,
    pub validation_record_id: i64,
    pub gate_passed: bool,
    pub score: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryDoneEvent {
    pub event_version: &'static str,
    pub sequence: u64,
    pub run_id: i64,
    pub status: RunStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_strategy_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

#[derive(Clone, Debug)]
pub enum DiscoveryEvent {
    Progress(DiscoveryProgressEvent),
    Result(DiscoveryResultEvent),
    Done(DiscoveryDoneEvent),
}

/// Event boundary used by the desktop host (`desktop::discovery_events`) and
/// by coordinator tests.
///
/// Emission errors never roll back or fail already-committed work. The
/// database is the source of truth and the frontend can re-query progress.
pub trait DiscoveryEventSink: Send + Sync {
    fn emit(&self, event: &DiscoveryEvent) -> Result<(), String>;
}

fn emit_after_commit(sink: &dyn DiscoveryEventSink, event: DiscoveryEvent) {
    if let Err(error) = sink.emit(&event) {
        eprintln!("discovery event emission failed after commit: {error}");
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryProgressSnapshot {
    pub version: &'static str,
    pub run_id: i64,
    pub name: String,
    pub status: RunStatus,
    pub counts: DiscoveryProgressCounts,
    pub current_candidate_indexes: Vec<i64>,
    pub best_strategy_id: Option<i64>,
    pub error_message: Option<String>,
    pub last_event_sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ControlPhase {
    Running,
    PauseRequested,
    CancelRequested,
    Failed,
    Completed,
    Paused,
}

#[derive(Debug)]
struct ControlState {
    phase: ControlPhase,
    last_sequence: u64,
    /// P03a: the lease epoch this coordinator runs under; every write the
    /// coordinator makes is checked inside its store transaction.
    epoch: Option<i64>,
    /// P03b R1: the command request that asked for the pending pause. The
    /// coordinator records its outcome in whichever transaction resolves the
    /// pause — the Paused transition (accepted), completion winning the race
    /// (accepted), a run failure (rejected), or a cancel (rejected) — BEFORE
    /// the phase changes and `pause` wakes up to answer the same thing.
    pause_request_id: Option<String>,
}

impl ControlState {
    fn reserve_sequences(&mut self, count: u64) -> AppResult<u64> {
        let first = self
            .last_sequence
            .checked_add(1)
            .ok_or_else(|| other("discovery event sequence overflow"))?;
        self.last_sequence = self
            .last_sequence
            .checked_add(count)
            .ok_or_else(|| other("discovery event sequence overflow"))?;
        Ok(first)
    }
}

#[derive(Debug)]
struct RunControl {
    state: Mutex<ControlState>,
    changed: Condvar,
}

impl RunControl {
    fn new(last_sequence: u64, epoch: Option<i64>) -> Self {
        Self {
            state: Mutex::new(ControlState {
                phase: ControlPhase::Running,
                last_sequence,
                epoch,
                pause_request_id: None,
            }),
            changed: Condvar::new(),
        }
    }
}

#[derive(Clone)]
struct RuntimeDataset {
    id: i64,
    content_hash: String,
    interval: String,
}

#[derive(Clone)]
struct ScheduledCandidate {
    candidate: EnumeratedCandidate,
    strategy_id: i64,
}

/// P12d-2c: the campaign a run is bound to — one declared instrument of a
/// `research-campaign-declaration-v1` document (one run per instrument,
/// maintainer decision 2026-09-29).
#[derive(Clone, Debug)]
pub struct CampaignStart {
    pub declaration: Value,
    pub instrument_id: String,
}

/// A campaign binding checked against the run before any write.
struct BoundCampaign {
    frozen: FrozenCampaignDeclaration,
    instrument_id: String,
    resolved: ResolvedInstrument,
    /// Derived here for the complete enumerated candidate set.
    candidates: Vec<CandidateFeasibility>,
}

impl BoundCampaign {
    /// The first decision, from the count read with this registration.
    fn evaluate(
        &self,
        conn: &rusqlite::Connection,
        registered: &LineageRegistration,
    ) -> AppResult<CampaignAdmissionReport> {
        let legacy = trial_ledger_workspace::unknown_legacy_families(conn)?;
        evaluate_campaign_admission(&CampaignAdmissionInput {
            campaign: &self.frozen,
            instrument_id: &self.instrument_id,
            resolved: &self.resolved,
            earlier_snapshot: None,
            batch_id: &registered.batch_id,
            ledger: LedgerInput::Registered(&registered.admission),
            legacy_trials_unknown: &legacy,
            candidates: &self.candidates,
        })
    }
}

impl DiscoveryRunner {
    fn bind_campaign(
        &self,
        conn: &rusqlite::Connection,
        start: &CampaignStart,
        config: &ResolvedDiscoveryConfig,
        candidates: &[EnumeratedCandidate],
        dataset: &VerifiedDataset,
        candle_count: usize,
    ) -> AppResult<BoundCampaign> {
        if self.trial_ledger.is_none() {
            return Err(other("a campaign run needs the workspace's trial ledger"));
        }
        let frozen =
            freeze_campaign(&start.declaration).map_err(|error| other(error.to_string()))?;
        let walk_forward = config.walk_forward.ok_or_else(|| {
            other("a campaign run needs a discovery-config-v3 walk-forward declaration")
        })?;
        let resolved = resolve_campaign_instrument(conn, &frozen, &start.instrument_id)?;
        if resolved.dataset_id != dataset.id
            || resolved.dataset_hash != dataset.content_hash
            || resolved.bar_count != candle_count as u64
        {
            return Err(other(format!(
                "campaign {}: the run's dataset is not the declared snapshot's dataset",
                start.instrument_id
            )));
        }
        let feasibility: Vec<CandidateFeasibility> = candidates
            .iter()
            .map(|candidate| {
                let (report, error) = match candidate_walk_forward_report(
                    config,
                    candidate,
                    candle_count,
                    walk_forward,
                ) {
                    Ok(report) => (Some(report), None),
                    Err(error) => (None, Some(error.to_string())),
                };
                CandidateFeasibility {
                    candidate_index: candidate.index,
                    strategy_hash: candidate.strategy_hash.clone(),
                    report,
                    error,
                }
            })
            .collect();
        validate_campaign_binding(&frozen, &start.instrument_id, &resolved, &feasibility)?;
        Ok(BoundCampaign {
            frozen,
            instrument_id: start.instrument_id.clone(),
            resolved,
            candidates: feasibility,
        })
    }
}

struct PreparedRun {
    config: Arc<ResolvedDiscoveryConfig>,
    enumeration: EnumerationCounts,
    tested_combinations: i64,
    dataset: Arc<RuntimeDataset>,
    candles: Arc<Vec<CoreCandle>>,
    candidates: Vec<ScheduledCandidate>,
    total_candidates: i64,
    completed_candidates: i64,
}

#[derive(Clone)]
struct CandidateWork {
    claimed: ClaimedCandidateJobs,
    candidate: EnumeratedCandidate,
    strategy_id: i64,
    config: Arc<ResolvedDiscoveryConfig>,
    dataset: Arc<RuntimeDataset>,
    candles: Arc<Vec<CoreCandle>>,
    tested_combinations: i64,
}

struct WorkerOutcome {
    work: CandidateWork,
    result: Result<CandidateExecutionOutput, String>,
}

trait CandidateExecutor: Send + Sync {
    fn execute(&self, work: &CandidateWork) -> Result<CandidateExecutionOutput, String>;
}

struct ProductionExecutor;

impl CandidateExecutor for ProductionExecutor {
    fn execute(&self, work: &CandidateWork) -> Result<CandidateExecutionOutput, String> {
        let args = ExecuteCandidateArgs {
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
        };
        let mut output = execute_candidate(&args).map_err(|error| error.to_string())?;
        if let Some(input) = work.config.walk_forward {
            let plan = declared_walk_forward_plan(
                &work.config,
                &work.candidate,
                work.candles.len(),
                input,
            )
            .map_err(|error| error.to_string())?;
            output.walk_forward = Some(
                execute_candidate_walk_forward(&args, &plan).map_err(|error| error.to_string())?,
            );
        }
        Ok(output)
    }
}

fn preflight_walk_forward(
    config: &ResolvedDiscoveryConfig,
    candidates: &[EnumeratedCandidate],
    candle_count: usize,
) -> AppResult<()> {
    let Some(input) = config.walk_forward else {
        return Ok(());
    };
    for candidate in candidates {
        declared_walk_forward_plan(config, candidate, candle_count, input).map_err(|error| {
            other(format!(
                "candidate {} walk-forward preflight: {error}",
                candidate.index
            ))
        })?;
    }
    Ok(())
}

/// Cloneable manager handle. Exactly one control exists for each in-process
/// running coordinator. A recovered paused run deliberately has no control
/// until the user explicitly calls resume.
#[derive(Clone)]
pub struct DiscoveryRunner {
    controls: Arc<Mutex<HashMap<i64, Arc<RunControl>>>>,
    executor: Arc<dyn CandidateExecutor>,
    /// P03a: the workspace ownership epoch this runner writes under, handed
    /// over by `runtime::open_workspace`. `None` means "no lease" and is
    /// only for tests and pre-lease callers; production always sets it.
    epoch: Option<i64>,
    /// P05: where a completed candidate's immutable result artifact is
    /// written before its attempt is completed. `None` (tests, in-memory
    /// workspaces) records the attempt without a file; production always
    /// sets it (`runtime::open_workspace`).
    artifact_store: Option<Arc<ArtifactStore>>,
    trial_ledger: Option<Arc<TrialLedger>>,
    workspace_id: Option<String>,
}

impl Default for DiscoveryRunner {
    fn default() -> Self {
        Self {
            controls: Arc::new(Mutex::new(HashMap::new())),
            executor: Arc::new(ProductionExecutor),
            epoch: None,
            artifact_store: None,
            trial_ledger: None,
            workspace_id: None,
        }
    }
}

impl DiscoveryRunner {
    /// A runner that writes under `epoch` and refuses to write once the
    /// workspace has moved to another epoch (contract §1.3).
    pub fn with_epoch(epoch: i64) -> Self {
        Self {
            epoch: Some(epoch),
            ..Self::default()
        }
    }

    pub fn epoch(&self) -> Option<i64> {
        self.epoch
    }

    /// P05: keep every completed candidate's full result in `store`.
    pub fn with_artifact_store(mut self, store: ArtifactStore) -> Self {
        self.artifact_store = Some(Arc::new(store));
        self
    }

    pub fn artifact_store(&self) -> Option<&ArtifactStore> {
        self.artifact_store.as_deref()
    }

    /// The registry this runner registers trials into (read-only use:
    /// AGENT-API-5 reports per-dataset counts from it).
    pub fn trial_ledger(&self) -> Option<&TrialLedger> {
        self.trial_ledger.as_deref()
    }

    pub fn with_trial_ledger(mut self, ledger: Arc<TrialLedger>, workspace_id: &str) -> Self {
        self.trial_ledger = Some(ledger);
        self.workspace_id = Some(workspace_id.into());
        self
    }

    fn check_candidate_registration(
        &self,
        conn: &rusqlite::Connection,
        run_id: i64,
        candidate_index: i64,
    ) -> AppResult<()> {
        let Some(ledger) = &self.trial_ledger else {
            return Ok(());
        };
        trial_ledger_workspace::require_current(ledger, conn)?;
        let event: Option<String> = conn
            .query_row(
                "SELECT trial_event_id FROM research_attempts
             WHERE discovery_run_id = ?1 AND candidate_index = ?2 AND status = 'submitted'",
                rusqlite::params![run_id, candidate_index],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let event = event.ok_or_else(|| other("trial_not_registered"))?;
        if !ledger
            .contains_event(&event)
            .map_err(|error| other(error.to_string()))?
        {
            return Err(other("trial_not_registered: event missing from registry"));
        }
        Ok(())
    }

    pub fn recover_orphans(&self, db: &SharedDb) -> AppResult<RecoveryReport> {
        let mut conn = lock(db, "db")?;
        discovery::assert_owner(&conn, self.epoch)?;
        discovery::recover_orphaned_runs(&mut conn, self.epoch)
    }

    pub fn start(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        raw_config: Value,
    ) -> AppResult<i64> {
        self.start_for_request(db, sink, raw_config, None)
    }

    /// `start` on behalf of a command request (P03b R1). The request's
    /// outcome is recorded with the store writes that decide it: `begun` with
    /// the run row, `accepted` with the initial checkpoint, `rejected` with
    /// the failure in between. A coordinator that fails to spawn AFTER the
    /// checkpoint is a failure of the (accepted) run, reported through its
    /// status and Done event, not a different answer to the command.
    pub fn start_for_request(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        raw_config: Value,
        request_id: Option<&str>,
    ) -> AppResult<i64> {
        self.start_inner(db, sink, raw_config, request_id, None)
    }

    /// P12d-2c: start a run bound to one declared instrument of a frozen
    /// campaign (docs/research-campaign-declaration-v1.md). The run config
    /// stays a v3 discovery config; the binding is checked against it before
    /// any write, trials register under the declared snapshot's family, and
    /// the admission decision is stored with the enqueue. A `NOT_ELIGIBLE`
    /// decision still runs: it only blocks later confirmation.
    pub fn start_campaign_for_request(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        raw_config: Value,
        campaign: &CampaignStart,
        request_id: Option<&str>,
    ) -> AppResult<i64> {
        self.start_inner(db, sink, raw_config, request_id, Some(campaign))
    }

    /// P12d-2d: start a run for one instrument of a campaign stored by
    /// `campaign.freeze` (runs start from the saved list, maintainer decision
    /// 2026-09-30). The stored declaration is re-frozen before it is used, so
    /// the desktop command and the `campaign.start` envelope share one path.
    pub fn start_stored_campaign_for_request(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        raw_config: Value,
        campaign_id: &str,
        instrument_id: &str,
        request_id: Option<&str>,
    ) -> AppResult<i64> {
        let campaign = {
            let conn = lock(&db, "db")?;
            crate::db::campaign::get_campaign(&conn, campaign_id)?.ok_or_else(|| {
                other(format!(
                    "campaign {campaign_id} not found; freeze it before starting runs"
                ))
            })?
        };
        let start = CampaignStart {
            declaration: campaign.document().clone(),
            instrument_id: instrument_id.to_string(),
        };
        self.start_campaign_for_request(db, sink, raw_config, &start, request_id)
    }

    fn start_inner(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        raw_config: Value,
        request_id: Option<&str>,
        campaign: Option<&CampaignStart>,
    ) -> AppResult<i64> {
        // The command whose first answer this start records (request_outcomes).
        let start_command = if campaign.is_some() {
            CAMPAIGN_START_COMMAND
        } else {
            START_COMMAND
        };
        let begun: Vec<RequestOutcome<'_>> = request_id
            .map(|request_id| vec![RequestOutcome::begun(request_id, start_command)])
            .unwrap_or_default();
        let logical_cores = logical_cores();
        let config = Arc::new(
            parse_discovery_config(&raw_config, logical_cores as f64)
                .map_err(|error| other(error.to_string()))?,
        );
        refuse_legacy_negation(&config)?;
        let plan = enumerate_candidates(&config).map_err(|error| other(error.to_string()))?;
        numeric_admission::refuse_unstorable_numbers(&raw_config, &plan.candidates)?;
        let raw_config_json = serde_json::to_string(&raw_config)?;

        let (run_id, prepared) = {
            let mut conn = lock(&db, "db")?;
            discovery::assert_owner(&conn, self.epoch)?;
            if let Some(active) = discovery::active_discovery_run(&conn)? {
                return Err(other(format!(
                    "discovery run {} is already {}",
                    active.id,
                    active.status.as_str()
                )));
            }
            let (dataset, candles) = load_verified_dataset(&conn, &config)?;
            refuse_price_jumps(dataset.id, &candles)?;
            preflight_walk_forward(&config, &plan.candidates, candles.len())?;
            // P12d-2c: every campaign check precedes the first write, so a run
            // that contradicts its campaign creates no run row and registers
            // no trials.
            let campaign = campaign
                .map(|start| {
                    self.bind_campaign(
                        &conn,
                        start,
                        &config,
                        &plan.candidates,
                        &dataset,
                        candles.len(),
                    )
                })
                .transpose()?;
            let mut scheduled = Vec::with_capacity(plan.candidates.len());
            let mut specs = Vec::with_capacity(plan.candidates.len());
            for candidate in &plan.candidates {
                let strategy = candidate_strategy_def(candidate)?;
                let strategy_id = repositories::get_or_insert_verified_runner_strategy(
                    &conn, self.epoch, &strategy,
                )?;
                scheduled.push(ScheduledCandidate {
                    candidate: candidate.clone(),
                    strategy_id,
                });
                specs.push(CandidateJobSpec {
                    candidate_index: candidate.index,
                    strategy_id,
                    dataset_id: dataset.id,
                });
            }

            let name = discovery_run_name(dataset.id, &dataset.content_hash)?;
            let run_id = discovery::create_discovery_run_with_outcomes(
                &conn,
                self.epoch,
                &name,
                &raw_config_json,
                &begun,
            )?;
            // P05: what each candidate is an attempt at, frozen with the
            // enqueue (ABC-05). Same transaction as the job rows.
            let lineage = run_lineage(
                &config,
                &raw_config,
                run_id,
                &dataset,
                &scheduled,
                self.epoch,
            )?;
            let trial_request = request_id
                .map(str::to_string)
                .unwrap_or_else(|| format!("run-{run_id}"));
            let mut admission = None;
            let registration = if let Some(ledger) = &self.trial_ledger {
                let workspace_id = self
                    .workspace_id
                    .as_deref()
                    .ok_or_else(|| other("workspace identity missing"))?;
                Some(match &campaign {
                    Some(bound) => {
                        let registered = register_lineage_with(
                            ledger,
                            &conn,
                            workspace_id,
                            &trial_request,
                            &config,
                            &dataset,
                            &lineage,
                            Some((
                                bound.instrument_id.clone(),
                                bound.resolved.snapshot_id.clone(),
                            )),
                        )?;
                        admission = Some(bound.evaluate(&conn, &registered)?);
                        (registered.event_ids, registered.head)
                    }
                    None => register_lineage(
                        ledger,
                        &conn,
                        workspace_id,
                        &trial_request,
                        &config,
                        &dataset,
                        &lineage,
                    )?,
                })
            } else {
                None
            };
            let binding = registration
                .as_ref()
                .map(|(ids, binding)| (ids.as_slice(), binding));
            let enqueued = match (&campaign, &admission, binding) {
                (Some(bound), Some(report), Some(binding)) => {
                    discovery::start_discovery_run_for_campaign(
                        &mut conn,
                        self.epoch,
                        run_id,
                        &specs,
                        &lineage,
                        binding,
                        &CampaignAdmissionRecord {
                            campaign: &bound.frozen,
                            report,
                            fee_pct: config.benchmark_costs.fee_pct,
                            slip_pct: config.benchmark_costs.slip_pct,
                        },
                    )
                }
                (Some(_), _, _) => Err(other("campaign admission was not evaluated")),
                (None, _, binding) => discovery::start_discovery_run_bound(
                    &mut conn,
                    self.epoch,
                    run_id,
                    &specs,
                    Some(&lineage),
                    binding,
                ),
            };
            if let Err(error) = enqueued {
                if matches!(error, AppError::StaleOwner(_)) {
                    return Err(error);
                }
                // The run row exists (idle) but was never queued. Record the
                // rejection on its own; if even that fails, the `begun` row
                // still proves the start never completed.
                let message = error.to_string();
                if let Some(request_id) = request_id {
                    let _ = discovery::record_request_rejection(
                        &conn,
                        self.epoch,
                        request_id,
                        start_command,
                        run_id,
                        &message,
                    );
                }
                return Err(other(message));
            }
            let initial_sequence = 1;
            let progress =
                stored_progress_json(plan.counts, plan.counts.final_unique, 0, initial_sequence)?;
            let accepted: Vec<RequestOutcome<'_>> = request_id
                .map(|request_id| vec![RequestOutcome::accepted(request_id, start_command, run_id)])
                .unwrap_or_default();
            if let Err(error) = discovery::update_discovery_progress_with_outcomes(
                &conn,
                self.epoch,
                run_id,
                RunStatus::Running,
                &progress,
                &accepted,
            ) {
                if matches!(error, AppError::StaleOwner(_)) {
                    return Err(error);
                }
                let message = format!("failed to initialize discovery progress: {error}");
                let rejected: Vec<RequestOutcome<'_>> = request_id
                    .map(|request_id| {
                        vec![RequestOutcome::rejected(
                            request_id,
                            start_command,
                            &message,
                        )]
                    })
                    .unwrap_or_default();
                let _ = discovery::fail_discovery_run_with_outcomes(
                    &conn, self.epoch, run_id, &message, &rejected,
                );
                return Err(other(message));
            }

            (
                run_id,
                PreparedRun {
                    config,
                    enumeration: plan.counts,
                    tested_combinations: plan.tested_combinations.n,
                    dataset: Arc::new(RuntimeDataset {
                        id: dataset.id,
                        content_hash: dataset.content_hash,
                        interval: dataset.interval,
                    }),
                    candles: Arc::new(candles),
                    candidates: scheduled,
                    total_candidates: plan.counts.final_unique,
                    completed_candidates: 0,
                },
            )
        };

        let control = Arc::new(RunControl::new(1, self.epoch));
        self.insert_control(run_id, control.clone())?;
        emit_after_commit(
            sink.as_ref(),
            DiscoveryEvent::Progress(DiscoveryProgressEvent {
                event_version: DISCOVERY_EVENT_VERSION,
                sequence: 1,
                run_id,
                status: RunStatus::Running,
                counts: DiscoveryProgressCounts {
                    total_candidates: prepared.total_candidates,
                    queued_candidates: prepared.total_candidates,
                    ..DiscoveryProgressCounts::default()
                },
                candidate: None,
                best_strategy_id: None,
            }),
        );
        if let Err(error) =
            self.spawn_coordinator(db.clone(), sink.clone(), run_id, control.clone(), prepared)
        {
            // The run was accepted (durably) a moment ago; losing its
            // coordinator is the run's failure, reported through its status
            // and Done event exactly like a failure one candidate later.
            self.remove_control(run_id, &control);
            let mut state = lock(&control.state, "discovery control")?;
            let message = format!("failed to spawn discovery coordinator: {error}");
            fail_run_after_commit(
                &db,
                sink.as_ref(),
                run_id,
                &mut state,
                &control.changed,
                &message,
            );
        }
        Ok(run_id)
    }

    pub fn resume(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
    ) -> AppResult<()> {
        self.resume_for_request(db, sink, run_id, None)
    }

    /// `resume` on behalf of a command request (P03b R1): `begun` with the
    /// Paused → Running transition, `accepted` with the resumed checkpoint,
    /// `rejected` if that checkpoint fails. As for `start`, a coordinator that
    /// fails to spawn afterwards fails the accepted run rather than the command.
    pub fn resume_for_request(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
        request_id: Option<&str>,
    ) -> AppResult<()> {
        let begun: Vec<RequestOutcome<'_>> = request_id
            .map(|request_id| vec![RequestOutcome::begun(request_id, RESUME_COMMAND)])
            .unwrap_or_default();
        if let Some(control) = self.control(run_id)? {
            let phase = lock(&control.state, "discovery control")?.phase;
            if phase == ControlPhase::Paused {
                self.remove_control(run_id, &control);
            } else {
                return Err(other(format!(
                    "discovery run {run_id} already has an active coordinator"
                )));
            }
        }
        let logical_cores = logical_cores();
        let (prepared, prior_sequence, resume_lineage) = {
            let conn = lock(&db, "db")?;
            let run = discovery::get_discovery_run(&conn, run_id)?;
            if run.status != RunStatus::Paused {
                return Err(other(format!(
                    "illegal run transition {} -> running",
                    run.status.as_str()
                )));
            }
            let raw: Value = serde_json::from_str(&run.config_json)?;
            let config = Arc::new(
                parse_discovery_config(&raw, logical_cores as f64)
                    .map_err(|error| other(error.to_string()))?,
            );
            let plan = enumerate_candidates(&config).map_err(|error| other(error.to_string()))?;
            let (dataset, candles) = load_verified_dataset(&conn, &config)?;
            preflight_walk_forward(&config, &plan.candidates, candles.len())?;
            let jobs = discovery::list_discovery_jobs(&conn, run_id)?;
            let strategies = repositories::list_strategies(&conn)?;
            let (scheduled, completed) = resume_candidates(&plan, &jobs, &strategies, dataset.id)?;
            // P05 acceptance follow-up: a run created before migration 0007
            // has queued jobs but no attempts. Reconstruct only those queued
            // candidates from the persisted config and freeze them in the
            // paused -> running transaction below. Existing P05 rows are
            // verified against this same lineage instead of rewritten.
            let resume_lineage =
                run_lineage(&config, &raw, run_id, &dataset, &scheduled, self.epoch)?;
            (
                PreparedRun {
                    config,
                    enumeration: plan.counts,
                    tested_combinations: plan.tested_combinations.n,
                    dataset: Arc::new(RuntimeDataset {
                        id: dataset.id,
                        content_hash: dataset.content_hash,
                        interval: dataset.interval,
                    }),
                    candles: Arc::new(candles),
                    candidates: scheduled,
                    total_candidates: plan.counts.final_unique,
                    completed_candidates: completed,
                },
                last_event_sequence(run.progress_json.as_deref()),
                resume_lineage,
            )
        };

        let resume_sequence = prior_sequence
            .checked_add(1)
            .ok_or_else(|| other("discovery event sequence overflow"))?;
        {
            let conn = lock(&db, "db")?;
            discovery::assert_owner(&conn, self.epoch)?;
            let registration = if let Some(ledger) = &self.trial_ledger {
                Some(trial_ledger_workspace::register_missing_lineage(
                    &conn,
                    ledger,
                    self.workspace_id
                        .as_deref()
                        .ok_or_else(|| other("workspace identity missing"))?,
                    &resume_lineage,
                )?)
            } else {
                None
            };
            discovery::resume_discovery_run_bound(
                &conn,
                self.epoch,
                run_id,
                &begun,
                &resume_lineage,
                registration.as_ref().map(|(events, head)| (events, head)),
            )?;
            let progress = stored_progress_json(
                prepared.enumeration,
                prepared.total_candidates,
                prepared.completed_candidates,
                resume_sequence,
            )?;
            let accepted: Vec<RequestOutcome<'_>> = request_id
                .map(|request_id| {
                    vec![RequestOutcome::accepted(request_id, RESUME_COMMAND, run_id)]
                })
                .unwrap_or_default();
            if let Err(error) = discovery::update_discovery_progress_with_outcomes(
                &conn,
                self.epoch,
                run_id,
                RunStatus::Running,
                &progress,
                &accepted,
            ) {
                if matches!(error, AppError::StaleOwner(_)) {
                    return Err(error);
                }
                let message = format!("failed to checkpoint resumed discovery: {error}");
                let rejected: Vec<RequestOutcome<'_>> = request_id
                    .map(|request_id| {
                        vec![RequestOutcome::rejected(
                            request_id,
                            RESUME_COMMAND,
                            &message,
                        )]
                    })
                    .unwrap_or_default();
                let _ = discovery::fail_discovery_run_with_outcomes(
                    &conn, self.epoch, run_id, &message, &rejected,
                );
                return Err(other(message));
            }
        }

        let control = Arc::new(RunControl::new(resume_sequence, self.epoch));
        self.insert_control(run_id, control.clone())?;
        emit_after_commit(
            sink.as_ref(),
            DiscoveryEvent::Progress(DiscoveryProgressEvent {
                event_version: DISCOVERY_EVENT_VERSION,
                sequence: resume_sequence,
                run_id,
                status: RunStatus::Running,
                counts: DiscoveryProgressCounts {
                    total_candidates: prepared.total_candidates,
                    queued_candidates: prepared.total_candidates - prepared.completed_candidates,
                    completed_candidates: prepared.completed_candidates,
                    ..DiscoveryProgressCounts::default()
                },
                candidate: None,
                best_strategy_id: None,
            }),
        );
        if let Err(error) =
            self.spawn_coordinator(db.clone(), sink.clone(), run_id, control.clone(), prepared)
        {
            // Accepted a moment ago; see `start_for_request`.
            self.remove_control(run_id, &control);
            let mut state = lock(&control.state, "discovery control")?;
            let message = format!("failed to spawn discovery coordinator: {error}");
            fail_run_after_commit(
                &db,
                sink.as_ref(),
                run_id,
                &mut state,
                &control.changed,
                &message,
            );
        }
        Ok(())
    }

    pub fn pause(&self, db: &SharedDb, run_id: i64) -> AppResult<()> {
        self.pause_for_request(db, run_id, None)
    }

    /// Shutdown requests a checkpoint without waiting for a worker. The
    /// host polls coordinator exit under its own deadline. A user pause
    /// already in flight keeps its request id and receives its own outcome.
    pub(crate) fn request_pause_for_shutdown(&self, run_id: i64) -> AppResult<()> {
        let Some(control) = self.control(run_id)? else {
            return Ok(());
        };
        match control.state.try_lock() {
            Ok(mut state) => {
                if state.phase == ControlPhase::Running {
                    state.phase = ControlPhase::PauseRequested;
                }
            }
            Err(std::sync::TryLockError::WouldBlock) => {} // Retry next poll.
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(other("discovery control lock poisoned during shutdown"))
            }
        }
        Ok(())
    }

    /// `pause` on behalf of a command request. The Paused transition happens
    /// in the coordinator after the in-flight candidate drains, so the request
    /// id rides on the control state and is recorded by that transition's
    /// transaction (P03b R1).
    pub fn pause_for_request(
        &self,
        db: &SharedDb,
        run_id: i64,
        request_id: Option<&str>,
    ) -> AppResult<()> {
        let control = self
            .control(run_id)?
            .ok_or_else(|| other(format!("discovery run {run_id} has no active coordinator")))?;
        // Control -> DB is the coordinator's universal lock order. Holding the
        // control lock makes "request pause" and "claim next pair" atomic with
        // respect to each other.
        let mut state = lock(&control.state, "discovery control")?;
        {
            let conn = lock(db, "db")?;
            let run = discovery::get_discovery_run(&conn, run_id)?;
            if run.status != RunStatus::Running || state.phase != ControlPhase::Running {
                return Err(other(format!(
                    "cannot pause discovery run {run_id} from {}",
                    run.status.as_str()
                )));
            }
        }
        state.phase = ControlPhase::PauseRequested;
        state.pause_request_id = request_id.map(str::to_owned);
        while state.phase == ControlPhase::PauseRequested {
            state = control
                .changed
                .wait(state)
                .map_err(|_| other("discovery control lock poisoned while pausing"))?;
        }
        match state.phase {
            ControlPhase::Paused | ControlPhase::Completed => Ok(()),
            ControlPhase::Failed => Err(other(pause_failed_message(run_id))),
            ControlPhase::CancelRequested => Err(other(pause_cancelled_message(run_id))),
            ControlPhase::Running | ControlPhase::PauseRequested => Err(other(
                "discovery pause acknowledgement entered an invalid state",
            )),
        }
    }

    pub fn cancel(
        &self,
        db: &SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
    ) -> AppResult<()> {
        self.cancel_for_request(db, sink, run_id, None)
    }

    /// `cancel` on behalf of a command request (effect recorded with the
    /// cancel transaction, P03b R1).
    pub fn cancel_for_request(
        &self,
        db: &SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
        request_id: Option<&str>,
    ) -> AppResult<()> {
        let own: Vec<RequestOutcome<'_>> = request_id
            .map(|request_id| vec![RequestOutcome::accepted(request_id, CANCEL_COMMAND, run_id)])
            .unwrap_or_default();
        if let Some(control) = self.control(run_id)? {
            let mut state = lock(&control.state, "discovery control")?;
            if !matches!(
                state.phase,
                ControlPhase::Running | ControlPhase::PauseRequested | ControlPhase::Paused
            ) {
                return Err(other(format!(
                    "discovery run {run_id} is not cancellable in its current coordinator state"
                )));
            }
            let sequence = state.reserve_sequences(1)?;
            // A pause still draining loses to this cancel: its request is
            // rejected in the same transaction, with the words `pause` will
            // answer once it wakes up.
            // H2: the pause request stays on the control state until the
            // transaction that answers it has COMMITTED. A cancel that rolls
            // back leaves the pause waiting, and whatever resolves it later
            // (completion, the drain, a failure, another cancel) still finds
            // its id and records its outcome.
            let pause_request_id = state.pause_request_id.clone();
            let cancelled_pause_message = pause_cancelled_message(run_id);
            let mut outcomes = own.clone();
            if let Some(pause_request_id) = pause_request_id.as_deref() {
                outcomes.push(RequestOutcome::rejected(
                    pause_request_id,
                    PAUSE_COMMAND,
                    &cancelled_pause_message,
                ));
            }
            let run = {
                let conn = lock(db, "db")?;
                discovery::assert_owner(&conn, self.epoch)?;
                discovery::cancel_discovery_run_with_outcomes(
                    &conn, self.epoch, run_id, &outcomes,
                )?;
                discovery::get_discovery_run(&conn, run_id)?
            };
            state.pause_request_id = None;
            state.phase = ControlPhase::CancelRequested;
            control.changed.notify_all();
            emit_after_commit(
                sink.as_ref(),
                DiscoveryEvent::Done(done_event(sequence, &run)),
            );
            return Ok(());
        }

        // A recovered/drained paused run intentionally has no in-process
        // control. It is still cancellable directly from its persisted state.
        let (run, sequence) = {
            let conn = lock(db, "db")?;
            discovery::assert_owner(&conn, self.epoch)?;
            #[cfg(test)]
            tests::after_epoch_preflight();
            let before = discovery::get_discovery_run(&conn, run_id)?;
            if before.status != RunStatus::Paused {
                return Err(other(format!(
                    "discovery run {run_id} has no active coordinator and is {}",
                    before.status.as_str()
                )));
            }
            let sequence = last_event_sequence(before.progress_json.as_deref())
                .checked_add(1)
                .ok_or_else(|| other("discovery event sequence overflow"))?;
            discovery::cancel_discovery_run_with_outcomes(&conn, self.epoch, run_id, &own)?;
            (discovery::get_discovery_run(&conn, run_id)?, sequence)
        };
        emit_after_commit(
            sink.as_ref(),
            DiscoveryEvent::Done(done_event(sequence, &run)),
        );
        Ok(())
    }

    pub fn progress(&self, db: &SharedDb, run_id: i64) -> AppResult<DiscoveryProgressSnapshot> {
        let conn = lock(db, "db")?;
        self.progress_on(&conn, run_id)
    }

    /// `progress` on a connection the caller already holds, so it can be
    /// read in the same critical section as other state (P03b: the state
    /// version a snapshot is labelled with).
    pub fn progress_on(
        &self,
        conn: &rusqlite::Connection,
        run_id: i64,
    ) -> AppResult<DiscoveryProgressSnapshot> {
        let run = discovery::get_discovery_run(conn, run_id)?;
        let jobs = discovery::list_discovery_jobs(conn, run_id)?;
        progress_snapshot(&run, &jobs)
    }

    pub fn active_progress(&self, db: &SharedDb) -> AppResult<Option<DiscoveryProgressSnapshot>> {
        let conn = lock(db, "db")?;
        self.active_progress_on(&conn)
    }

    /// `active_progress` on a connection the caller already holds.
    pub fn active_progress_on(
        &self,
        conn: &rusqlite::Connection,
    ) -> AppResult<Option<DiscoveryProgressSnapshot>> {
        let Some(run) = discovery::active_discovery_run(conn)? else {
            return Ok(None);
        };
        let jobs = discovery::list_discovery_jobs(conn, run.id)?;
        progress_snapshot(&run, &jobs).map(Some)
    }

    fn insert_control(&self, run_id: i64, control: Arc<RunControl>) -> AppResult<()> {
        use std::collections::hash_map::Entry;

        let mut controls = lock(&self.controls, "discovery controls")?;
        match controls.entry(run_id) {
            Entry::Vacant(entry) => {
                entry.insert(control);
                Ok(())
            }
            Entry::Occupied(_) => Err(other(format!(
                "discovery run {run_id} already has an active coordinator"
            ))),
        }
    }

    fn control(&self, run_id: i64) -> AppResult<Option<Arc<RunControl>>> {
        Ok(lock(&self.controls, "discovery controls")?
            .get(&run_id)
            .cloned())
    }

    /// The runs whose coordinator is alive in this process right now. P04a:
    /// a host that is shutting down pauses each of these and waits for the
    /// list to empty before it releases the workspace, so the last
    /// checkpoint is committed by this epoch and not repaired by the next.
    pub fn active_coordinator_run_ids(&self) -> AppResult<Vec<i64>> {
        let mut ids: Vec<i64> = lock(&self.controls, "discovery controls")?
            .keys()
            .copied()
            .collect();
        ids.sort_unstable();
        Ok(ids)
    }

    fn remove_control(&self, run_id: i64, expected: &Arc<RunControl>) {
        if let Ok(mut controls) = self.controls.lock() {
            if controls
                .get(&run_id)
                .is_some_and(|current| Arc::ptr_eq(current, expected))
            {
                controls.remove(&run_id);
            }
        }
    }

    fn spawn_coordinator(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
        control: Arc<RunControl>,
        prepared: PreparedRun,
    ) -> std::io::Result<()> {
        let runner = self.clone();
        thread::Builder::new()
            .name(format!("discovery-coordinator-{run_id}"))
            .spawn(move || {
                let ended = catch_unwind(AssertUnwindSafe(|| {
                    runner.coordinator_loop(
                        db.clone(),
                        sink.clone(),
                        run_id,
                        control.clone(),
                        prepared,
                    );
                }));
                if let Err(payload) = ended {
                    let message = format!(
                        "discovery coordinator panic: {}",
                        panic_payload_message(payload.as_ref())
                    );
                    // The sink may be what panics, and this tells it about the failure.
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        fail_run_after_panic(&db, sink.as_ref(), run_id, &control, &message);
                    }));
                }
                runner.remove_control(run_id, &control);
            })?;
        Ok(())
    }

    fn coordinator_loop(
        &self,
        db: SharedDb,
        sink: Arc<dyn DiscoveryEventSink>,
        run_id: i64,
        control: Arc<RunControl>,
        prepared: PreparedRun,
    ) {
        let concurrency = prepared.config.concurrency.resolved.max(1) as usize;
        let (work_tx, result_rx, workers) =
            match spawn_worker_pool(run_id, concurrency, self.executor.clone()) {
                Ok(pool) => pool,
                Err(error) => {
                    if let Ok(mut state) = control.state.lock() {
                        fail_run_after_commit(
                            &db,
                            sink.as_ref(),
                            run_id,
                            &mut state,
                            &control.changed,
                            &format!("failed to spawn discovery worker pool: {error}"),
                        );
                    }
                    return;
                }
            };

        let mut next = 0usize;
        let mut in_flight = 0i64;
        let mut completed = prepared.completed_candidates;
        let total = prepared.total_candidates;
        let mut stop = false;

        while !stop {
            // Claim and dispatch only while the control is exactly Running.
            // Pause/cancel commands acquire the same control lock first, so a
            // request and the next claim have a single, deterministic winner.
            {
                let mut state = match control.state.lock() {
                    Ok(state) => state,
                    Err(_) => break,
                };
                if state.phase == ControlPhase::Running {
                    while in_flight < concurrency as i64 && next < prepared.candidates.len() {
                        if state.phase != ControlPhase::Running {
                            break;
                        }
                        let scheduled = prepared.candidates[next].clone();
                        let claimed = match lock(&db, "db").and_then(|conn| {
                            self.check_candidate_registration(
                                &conn,
                                run_id,
                                scheduled.candidate.index,
                            )?;
                            discovery::claim_candidate_jobs_with_attempt(
                                &conn,
                                state.epoch,
                                run_id,
                                scheduled.candidate.index,
                            )
                        }) {
                            Ok(claimed) => claimed,
                            Err(error) => {
                                fail_run_after_commit(
                                    &db,
                                    sink.as_ref(),
                                    run_id,
                                    &mut state,
                                    &control.changed,
                                    &format!(
                                        "failed to claim candidate {}: {error}",
                                        scheduled.candidate.index
                                    ),
                                );
                                stop = true;
                                break;
                            }
                        };
                        let work = CandidateWork {
                            claimed,
                            candidate: scheduled.candidate,
                            strategy_id: scheduled.strategy_id,
                            config: prepared.config.clone(),
                            dataset: prepared.dataset.clone(),
                            candles: prepared.candles.clone(),
                            tested_combinations: prepared.tested_combinations,
                        };
                        if work_tx.send(work).is_err() {
                            fail_run_after_commit(
                                &db,
                                sink.as_ref(),
                                run_id,
                                &mut state,
                                &control.changed,
                                "discovery worker queue closed before dispatch",
                            );
                            stop = true;
                            break;
                        }
                        next += 1;
                        in_flight += 1;
                    }
                }

                if !stop && in_flight == 0 {
                    if matches!(
                        state.phase,
                        ControlPhase::CancelRequested
                            | ControlPhase::Failed
                            | ControlPhase::Completed
                            | ControlPhase::Paused
                    ) {
                        stop = true;
                    } else if next == prepared.candidates.len() {
                        // Completion wins over a simultaneous pause request:
                        // a paused run with no queued work could never make
                        // progress when resumed.
                        match complete_run_after_commit(
                            &db,
                            sink.as_ref(),
                            run_id,
                            &mut state,
                            &control.changed,
                        ) {
                            Ok(()) => {}
                            Err(error) => fail_run_after_commit(
                                &db,
                                sink.as_ref(),
                                run_id,
                                &mut state,
                                &control.changed,
                                &format!("failed to complete discovery run: {error}"),
                            ),
                        }
                        stop = true;
                    } else if state.phase == ControlPhase::PauseRequested {
                        match pause_run_after_drain(
                            &db,
                            sink.as_ref(),
                            run_id,
                            &mut state,
                            &control.changed,
                            &prepared,
                            completed,
                        ) {
                            Ok(()) => {}
                            Err(error) => fail_run_after_commit(
                                &db,
                                sink.as_ref(),
                                run_id,
                                &mut state,
                                &control.changed,
                                &format!("failed to pause discovery run: {error}"),
                            ),
                        }
                        stop = true;
                    }
                }
            }

            if stop {
                break;
            }

            let outcome = match result_rx.recv() {
                Ok(outcome) => outcome,
                Err(_) => {
                    if let Ok(mut state) = control.state.lock() {
                        if matches!(
                            state.phase,
                            ControlPhase::Running | ControlPhase::PauseRequested
                        ) {
                            fail_run_after_commit(
                                &db,
                                sink.as_ref(),
                                run_id,
                                &mut state,
                                &control.changed,
                                "discovery worker pool closed with candidates in flight",
                            );
                        }
                    }
                    break;
                }
            };
            in_flight = in_flight.saturating_sub(1);

            let mut state = match control.state.lock() {
                Ok(state) => state,
                Err(_) => break,
            };
            if matches!(
                state.phase,
                ControlPhase::CancelRequested
                    | ControlPhase::Failed
                    | ControlPhase::Completed
                    | ControlPhase::Paused
            ) {
                // Late result after cancel/fail: intentionally discard it.
                continue;
            }

            let output = match outcome.result {
                Ok(output) => output,
                Err(error) => {
                    fail_run_after_commit(
                        &db,
                        sink.as_ref(),
                        run_id,
                        &mut state,
                        &control.changed,
                        &format!(
                            "candidate {} execution failed: {error}",
                            outcome.work.candidate.index
                        ),
                    );
                    stop = true;
                    continue;
                }
            };

            let result_sequence = match state.reserve_sequences(2) {
                Ok(sequence) => sequence,
                Err(error) => {
                    fail_run_after_commit(
                        &db,
                        sink.as_ref(),
                        run_id,
                        &mut state,
                        &control.changed,
                        &error.to_string(),
                    );
                    stop = true;
                    continue;
                }
            };
            let progress_sequence = result_sequence + 1;
            let completed_after = completed + 1;
            let progress_json = match stored_progress_json(
                prepared.enumeration,
                total,
                completed_after,
                progress_sequence,
            ) {
                Ok(progress) => progress,
                Err(error) => {
                    fail_run_after_commit(
                        &db,
                        sink.as_ref(),
                        run_id,
                        &mut state,
                        &control.changed,
                        &error.to_string(),
                    );
                    stop = true;
                    continue;
                }
            };

            let record_id = {
                let mut conn = match lock(&db, "db") {
                    Ok(conn) => conn,
                    Err(error) => {
                        fail_run_after_commit(
                            &db,
                            sink.as_ref(),
                            run_id,
                            &mut state,
                            &control.changed,
                            &error.to_string(),
                        );
                        stop = true;
                        continue;
                    }
                };
                let assessment = CandidateAssessment {
                    run_id,
                    candidate_index: outcome.work.candidate.index,
                    train_summary: &output.train_summary,
                    train_trades: &output.train_trades,
                    validation_summary: &output.validation_summary,
                    validation_trades: &output.validation_trades,
                    record: &output.record,
                    progress_json: Some(&progress_json),
                    epoch: state.epoch,
                };
                // P05: the complete result goes to the immutable store FIRST
                // (staged, hashed, renamed); the reference is committed with
                // the projection. A result that cannot be kept immutably is
                // not committed at all.
                let artifact = match self.artifact_store.as_deref() {
                    Some(store) => {
                        match store_candidate_artifact(store, run_id, &outcome.work, &output) {
                            Ok(reference) => Some(reference),
                            Err(error) => {
                                drop(conn);
                                fail_run_after_commit(
                                    &db,
                                    sink.as_ref(),
                                    run_id,
                                    &mut state,
                                    &control.changed,
                                    &format!(
                                        "candidate {} result artifact could not be stored: {error}",
                                        outcome.work.candidate.index
                                    ),
                                );
                                stop = true;
                                continue;
                            }
                        }
                    }
                    None => None,
                };
                match discovery::commit_candidate_assessment_with_artifact(
                    &mut conn,
                    &assessment,
                    artifact.as_ref(),
                ) {
                    Ok(record_id) => record_id,
                    Err(error) => {
                        drop(conn);
                        fail_run_after_commit(
                            &db,
                            sink.as_ref(),
                            run_id,
                            &mut state,
                            &control.changed,
                            &format!(
                                "candidate {} commit failed: {error}",
                                outcome.work.candidate.index
                            ),
                        );
                        stop = true;
                        continue;
                    }
                }
            };
            completed = completed_after;

            // The control lock stays held across commit + emission. Therefore
            // cancel either commits before this candidate (and this branch is
            // skipped) or after both success events; it can never interleave
            // between the checkpoint and its digest.
            let best_strategy_id = lock(&db, "db")
                .and_then(|conn| discovery::select_best_strategy(&conn, run_id))
                .unwrap_or(None);
            let candidate_digest = digest(&outcome.work);
            emit_after_commit(
                sink.as_ref(),
                DiscoveryEvent::Result(DiscoveryResultEvent {
                    event_version: DISCOVERY_EVENT_VERSION,
                    sequence: result_sequence,
                    run_id,
                    candidate_index: outcome.work.candidate.index,
                    job_ids: candidate_digest.job_ids,
                    strategy_id: outcome.work.strategy_id,
                    strategy_hash: outcome.work.candidate.strategy_hash.clone(),
                    dataset_id: outcome.work.dataset.id,
                    validation_record_id: record_id,
                    gate_passed: output.digest.gate_passed,
                    score: output.digest.score,
                }),
            );
            emit_after_commit(
                sink.as_ref(),
                DiscoveryEvent::Progress(DiscoveryProgressEvent {
                    event_version: DISCOVERY_EVENT_VERSION,
                    sequence: progress_sequence,
                    run_id,
                    status: RunStatus::Running,
                    counts: DiscoveryProgressCounts {
                        total_candidates: total,
                        queued_candidates: (total - completed - in_flight).max(0),
                        running_candidates: in_flight,
                        completed_candidates: completed,
                        failed_candidates: 0,
                        skipped_candidates: 0,
                    },
                    candidate: Some(candidate_digest),
                    best_strategy_id,
                }),
            );
        }

        drop(work_tx);
        for worker in workers {
            let _ = worker.join();
        }
    }
}

fn logical_cores() -> usize {
    thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1)
}

struct VerifiedDataset {
    id: i64,
    interval: String,
    content_hash: String,
    /// Verified candle count: the `totalBars` every split is derived from.
    candle_count: usize,
}

fn load_verified_dataset(
    conn: &rusqlite::Connection,
    config: &ResolvedDiscoveryConfig,
) -> AppResult<(VerifiedDataset, Vec<CoreCandle>)> {
    let dataset = repositories::get_dataset_by_id(conn, config.dataset.id)?;
    if dataset.dataset_hash != config.dataset.content_hash {
        return Err(other(format!(
            "dataset {} content hash does not match discovery config",
            config.dataset.id
        )));
    }
    // INTERVAL-CONTRACT-001: before a run exists, instead of failing its first
    // candidate. Only a dataset from before the import checks can get here.
    bars_per_year(&dataset.interval)
        .map_err(|error| other(format!("dataset {}: {error}", config.dataset.id)))?;
    let candles = repositories::get_candles(
        conn,
        config.dataset.id,
        dataset.start_time,
        dataset.end_time,
    )?;
    let normalized = crate::identity::verify_dataset_identity(&dataset, &candles)?;
    // DATA-QUALITY-001 mount point 4 — fail closed on data that was stored
    // BEFORE this contract existed. Deliberately placed AFTER the identity
    // check so a tampered payload still reports the identity mismatch first and
    // the two failure classes stay distinguishable. Invalid stored candles are
    // never repaired, dropped, or re-hashed here; the user re-imports.
    market_data::ensure_admissible(normalized.iter().map(repositories::db_candle_fields))
        .map_err(|error| other(error.0))?;
    if normalized.len() as i64 != dataset.candle_count {
        return Err(other(format!(
            "dataset {} candle count changed before discovery start",
            config.dataset.id
        )));
    }
    let core: Vec<CoreCandle> = normalized
        .into_iter()
        .map(|candle| CoreCandle {
            timestamp: candle.timestamp,
            open: candle.open,
            high: candle.high,
            low: candle.low,
            close: candle.close,
            volume: candle.volume,
        })
        .collect();
    Ok((
        VerifiedDataset {
            id: config.dataset.id,
            interval: dataset.interval,
            content_hash: dataset.dataset_hash,
            candle_count: core.len(),
        },
        core,
    ))
}

fn discovery_run_name(dataset_id: i64, content_hash: &str) -> AppResult<String> {
    let digest = content_hash
        .strip_prefix("dataset-content-v2:")
        .ok_or_else(|| other("dataset content hash is not dataset-content-v2"))?;
    let prefix = digest
        .get(..12)
        .ok_or_else(|| other("dataset content hash digest is truncated"))?;
    Ok(format!("discovery-{dataset_id}-{prefix}"))
}

fn resume_candidates(
    plan: &CandidatePlan,
    jobs: &[DiscoveryJobRow],
    strategies: &[StrategyDef],
    dataset_id: i64,
) -> AppResult<(Vec<ScheduledCandidate>, i64)> {
    let by_strategy_id: HashMap<i64, &StrategyDef> = strategies
        .iter()
        .filter_map(|strategy| strategy.id.map(|id| (id, strategy)))
        .collect();
    let mut by_candidate: BTreeMap<i64, Vec<&DiscoveryJobRow>> = BTreeMap::new();
    for job in jobs {
        by_candidate
            .entry(job.candidate_index)
            .or_default()
            .push(job);
    }
    if by_candidate.len() != plan.candidates.len() {
        return Err(other(
            "persisted job count does not match the re-enumerated candidate plan",
        ));
    }

    let mut scheduled = Vec::new();
    let mut completed = 0i64;
    for candidate in &plan.candidates {
        let pair = by_candidate.get(&candidate.index).ok_or_else(|| {
            other(format!(
                "candidate {} has no persisted jobs",
                candidate.index
            ))
        })?;
        if pair.len() != 2
            || !pair.iter().any(|job| job.segment == Segment::Train)
            || !pair.iter().any(|job| job.segment == Segment::Validation)
        {
            return Err(other(format!(
                "candidate {} does not have one Train/Validation pair",
                candidate.index
            )));
        }
        let strategy_id = pair[0].strategy_id;
        if pair
            .iter()
            .any(|job| job.strategy_id != strategy_id || job.dataset_id != dataset_id)
        {
            return Err(other(format!(
                "candidate {} persisted job identity is inconsistent",
                candidate.index
            )));
        }
        let strategy = by_strategy_id.get(&strategy_id).ok_or_else(|| {
            other(format!(
                "candidate {} strategy {} no longer exists",
                candidate.index, strategy_id
            ))
        })?;
        if strategy.strategy_hash != candidate.strategy_hash {
            return Err(other(format!(
                "candidate {} strategy hash changed before resume",
                candidate.index
            )));
        }
        if pair.iter().all(|job| job.status == JobStatus::Done) {
            completed += 1;
        } else if pair.iter().all(|job| job.status == JobStatus::Queued) {
            scheduled.push(ScheduledCandidate {
                candidate: candidate.clone(),
                strategy_id,
            });
        } else {
            return Err(other(format!(
                "candidate {} has a non-resumable persisted job state",
                candidate.index
            )));
        }
    }
    Ok((scheduled, completed))
}

fn stored_progress_json(
    enumeration: EnumerationCounts,
    total_candidates: i64,
    completed_candidates: i64,
    last_event_sequence: u64,
) -> AppResult<String> {
    Ok(serde_json::to_string(&json!({
        "version": DISCOVERY_PROGRESS_VERSION,
        "enumeration": enumeration,
        "totalCandidates": total_candidates,
        "completedCandidates": completed_candidates,
        "lastEventSequence": last_event_sequence,
    }))?)
}

fn last_event_sequence(progress_json: Option<&str>) -> u64 {
    progress_json
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| {
            (value.get("version").and_then(Value::as_str) == Some(DISCOVERY_PROGRESS_VERSION))
                .then(|| value.get("lastEventSequence").and_then(Value::as_u64))
                .flatten()
        })
        .unwrap_or(0)
}

fn progress_snapshot(
    run: &DiscoveryRunRow,
    jobs: &[DiscoveryJobRow],
) -> AppResult<DiscoveryProgressSnapshot> {
    let mut groups: BTreeMap<i64, Vec<&DiscoveryJobRow>> = BTreeMap::new();
    for job in jobs {
        groups.entry(job.candidate_index).or_default().push(job);
    }
    let mut counts = DiscoveryProgressCounts {
        total_candidates: groups.len() as i64,
        ..DiscoveryProgressCounts::default()
    };
    let mut current = Vec::new();
    for (candidate_index, pair) in groups {
        if pair.len() != 2
            || !pair.iter().any(|job| job.segment == Segment::Train)
            || !pair.iter().any(|job| job.segment == Segment::Validation)
        {
            return Err(other(format!(
                "candidate {candidate_index} does not have one Train/Validation pair"
            )));
        }
        let status = pair[0].status;
        if pair.iter().any(|job| job.status != status) {
            return Err(other(format!(
                "candidate {candidate_index} has split job states"
            )));
        }
        match status {
            JobStatus::Queued => counts.queued_candidates += 1,
            JobStatus::Running => {
                counts.running_candidates += 1;
                current.push(candidate_index);
            }
            JobStatus::Done => counts.completed_candidates += 1,
            JobStatus::Failed => counts.failed_candidates += 1,
            JobStatus::Skipped => counts.skipped_candidates += 1,
        }
    }
    Ok(DiscoveryProgressSnapshot {
        version: DISCOVERY_PROGRESS_VERSION,
        run_id: run.id,
        name: run.name.clone(),
        status: run.status,
        counts,
        current_candidate_indexes: current,
        best_strategy_id: run.best_strategy_id,
        error_message: run.error_message.clone(),
        last_event_sequence: last_event_sequence(run.progress_json.as_deref()),
    })
}

/// Preserve the fresh strategy projection used by the runner write boundary.
fn candidate_strategy_def(candidate: &EnumeratedCandidate) -> AppResult<StrategyDef> {
    let definition_json = serde_json::to_string(&candidate.strategy)?;
    let dsl = candidate
        .strategy
        .get("dsl")
        .filter(|_| candidate.strategy.get("mode").and_then(Value::as_str) == Some("dsl"));
    let dsl_name = dsl.and_then(|dsl| dsl.get("name")).and_then(Value::as_str);
    Ok(StrategyDef {
        id: None,
        name: dsl_name.map(str::to_string).unwrap_or_else(|| {
            format!(
                "Discovery {} #{:04}",
                candidate.base_id,
                candidate.index + 1
            )
        }),
        kind: if dsl.is_some() { "dsl" } else { "params" }.into(),
        dsl_json: dsl.map(serde_json::to_string).transpose()?,
        original_definition_json: definition_json,
        param_schema_json: dsl
            .and_then(|dsl| dsl.get("params"))
            .map(serde_json::to_string)
            .transpose()?,
        source: if dsl.is_some() {
            "traditional"
        } else {
            "sweep"
        }
        .into(),
        ai_prompt_hash: None,
        strategy_hash: candidate.strategy_hash.clone(),
        lifecycle: "candidate".into(),
        parent_strategy_id: None,
    })
}

/// P05: the run's research lineage — one frozen hypothesis per base
/// strategy (the mechanism its candidates vary) and one attempt per
/// candidate with the exact inputs and engine.
fn run_lineage(
    config: &ResolvedDiscoveryConfig,
    raw_config: &Value,
    run_id: i64,
    dataset: &VerifiedDataset,
    scheduled: &[ScheduledCandidate],
    epoch: Option<i64>,
) -> AppResult<Vec<(HypothesisDraft, AttemptDraft)>> {
    let config_hash = sha256_hex(&canonical_json(raw_config)?);
    let engine = execution::engine_fingerprint(config);
    let mut lineage = Vec::with_capacity(scheduled.len());
    for entry in scheduled {
        let candidate = &entry.candidate;
        let base = config
            .bases
            .iter()
            .find(|base| base.id == candidate.base_id)
            .ok_or_else(|| {
                other(format!(
                    "candidate {} names unknown base {}",
                    candidate.index, candidate.base_id
                ))
            })?;
        let axes: Vec<Value> = base
            .axes
            .iter()
            .map(|axis| serde_json::to_value(axis.key).unwrap_or(Value::Null))
            .collect();
        let axis_names: Vec<String> = axes
            .iter()
            .filter_map(|a| a.as_str().map(str::to_string))
            .collect();
        let signal = |key: &str| {
            base.strategy
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string()
        };
        let dsl = base
            .strategy
            .get("dsl")
            .filter(|_| base.strategy.get("mode").and_then(Value::as_str) == Some("dsl"));
        let mechanism = match dsl {
            Some(dsl) => format!(
                "{} base {}: fixed executable DSL \"{}\"; entry/exit expression trees are frozen before queue admission",
                base.preset_version,
                base.id,
                dsl.get("name").and_then(Value::as_str).unwrap_or("unnamed")
            ),
            None => format!(
                "preset {} base {}: entry on {}, exit on {}; the parameter sweep asks whether the mechanism survives neighbouring {}",
                base.preset_version,
                base.id,
                signal("entrySig"),
                signal("exitSig"),
                if axis_names.is_empty() { "parameters (none varied)".to_string() } else { axis_names.join(", ") },
            ),
        };
        let hypothesis = HypothesisDraft {
            source: "discovery".into(),
            mechanism,
            applicability: json!({
                "datasetId": dataset.id,
                "datasetHash": dataset.content_hash,
                "interval": dataset.interval,
                "split": config.contracts.split,
                "embargo": config.contracts.embargo,
                "axes": axes,
            }),
            failure_modes: if dsl.is_some() {
                "Authored DSL candidate: fails if the frozen expression has no trades, loses after costs, or does not pass the existing validation gates. AI rationale/failure-mode generation remains P15.".into()
            } else {
                "Not stated: a mechanical parameter sweep of a preset strategy. Treated as unexplained until a hypothesis with stated failure modes replaces it (P15).".into()
            },
            strategy_hash: format!(
                "strategy-doc-v1:{}",
                sha256_hex(&canonical_json(dsl.unwrap_or(&base.strategy))?)
            ),
            strategy_id: None,
            parent_strategy_id: None,
            variation_kind: Some(if dsl.is_some() {
                "dsl-fixed".to_string()
            } else if axis_names.is_empty() {
                "param-sweep:none".to_string()
            } else {
                format!("param-sweep:{}", axis_names.join(","))
            }),
        };
        let attempt = AttemptDraft {
            attempt_key: history::candidate_attempt_key(run_id, candidate.index),
            hypothesis_id: 0,
            strategy_id: entry.strategy_id,
            dataset_id: dataset.id,
            discovery_run_id: Some(run_id),
            candidate_index: Some(candidate.index),
            input_fingerprint: json!({
                "envelopeVersion": config.envelope_version,
                "configHash": config_hash,
                "rootSeed": config.root_seed,
                "datasetId": dataset.id,
                "datasetHash": dataset.content_hash,
                "interval": dataset.interval,
                "strategyId": entry.strategy_id,
                "strategyHash": candidate.strategy_hash,
                "baseId": candidate.base_id,
                "candidateIndex": candidate.index,
                "appliedAxes": candidate.applied_axes,
                "seeds": candidate.seeds,
            }),
            engine_fingerprint: engine.clone(),
            epoch,
        };
        lineage.push((hypothesis, attempt));
    }
    Ok(lineage)
}

fn trial_hash(value: &Value) -> AppResult<String> {
    Ok(sha256_hex(&canonical_json(value)?))
}

/// Test-only access to original candidate projection; no run admission/execution.
#[cfg(test)]
pub(crate) fn source_row_strategies_for_test(
    config: &ResolvedDiscoveryConfig,
) -> AppResult<Vec<StrategyDef>> {
    enumerate_candidates(config)
        .map_err(|error| other(error.to_string()))?
        .candidates
        .iter()
        .map(candidate_strategy_def)
        .collect()
}

/// Test-only bridge through the original lineage writer, without executing or
/// registering a trial. The metadata here is controlled fixture input only.
#[cfg(test)]
pub(crate) fn source_row_lineage_for_test(
    config: &ResolvedDiscoveryConfig,
    raw_config: &Value,
    run_id: i64,
    strategy_ids: &[i64],
    interval: &str,
) -> AppResult<history::RunLineage> {
    let plan = enumerate_candidates(config).map_err(|error| other(error.to_string()))?;
    if plan.candidates.len() != strategy_ids.len() || strategy_ids.iter().any(|id| *id <= 0) {
        return Err(other("invalid source-row test strategy IDs"));
    }
    let scheduled = plan
        .candidates
        .into_iter()
        .zip(strategy_ids)
        .map(|(candidate, id)| ScheduledCandidate {
            candidate,
            strategy_id: *id,
        })
        .collect::<Vec<_>>();
    let dataset = VerifiedDataset {
        id: config.dataset.id,
        interval: interval.to_owned(),
        content_hash: config.dataset.content_hash.clone(),
        candle_count: 0,
    };
    run_lineage(config, raw_config, run_id, &dataset, &scheduled, None)
}

/// `(strategyHash, splitHash)` for every candidate of a frozen config, keyed
/// by candidate index. New registrations and legacy backfill both derive the
/// split identity here from the config and verified bar count, so one
/// contract serves both (trial-ledger-v1 §20).
pub(crate) fn candidate_split_hashes(
    config: &ResolvedDiscoveryConfig,
    candle_count: usize,
) -> AppResult<BTreeMap<i64, (String, String)>> {
    let plan = enumerate_candidates(config).map_err(|error| other(error.to_string()))?;
    plan.candidates
        .iter()
        .map(|candidate| {
            let identity = execution::trial_split_identity(config, candidate, candle_count);
            let split = split_hash_for(&identity).map_err(|error| other(error.to_string()))?;
            Ok((candidate.index, (candidate.strategy_hash.clone(), split)))
        })
        .collect()
}

/// Registry commit first, then the caller stores these IDs and the observed
/// head in the same workspace transaction as its queued jobs.
fn register_lineage(
    ledger: &TrialLedger,
    conn: &rusqlite::Connection,
    workspace_id: &str,
    request_id: &str,
    config: &ResolvedDiscoveryConfig,
    dataset: &VerifiedDataset,
    lineage: &history::RunLineage,
) -> AppResult<(Vec<String>, crate::research::trial_ledger::LedgerBinding)> {
    let snapshot = unique_snapshot(conn, dataset.id, &dataset.content_hash)?;
    let registered = register_lineage_with(
        ledger,
        conn,
        workspace_id,
        request_id,
        config,
        dataset,
        lineage,
        snapshot,
    )?;
    Ok((registered.event_ids, registered.head))
}

/// What a registration returns to a campaign-bound start: the batch and the
/// admission count read in its registry transaction (trial-ledger-v1 §6.4).
struct LineageRegistration {
    event_ids: Vec<String>,
    head: crate::research::trial_ledger::LedgerBinding,
    batch_id: String,
    admission: crate::research::trial_ledger::Admission,
}

/// `register_lineage` with the family chosen by the caller: a campaign run
/// passes its declared, verified snapshot instead of guessing a unique one,
/// so a dataset with several snapshots still has a known family (P12d-2c).
#[allow(clippy::too_many_arguments)]
fn register_lineage_with(
    ledger: &TrialLedger,
    conn: &rusqlite::Connection,
    workspace_id: &str,
    request_id: &str,
    config: &ResolvedDiscoveryConfig,
    dataset: &VerifiedDataset,
    lineage: &history::RunLineage,
    snapshot: Option<(String, String)>,
) -> AppResult<LineageRegistration> {
    trial_ledger_workspace::require_current(ledger, conn)?;
    let splits = candidate_split_hashes(config, dataset.candle_count)?;
    let events = lineage
        .iter()
        .map(|(hypothesis, attempt)| {
            let index = attempt
                .candidate_index
                .ok_or_else(|| other("candidate index missing"))?;
            let seeds = attempt
                .input_fingerprint
                .get("seeds")
                .ok_or_else(|| other("candidate seeds missing"))?;
            let strategy_hash = attempt
                .input_fingerprint
                .get("strategyHash")
                .and_then(Value::as_str)
                .ok_or_else(|| other("strategy hash missing"))?;
            let split_hash = match splits.get(&index) {
                Some((frozen, split)) if frozen == strategy_hash => split,
                _ => {
                    return Err(other(format!(
                        "candidate {index} does not match the frozen config's enumeration"
                    )))
                }
            };
            Ok(TrialEventInput {
                kind: TrialKind::Variant,
                origin: TrialOrigin::Request {
                    request_id: request_id.into(),
                    candidate_index: index as u64,
                },
                hypothesis_hash: Some(hypothesis.hash()?),
                strategy_hash: Some(strategy_hash.into()),
                dataset_hash: Some(dataset.content_hash.clone()),
                snapshot_id: snapshot.as_ref().map(|(_, id)| id.clone()),
                split_hash: Some(split_hash.clone()),
                seeds_hash: Some(trial_hash(seeds)?),
                engine_fingerprint_hash: Some(trial_hash(&attempt.engine_fingerprint)?),
                benchmark_id: None,
                benchmark_params_hash: None,
                reproduction_of: None,
                benchmark_evidence: None,
            })
        })
        .collect::<AppResult<Vec<_>>>()?;
    let registered = ledger
        .register_batch(&TrialBatchInput {
            workspace_id: workspace_id.into(),
            instrument_id: snapshot.map(|(instrument, _)| instrument),
            tests_per_trial: trial_ledger_workspace::DISCOVERY_TESTS_PER_TRIAL,
            events,
        })
        .map_err(|error| other(error.to_string()))?;
    let head = trial_ledger_workspace::require_current(ledger, conn)?;
    Ok(LineageRegistration {
        event_ids: registered.event_ids,
        head,
        batch_id: registered.batch_id,
        admission: registered.admission,
    })
}

/// P05: the complete, immutable result of one candidate as a
/// `candidate-result-v1` document, stored content-addressed.
fn store_candidate_artifact(
    store: &ArtifactStore,
    run_id: i64,
    work: &CandidateWork,
    output: &CandidateExecutionOutput,
) -> AppResult<ArtifactRef> {
    if work.config.walk_forward.is_some() != output.walk_forward.is_some() {
        return Err(other(
            "walk-forward evidence does not match the run declaration",
        ));
    }
    if let Some(evidence) = &output.walk_forward {
        let declared = work.config.walk_forward.expect("presence checked above");
        if evidence.candidate_index != work.candidate.index
            || evidence.strategy_id != work.strategy_id
            || evidence.strategy_hash != work.candidate.strategy_hash
            || evidence.dataset_id != work.dataset.id
            || evidence.dataset_hash != work.dataset.content_hash
            || evidence.version != WALK_FORWARD_EVIDENCE_VERSION
            || evidence.plan.contract_version != WALK_FORWARD_VERSION
            || evidence.plan.status != WalkForwardStatus::Eligible
            || evidence.plan.plan.minimum_train_bars != declared.minimum_train_bars
            || evidence.plan.plan.fold_validation_bars != declared.fold_validation_bars
            || evidence.plan.plan.fold_count != declared.fold_count
            || evidence.plan.folds.len() != declared.fold_count as usize
            || evidence.folds.len() != declared.fold_count as usize
            || !evidence
                .folds
                .iter()
                .zip(&evidence.plan.folds)
                .all(|(fold, planned)| fold.window == *planned)
        {
            return Err(other(
                "walk-forward evidence identity or fold count mismatch",
            ));
        }
    }
    let mut document = json!({
        "version": CANDIDATE_RESULT_VERSION,
        "attemptKey": history::candidate_attempt_key(run_id, work.candidate.index),
        "runId": run_id,
        "candidateIndex": work.candidate.index,
        "strategy": { "id": work.strategy_id, "hash": work.candidate.strategy_hash, "definition": work.candidate.strategy },
        "dataset": { "id": work.dataset.id, "hash": work.dataset.content_hash, "interval": work.dataset.interval },
        "train": { "summary": output.train_summary, "trades": output.train_trades },
        "validation": { "summary": output.validation_summary, "trades": output.validation_trades },
        "record": output.record,
        "digest": { "gatePassed": output.digest.gate_passed, "score": output.digest.score },
    });
    let version = if let Some(walk_forward) = &output.walk_forward {
        document["version"] = Value::String(CANDIDATE_RESULT_VERSION_V2.into());
        document["walkForward"] = serde_json::to_value(walk_forward)?;
        CANDIDATE_RESULT_VERSION_V2
    } else {
        CANDIDATE_RESULT_VERSION
    };
    store.put(version, &canonical_json(&document)?)
}

fn digest(work: &CandidateWork) -> DiscoveryCandidateDigest {
    DiscoveryCandidateDigest {
        candidate_index: work.candidate.index,
        strategy_id: work.strategy_id,
        dataset_id: work.dataset.id,
        job_ids: DiscoveryJobIds {
            train: work.claimed.train_job_id,
            validation: work.claimed.validation_job_id,
        },
    }
}

fn done_event(sequence: u64, run: &DiscoveryRunRow) -> DiscoveryDoneEvent {
    DiscoveryDoneEvent {
        event_version: DISCOVERY_EVENT_VERSION,
        sequence,
        run_id: run.id,
        status: run.status,
        best_strategy_id: run.best_strategy_id,
        error_message: run.error_message.clone(),
    }
}

fn pause_run_after_drain(
    db: &SharedDb,
    sink: &dyn DiscoveryEventSink,
    run_id: i64,
    state: &mut ControlState,
    changed: &Condvar,
    prepared: &PreparedRun,
    completed: i64,
) -> AppResult<()> {
    let sequence = state.reserve_sequences(1)?;
    let progress = stored_progress_json(
        prepared.enumeration,
        prepared.total_candidates,
        completed,
        sequence,
    )?;
    {
        let conn = lock(db, "db")?;
        discovery::assert_owner(&conn, state.epoch)?;
        // Persist the next sequence while the run is still running, then move
        // to paused. A crash between these commits can create a harmless
        // sequence gap, but can never repeat an emitted sequence.
        discovery::update_discovery_progress(
            &conn,
            state.epoch,
            run_id,
            RunStatus::Running,
            &progress,
        )?;
        let pause_request_id = state.pause_request_id.clone();
        let accepted: Vec<RequestOutcome<'_>> = pause_request_id
            .as_deref()
            .map(|request_id| vec![RequestOutcome::accepted(request_id, PAUSE_COMMAND, run_id)])
            .unwrap_or_default();
        discovery::transition_run_with_outcomes(
            &conn,
            state.epoch,
            run_id,
            RunStatus::Paused,
            &accepted,
        )?;
    }
    // Committed: only now is the pause request answered (H2).
    state.pause_request_id = None;
    state.phase = ControlPhase::Paused;
    changed.notify_all();
    emit_after_commit(
        sink,
        DiscoveryEvent::Progress(DiscoveryProgressEvent {
            event_version: DISCOVERY_EVENT_VERSION,
            sequence,
            run_id,
            status: RunStatus::Paused,
            counts: DiscoveryProgressCounts {
                total_candidates: prepared.total_candidates,
                queued_candidates: prepared.total_candidates - completed,
                completed_candidates: completed,
                ..DiscoveryProgressCounts::default()
            },
            candidate: None,
            best_strategy_id: None,
        }),
    );
    Ok(())
}

fn complete_run_after_commit(
    db: &SharedDb,
    sink: &dyn DiscoveryEventSink,
    run_id: i64,
    state: &mut ControlState,
    changed: &Condvar,
) -> AppResult<()> {
    let sequence = state.reserve_sequences(1)?;
    // A pause still draining when the last candidate completes is answered
    // "paused" — `pause` treats Completed as success — so its acceptance is
    // recorded with the completion.
    let pause_request_id = state.pause_request_id.clone();
    let accepted: Vec<RequestOutcome<'_>> = pause_request_id
        .as_deref()
        .map(|request_id| vec![RequestOutcome::accepted(request_id, PAUSE_COMMAND, run_id)])
        .unwrap_or_default();
    let run = {
        let mut conn = lock(db, "db")?;
        discovery::assert_owner(&conn, state.epoch)?;
        discovery::complete_discovery_run_with_outcomes(&mut conn, state.epoch, run_id, &accepted)?;
        discovery::get_discovery_run(&conn, run_id)?
    };
    // Committed: only now is the pause request answered (H2).
    state.pause_request_id = None;
    state.phase = ControlPhase::Completed;
    changed.notify_all();
    emit_after_commit(sink, DiscoveryEvent::Done(done_event(sequence, &run)));
    Ok(())
}

fn fail_run_after_commit(
    db: &SharedDb,
    sink: &dyn DiscoveryEventSink,
    run_id: i64,
    state: &mut ControlState,
    changed: &Condvar,
    message: &str,
) {
    if !matches!(
        state.phase,
        ControlPhase::Running | ControlPhase::PauseRequested
    ) {
        return;
    }
    // A pause still draining is answered with the failure; record that
    // answer in the failure's own transaction.
    let pause_request_id = state.pause_request_id.clone();
    let failed_pause_message = pause_failed_message(run_id);
    let rejected: Vec<RequestOutcome<'_>> = pause_request_id
        .as_deref()
        .map(|request_id| {
            vec![RequestOutcome::rejected(
                request_id,
                PAUSE_COMMAND,
                &failed_pause_message,
            )]
        })
        .unwrap_or_default();
    let committed = (|| -> AppResult<DiscoveryRunRow> {
        let conn = lock(db, "db")?;
        discovery::assert_owner(&conn, state.epoch)?;
        discovery::fail_discovery_run_with_outcomes(
            &conn,
            state.epoch,
            run_id,
            message,
            &rejected,
        )?;
        discovery::get_discovery_run(&conn, run_id)
    })();
    match committed {
        Ok(run) => {
            // Committed: only now is the pause request answered (H2).
            state.pause_request_id = None;
            if let Ok(sequence) = state.reserve_sequences(1) {
                state.phase = ControlPhase::Failed;
                changed.notify_all();
                emit_after_commit(sink, DiscoveryEvent::Done(done_event(sequence, &run)));
            } else {
                state.phase = ControlPhase::Failed;
                changed.notify_all();
            }
        }
        Err(error) => {
            state.phase = ControlPhase::Failed;
            changed.notify_all();
            eprintln!("failed to persist discovery run failure: {error}");
        }
    }
}

/// A panic poisons the locks that the coordinator held at that moment. What
/// they guard is still sound: the control state changes only after a commit,
/// and an open transaction was rolled back while unwinding. If one is open all
/// the same, the database stays locked until the next start repairs the run.
fn fail_run_after_panic(
    db: &SharedDb,
    sink: &dyn DiscoveryEventSink,
    run_id: i64,
    control: &RunControl,
    message: &str,
) {
    if let Err(poisoned) = db.lock() {
        if poisoned.into_inner().is_autocommit() {
            db.clear_poison();
        }
    }
    control.state.clear_poison();
    if let Ok(mut state) = control.state.lock() {
        fail_run_after_commit(db, sink, run_id, &mut state, &control.changed, message);
    }
}

type WorkerPool = (
    mpsc::Sender<CandidateWork>,
    mpsc::Receiver<WorkerOutcome>,
    Vec<JoinHandle<()>>,
);

fn spawn_worker_pool(
    run_id: i64,
    concurrency: usize,
    executor: Arc<dyn CandidateExecutor>,
) -> std::io::Result<WorkerPool> {
    let (work_tx, work_rx) = mpsc::channel::<CandidateWork>();
    let work_rx = Arc::new(Mutex::new(work_rx));
    let (result_tx, result_rx) = mpsc::channel::<WorkerOutcome>();
    let mut workers = Vec::with_capacity(concurrency);
    for worker_index in 0..concurrency {
        let work_rx = work_rx.clone();
        let result_tx = result_tx.clone();
        let executor = executor.clone();
        let worker = thread::Builder::new()
            .name(format!("discovery-worker-{run_id}-{worker_index}"))
            .spawn(move || loop {
                let received = match work_rx.lock() {
                    Ok(receiver) => receiver.recv(),
                    Err(_) => return,
                };
                let work = match received {
                    Ok(work) => work,
                    Err(_) => return,
                };
                let result = match catch_unwind(AssertUnwindSafe(|| executor.execute(&work))) {
                    Ok(result) => result,
                    Err(payload) => Err(format!(
                        "worker panic: {}",
                        panic_payload_message(payload.as_ref())
                    )),
                };
                if result_tx.send(WorkerOutcome { work, result }).is_err() {
                    return;
                }
            })?;
        workers.push(worker);
    }
    drop(result_tx);
    Ok((work_tx, result_rx, workers))
}

fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.as_str()
    } else {
        "non-string panic payload"
    }
}

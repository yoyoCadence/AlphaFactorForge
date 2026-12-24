//! P04a — the headless research service (plan §3.1, contract §1.1 host
//! kind `service`, §4 control interface).
//!
//! `alpha-factor-forge-service run` owns the workspace exactly as the
//! desktop does (`runtime::open_workspace`, host kind `service`), then
//! answers `research-command-v1` envelopes on a loopback port until it is
//! told to stop. A run started through it keeps going after every client
//! has gone away, because the coordinator lives in this process, not in
//! whoever asked for it; a client that comes back takes a snapshot
//! (`discovery.active`) and follows the ledger from its cursor.
//!
//! Stopping is a drain, not a kill: new work is refused, every live
//! coordinator is asked to pause and given time to commit its checkpoint,
//! the endpoint is withdrawn, and only then is the lock released — so the
//! next owner finds a paused run, not an orphan. There is no signal
//! handler: Ctrl+C or a kill is the crash path, which the next owner's
//! startup recovery already handles (P02/P03a), and the manifest such a
//! service leaves behind is detected as stale by `stop`/`status` because
//! nothing answers on its port for its instance id.
//!
//! This file is compiled into both binaries; only `service_main.rs` calls
//! `main`. Everything here is testable in-process (`run` on a thread).

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::backup;
use super::commands::{Dispatcher, InFlightRequests};
use super::control_api::{
    self, ControlServer, ControlToken, EndpointManifest, EventNotifier, NotifyingSink,
    ServiceIdentity, MANIFEST_VERSION, SERVICE_VERSION,
};
use super::control_client::{ClientError, ControlClient};
use super::open_workspace_with;
use crate::db::ownership::{HolderKind, HEARTBEAT_PERIOD};
use crate::db::{self, discovery::RecoveryReport};
use crate::discovery_runner::DiscoveryRunner;
use crate::error::AppError;
use crate::market::fetch::FetchOptions;

/// The desktop's bundle identifier (`tauri.conf.json`). The workspace lives
/// under `<data dir>/<identifier>`, and the service must find the SAME
/// directory the desktop uses, or the two would own different databases.
pub const APP_IDENTIFIER: &str = "com.alphafactorforge.desktop";
pub const BINARY_NAME: &str = "alpha-factor-forge-service";

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
/// Another host holds the workspace lock.
pub const EXIT_NOT_OWNER: i32 = 2;
/// The database was written by a newer build.
pub const EXIT_SCHEMA_TOO_NEW: i32 = 3;
/// `stop`/`status`: no live service is published for this workspace.
pub const EXIT_NO_SERVICE: i32 = 4;
/// `fetch`: the retrieval ran, but the range is not usable for research —
/// a gap, a refused source, or nothing published. Distinct from a failure
/// so a caller can tell "the source has nothing" from "this broke".
pub const EXIT_RANGE_UNUSABLE: i32 = 5;
pub const EXIT_USAGE: i32 = 64;

/// One drain attempt's deadline. A timeout is not permission to release
/// ownership while admitted commands or coordinators are still alive.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(60);
/// How long `stop` waits for the service to go away after it accepted.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(90);

pub const USAGE: &str = "\
alpha-factor-forge-service — headless AlphaFactorForge research service

USAGE:
  alpha-factor-forge-service [run]    [--data-dir <dir>]
  alpha-factor-forge-service stop     [--data-dir <dir>]
  alpha-factor-forge-service status   [--data-dir <dir>]
  alpha-factor-forge-service tiingo-status
  alpha-factor-forge-service register-crypto-listing --settings <json-file>
                                      [--data-dir <dir>]
  alpha-factor-forge-service fetch-tiingo --settings <json-file>
                                      --from <YYYY-MM-DD> --to <YYYY-MM-DD>
                                      [--data-dir <dir>]
  alpha-factor-forge-service fetch-tw-etf --settings <json-file>
                                      --from <YYYY-MM-DD> --to <YYYY-MM-DD>
                                      [--data-dir <dir>]
  alpha-factor-forge-service fetch    --instrument <id> --interval <interval>
                                      --from <YYYY-MM-DD> --to <YYYY-MM-DD>
                                      [--no-rest] [--cost-profile <version>]
                                      [--json] [--data-dir <dir>]
  alpha-factor-forge-service commands [--json]
  alpha-factor-forge-service call     <command> [--data-dir <dir>]
                                      [--payload <json> | --payload-file <path>]
                                      [--request-id <id>] [--record-out <path>]
  alpha-factor-forge-service mcp      [--data-dir <dir>]
  alpha-factor-forge-service backup   --out <new-folder> [--data-dir <dir>]
  alpha-factor-forge-service verify-backup --from <folder>
  alpha-factor-forge-service restore  --from <folder> [--data-dir <new-folder>]
  alpha-factor-forge-service --help

  run     Own the workspace and serve the loopback control API until stopped.
  stop    Ask the running service to drain and exit; waits until it has.
  status  Print the published endpoint and whether it answers.
  commands  The agent command catalog (docs/agent-api.md); --json for the
          machine-readable form with JSON Schemas.
  call    Run one catalog command in this process: own the workspace, run
          it, wait for a started run to stop, release. One JSON document on
          stdout; exit 0 ok, 1 refused, 2 owned elsewhere, 3 schema too new.
  mcp     Serve the same catalog as MCP tools over stdio (JSON-RPC, one
          message per line). Each tool call owns the workspace for that call.
  backup  Copy the workspace into a new folder: the database, the documents it
          names, and the trial ledger that all workspaces of this user share.
          Works while the desktop or a service has the workspace open.
  verify-backup
          Check that a backup is complete, unchanged and readable by this
          build. Changes nothing.
  restore Check a backup and turn it into a workspace. The folder must be new or
          empty; nothing is overwritten. The trials of the backup are added to
          the trial ledger of this user.
  fetch   Retrieve one instrument's range from its exchange, record what came
          back, and report the coverage. Owns the workspace while it runs, so
          it is refused (exit 2) while a service holds it.

  --instrument    e.g. crypto:binance:BTCUSDT (must be registered)
  --interval      e.g. 1h
  --from / --to   UTC days; --from is inclusive and --to is exclusive
  --no-rest       Archive files only; do not ask the REST source for the tail
  --cost-profile  The confirmed cost model; without it a snapshot is degraded
  --json          Print the full report as JSON instead of a summary
  fetch-tiingo    Report SPY/QQQ/VTI/TLT/GLD individually as JSON; bounded to
                  366 completed daily dates. Uses Windows Credential Manager.
                  See docs/market-source-tiingo-v1.md for source settings.
  fetch-tw-etf    Report 0050/006208/0056/00878/00713 individually as JSON;
                  bounded to 31 completed daily dates. FinMind raw prices are
                  reconciled against TWSE monthly quotes and never cross-filled.
                  See docs/market-source-tw-etf-v1.md for source settings.
  tiingo-status   Report credential availability only (never its value).
  register-crypto-listing
                  Register reviewed BTCUSDT/ETHUSDT listing evidence as a new
                  immutable instrument revision; prints a JSON receipt.
                  See docs/crypto-listing-registration-v1.md.
  --data-dir      The workspace directory (database, lock, endpoint files).
                  Default: the desktop's app data directory.

EXIT CODES:
  0 ok   1 failure   2 another host owns the workspace
  3 database is newer than this build   4 no live service
  5 retrieved, but the range is not usable   64 usage";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cli {
    TiingoStatus,
    RegisterCryptoListing(crate::market::crypto_listing::Options),
    FetchTiingo(crate::market::tiingo_ingest::Options),
    FetchTwEtf(crate::market::tw_etf_ingest::Options),
    Run {
        data_dir: Option<PathBuf>,
    },
    Stop {
        data_dir: Option<PathBuf>,
    },
    Status {
        data_dir: Option<PathBuf>,
    },
    /// P07: one bounded retrieval, then release the workspace.
    Fetch {
        data_dir: Option<PathBuf>,
        options: FetchOptions,
        json: bool,
    },
    /// AGENT-API-2: print the agent command catalog.
    Commands {
        json: bool,
    },
    /// AGENT-API-2: run one catalog command in this process.
    Call(CallArgs),
    /// AGENT-API-7: serve the catalog as MCP tools over stdio.
    Mcp {
        data_dir: Option<PathBuf>,
    },
    /// P14: copy the workspace into a new folder.
    Backup {
        data_dir: Option<PathBuf>,
        out: PathBuf,
    },
    /// P14: check such a folder.
    VerifyBackup {
        from: PathBuf,
    },
    /// P14: turn such a folder into a workspace.
    Restore {
        data_dir: Option<PathBuf>,
        from: PathBuf,
    },
    Help,
}

/// `call <command> [--data-dir <dir>] [--payload <json> | --payload-file <path>] [--request-id <id>]
/// [--record-out <path>]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallArgs {
    pub command: String,
    pub data_dir: Option<PathBuf>,
    pub payload: CallPayload,
    pub request_id: Option<String>,
    /// AGENT-API-5 (`evaluation.run` only): a client-side write of
    /// `result.record`, symmetric with `--payload-file`; the dispatcher never
    /// sees a path.
    pub record_out: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallPayload {
    Default,
    Inline(String),
    File(PathBuf),
}

fn parse_call_args<S: AsRef<str>>(args: &[S]) -> Result<Cli, String> {
    let mut command: Option<String> = None;
    let mut data_dir = None;
    let mut payload = CallPayload::Default;
    let mut request_id = None;
    let mut record_out = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_ref();
        index += 1;
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg, None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            let value = args
                .get(index)
                .ok_or_else(|| format!("{name} needs a value"))?;
            index += 1;
            Ok(value.as_ref().to_string())
        };
        match flag {
            "--help" | "-h" => return Ok(Cli::Help),
            "--data-dir" => data_dir = Some(PathBuf::from(value("--data-dir")?)),
            "--request-id" => request_id = Some(value("--request-id")?),
            "--record-out" => record_out = Some(PathBuf::from(value("--record-out")?)),
            "--payload" | "--payload-file" if payload != CallPayload::Default => {
                return Err("give either --payload or --payload-file, once".into())
            }
            "--payload" => payload = CallPayload::Inline(value("--payload")?),
            "--payload-file" => {
                payload = CallPayload::File(PathBuf::from(value("--payload-file")?))
            }
            _ if command.is_none() && !arg.starts_with('-') => command = Some(arg.to_string()),
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    let command = command.ok_or("call needs a command name (see `commands`)")?;
    if record_out.is_some() && command != super::agent_cli::EVALUATION_RUN {
        return Err(format!(
            "--record-out is only for {}",
            super::agent_cli::EVALUATION_RUN
        ));
    }
    Ok(Cli::Call(CallArgs {
        command,
        data_dir,
        payload,
        request_id,
        record_out,
    }))
}

/// `[subcommand] [--data-dir <dir> | --data-dir=<dir>] | --help`, plus the
/// options `fetch` needs. Every flag accepts both `--flag value` and
/// `--flag=value`, and an option that belongs to another subcommand is an
/// error rather than something silently ignored.
pub fn parse_args<S: AsRef<str>>(args: &[S]) -> Result<Cli, String> {
    if args
        .first()
        .is_some_and(|a| a.as_ref() == "register-crypto-listing")
    {
        return crate::market::crypto_listing::parse_args(&args[1..])
            .map(Cli::RegisterCryptoListing);
    }
    if args.first().is_some_and(|a| a.as_ref() == "fetch-tiingo") {
        return crate::market::tiingo_ingest::parse_args(&args[1..]).map(Cli::FetchTiingo);
    }
    if args.first().is_some_and(|a| a.as_ref() == "fetch-tw-etf") {
        return crate::market::tw_etf_ingest::parse_args(&args[1..]).map(Cli::FetchTwEtf);
    }
    if args.len() == 1 && args[0].as_ref() == "tiingo-status" {
        return Ok(Cli::TiingoStatus);
    }
    if args.first().is_some_and(|a| a.as_ref() == "call") {
        return parse_call_args(&args[1..]);
    }
    if args.first().is_some_and(|a| a.as_ref() == "mcp") {
        let mut data_dir = None;
        let mut rest = args[1..].iter().map(AsRef::as_ref);
        while let Some(arg) = rest.next() {
            match arg.split_once('=') {
                Some(("--data-dir", value)) => data_dir = Some(PathBuf::from(value)),
                _ if arg == "--data-dir" => {
                    data_dir = Some(PathBuf::from(
                        rest.next().ok_or("--data-dir needs a value")?,
                    ))
                }
                _ => return Err(format!("unexpected argument: {arg}")),
            }
        }
        return Ok(Cli::Mcp { data_dir });
    }
    if args.first().is_some_and(|a| a.as_ref() == "backup") {
        let [out, data_dir] = backup::parse_dirs(&args[1..], ["--out", "--data-dir"])?;
        let out = out.ok_or("backup needs --out <new-folder>")?;
        return Ok(Cli::Backup { data_dir, out });
    }
    if args.first().is_some_and(|a| a.as_ref() == "verify-backup") {
        let [from] = backup::parse_dirs(&args[1..], ["--from"])?;
        let from = from.ok_or("verify-backup needs --from <folder>")?;
        return Ok(Cli::VerifyBackup { from });
    }
    if args.first().is_some_and(|a| a.as_ref() == "restore") {
        let [from, data_dir] = backup::parse_dirs(&args[1..], ["--from", "--data-dir"])?;
        let from = from.ok_or("restore needs --from <folder>")?;
        return Ok(Cli::Restore { data_dir, from });
    }
    if args.first().is_some_and(|a| a.as_ref() == "commands") {
        return match args.get(1).map(|a| a.as_ref()) {
            None => Ok(Cli::Commands { json: false }),
            Some("--json") if args.len() == 2 => Ok(Cli::Commands { json: true }),
            Some(other) => Err(format!("unexpected argument: {other}")),
        };
    }
    let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    let mut subcommand: Option<&str> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut instrument: Option<String> = None;
    let mut interval: Option<String> = None;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut cost_profile: Option<String> = None;
    let mut allow_rest = true;
    let mut json = false;

    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        index += 1;
        // `--flag=value` and `--flag value` are the same flag.
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg, None),
        };
        let mut value = |name: &str, noun: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            let value = args
                .get(index)
                .ok_or_else(|| format!("{name} needs {noun}"))?;
            index += 1;
            Ok((*value).to_string())
        };
        match flag {
            "--help" | "-h" | "help" => return Ok(Cli::Help),
            "--data-dir" => data_dir = Some(PathBuf::from(value("--data-dir", "a directory")?)),
            "--instrument" => instrument = Some(value("--instrument", "an instrument id")?),
            "--interval" => interval = Some(value("--interval", "an interval")?),
            "--from" => from = Some(value("--from", "a date")?),
            "--to" => to = Some(value("--to", "a date")?),
            "--cost-profile" => cost_profile = Some(value("--cost-profile", "a version")?),
            "--no-rest" => allow_rest = false,
            "--json" => json = true,
            "run" | "stop" | "status" | "fetch" if subcommand.is_none() => subcommand = Some(arg),
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }

    let fetch_only = instrument.is_some()
        || interval.is_some()
        || from.is_some()
        || to.is_some()
        || cost_profile.is_some()
        || !allow_rest
        || json;
    if subcommand != Some("fetch") && fetch_only {
        return Err(
            "--instrument/--interval/--from/--to/--no-rest/--cost-profile/--json belong to `fetch`"
                .into(),
        );
    }
    if subcommand == Some("fetch") {
        let options = FetchOptions {
            instrument_id: instrument.ok_or("fetch needs --instrument")?,
            interval: interval.ok_or("fetch needs --interval")?,
            from: crate::market::fetch::parse_date(&from.ok_or("fetch needs --from")?)?,
            to_exclusive: crate::market::fetch::parse_date(&to.ok_or("fetch needs --to")?)?,
            allow_rest,
            cost_profile_version: cost_profile,
        };
        return Ok(Cli::Fetch {
            data_dir,
            options,
            json,
        });
    }
    Ok(match subcommand.unwrap_or("run") {
        "stop" => Cli::Stop { data_dir },
        "status" => Cli::Status { data_dir },
        _ => Cli::Run { data_dir },
    })
}

/// Overrides the workspace directory for BOTH binaries (the desktop reads it
/// too), so an isolated workspace can be smoked natively without touching
/// the user's. Unset in normal use.
pub const DATA_DIR_ENV: &str = "AFF_DATA_DIR";

/// `<platform data dir>/<identifier>`: the same resolution as tauri's
/// `app_data_dir` (which is `dirs::data_dir().join(identifier)`), so on
/// Windows this is `%APPDATA%\com.alphafactorforge.desktop` — unless
/// `AFF_DATA_DIR` names another directory.
pub fn default_data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    dirs::data_dir().map(|dir| dir.join(APP_IDENTIFIER))
}

pub fn resolve_data_dir(explicit: Option<PathBuf>) -> Result<PathBuf, ServiceError> {
    match explicit {
        Some(dir) => Ok(dir),
        None => default_data_dir().ok_or_else(|| {
            ServiceError::Other(
                "cannot resolve the platform data directory; pass --data-dir".into(),
            )
        }),
    }
}

#[derive(Debug)]
pub enum ServiceError {
    NotOwner(String),
    SchemaTooNew(String),
    Other(String),
}

impl ServiceError {
    pub fn exit_code(&self) -> i32 {
        match self {
            ServiceError::NotOwner(_) => EXIT_NOT_OWNER,
            ServiceError::SchemaTooNew(_) => EXIT_SCHEMA_TOO_NEW,
            ServiceError::Other(_) => EXIT_FAILURE,
        }
    }
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::NotOwner(message) => {
                write!(f, "another host owns this workspace: {message}")
            }
            ServiceError::SchemaTooNew(message) => write!(f, "{message}"),
            ServiceError::Other(message) => f.write_str(message),
        }
    }
}

impl From<AppError> for ServiceError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::NotOwner(message) => ServiceError::NotOwner(message),
            AppError::SchemaTooNew(message) => ServiceError::SchemaTooNew(message),
            other => ServiceError::Other(other.to_string()),
        }
    }
}

impl From<io::Error> for ServiceError {
    fn from(error: io::Error) -> Self {
        ServiceError::Other(error.to_string())
    }
}

impl From<ClientError> for ServiceError {
    fn from(error: ClientError) -> Self {
        ServiceError::Other(error.to_string())
    }
}

pub struct RunOptions {
    pub heartbeat_period: Duration,
    pub drain_timeout: Duration,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            heartbeat_period: HEARTBEAT_PERIOD,
            drain_timeout: DRAIN_TIMEOUT,
        }
    }
}

fn log(message: impl fmt::Display) {
    println!(
        "{} service: {message}",
        chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
}

/// Own the workspace at `data_dir`, publish the endpoint, serve until a
/// shutdown is requested (or ownership is lost), drain, withdraw, release.
pub fn run(data_dir: &Path, options: RunOptions) -> Result<(), ServiceError> {
    let db_path = data_dir.join(db::DB_FILE_NAME);
    let workspace = open_workspace_with(&db_path, HolderKind::Service, options.heartbeat_period)?;
    log(format!(
        "owning {} as {} (epoch {}, instance {})",
        db_path.display(),
        workspace.ownership.kind.as_str(),
        workspace.ownership.epoch,
        workspace.ownership.instance_id
    ));
    if workspace.recovery != RecoveryReport::default() {
        log(format!(
            "startup recovery: paused {} orphaned run(s), requeued {} job(s)",
            workspace.recovery.runs_paused, workspace.recovery.jobs_requeued
        ));
    }

    let token = ControlToken::generate()?;
    let notifier = Arc::new(EventNotifier::default());
    let dispatcher = Arc::new(Dispatcher::new(
        workspace.db.clone(),
        workspace.discovery.clone(),
        workspace.ownership.epoch,
        workspace.workspace_id.clone(),
        Arc::new(NotifyingSink(notifier.clone())),
        Arc::new(InFlightRequests::default()),
    ));
    let identity = ServiceIdentity {
        workspace_id: workspace.workspace_id.clone(),
        epoch: workspace.ownership.epoch,
        holder_kind: workspace.ownership.kind.as_str(),
        instance_id: workspace.ownership.instance_id.clone(),
        pid: std::process::id(),
    };
    let server = ControlServer::bind(dispatcher, token.clone(), identity, notifier)?;
    let manifest = EndpointManifest {
        manifest_version: MANIFEST_VERSION.into(),
        port: server.port(),
        workspace_id: workspace.workspace_id.clone(),
        epoch: workspace.ownership.epoch,
        holder_kind: workspace.ownership.kind.as_str().into(),
        instance_id: workspace.ownership.instance_id.clone(),
        pid: std::process::id(),
        service_version: SERVICE_VERSION.into(),
        started_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    if let Err(error) = control_api::write_endpoint_files(data_dir, &manifest, &token) {
        server.stop();
        drop(workspace);
        return Err(ServiceError::Other(format!(
            "cannot publish the endpoint in {}: {error}",
            data_dir.display()
        )));
    }
    log(format!(
        "listening on 127.0.0.1:{} (manifest {})",
        server.port(),
        control_api::manifest_path(data_dir).display()
    ));

    loop {
        if server.wait_for_shutdown_request(Duration::from_secs(1)) {
            log("shutdown requested; draining");
            break;
        }
        if workspace.ownership.lost() {
            log("workspace ownership was lost; stopping");
            server.request_shutdown();
            break;
        }
    }

    while !drain(&workspace.discovery, &server, options.drain_timeout) {
        log("drain deadline elapsed; retaining ownership until admitted work exits");
    }
    // Withdraw the endpoint BEFORE the lock is released: the moment it is
    // free the next owner may publish its own manifest, which must not be
    // the one removed here.
    server.stop();
    if let Err(error) = control_api::remove_endpoint_files(data_dir) {
        log(format!("cannot remove the endpoint files: {error}"));
    }
    drop(workspace);
    log("stopped");
    Ok(())
}

/// Stop admission, request checkpoints without blocking on a worker, and
/// wait for BOTH admitted commands and their coordinators. A command may
/// still be preparing a start/resume when shutdown arrives, so rescan on
/// every poll. False means timed out: the caller must retain ownership.
pub(crate) fn drain(runner: &DiscoveryRunner, server: &ControlServer, timeout: Duration) -> bool {
    server.request_shutdown();
    let deadline = Instant::now() + timeout;
    loop {
        // Sample admissions first: once zero after shutdown, no command
        // can subsequently register another coordinator.
        let mutations = server.active_mutations();
        match runner.active_coordinator_run_ids() {
            Ok(remaining) => {
                if mutations == 0 && remaining.is_empty() {
                    return true;
                }
                for run_id in remaining {
                    if let Err(error) = runner.request_pause_for_shutdown(run_id) {
                        log(format!(
                            "run {run_id} not paused ({error}); retaining ownership"
                        ));
                    }
                }
            }
            Err(error) => log(format!("cannot list coordinators: {error}")),
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(
            Duration::from_millis(50).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StopOutcome {
    /// The service accepted, drained, and its port stopped answering.
    Stopped,
    /// No endpoint is published for this workspace.
    NotPublished,
    /// An endpoint is published but nothing (or another instance) answers
    /// on it — left behind by a service that did not exit through `stop`.
    Stale(String),
}

/// Stop the published service and wait until it has gone.
pub fn stop(data_dir: &Path, wait: Duration) -> Result<StopOutcome, ServiceError> {
    let Some((manifest, token)) = control_api::read_endpoint_files(data_dir)? else {
        return Ok(StopOutcome::NotPublished);
    };
    let client = ControlClient::new(manifest.port, token);
    let info = match client.info() {
        Ok(info) => info,
        Err(ClientError::Io(error)) => {
            return Ok(StopOutcome::Stale(format!(
                "nothing answers on port {}: {error}",
                manifest.port
            )))
        }
        Err(error) => return Err(error.into()),
    };
    if info["instanceId"] != manifest.instance_id || info["workspaceId"] != manifest.workspace_id {
        return Ok(StopOutcome::Stale(format!(
            "port {} answers for another instance ({} / {})",
            manifest.port, info["workspaceId"], info["instanceId"]
        )));
    }
    client.shutdown()?;
    let deadline = Instant::now() + wait;
    loop {
        if matches!(client.info(), Err(ClientError::Io(_)))
            && !control_api::manifest_path(data_dir).exists()
        {
            return Ok(StopOutcome::Stopped);
        }
        if Instant::now() >= deadline {
            return Err(ServiceError::Other(format!(
                "the service accepted the shutdown but is still running after {wait:?}"
            )));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// The published endpoint (`manifest`) and what answers on it (`live`, or
/// `null` with `reason` when nothing does). `None` when nothing is published.
pub fn status(data_dir: &Path) -> Result<Option<Value>, ServiceError> {
    let Some((manifest, token)) = control_api::read_endpoint_files(data_dir)? else {
        return Ok(None);
    };
    let live = ControlClient::new(manifest.port, token).info();
    let mut status = json!({ "manifest": manifest, "live": Value::Null });
    match live {
        Ok(info)
            if info["instanceId"] == manifest.instance_id
                && info["workspaceId"] == manifest.workspace_id =>
        {
            status["live"] = info;
        }
        Ok(_) => status["reason"] = json!("the endpoint answers for another instance or workspace"),
        Err(error) => status["reason"] = json!(error.to_string()),
    }
    Ok(Some(status))
}

/// The binary's entry point: parse, run, print, and return the exit code.
/// The operator's summary of one retrieval: what was asked for, what each
/// unit did, and whether the range is usable.
fn print_fetch_report(report: &crate::market::ingest::IngestReport) {
    use crate::market::fetch::format_instant;
    println!(
        "{} {} {} → {} (as of {})",
        report.instrument_id,
        report.interval,
        format_instant(report.requested_from_ms),
        format_instant(report.requested_to_ms_exclusive),
        format_instant(report.as_of_ms)
    );
    for unit in &report.units {
        println!("  {:<22} {}", unit.unit, describe_unit(&unit.status));
    }
    if report.unclosed_dropped > 0 {
        println!(
            "  {} bar(s) had not closed at the cut and were not imported",
            report.unclosed_dropped
        );
    }
    let coverage = &report.range_coverage;
    if !coverage.is_null() {
        println!(
            "  range: {} of {} expected bar(s) present, {} not due yet",
            coverage["matchedCount"], coverage["expectedCount"], coverage["notDueCount"]
        );
        for event in coverage["events"].as_array().into_iter().flatten() {
            println!(
                "  missing: {} → {} ({} bar(s)) — {}",
                format_instant(event["rangeStart"].as_i64().unwrap_or_default()),
                format_instant(event["rangeEnd"].as_i64().unwrap_or_default()),
                event["count"],
                event["action"].as_str().unwrap_or_default()
            );
        }
    }
    println!("  {}", report.headline());
}

fn describe_unit(status: &crate::market::ingest::UnitStatus) -> String {
    use crate::market::ingest::UnitStatus;
    match status {
        UnitStatus::Fetched {
            bars,
            source_time_unit,
            converted_to_milliseconds,
            ..
        } => format!(
            "fetched {bars} bar(s) in {source_time_unit}{}",
            if *converted_to_milliseconds {
                ", converted to milliseconds"
            } else {
                ""
            }
        ),
        UnitStatus::Cached { bars, .. } => format!("reused {bars} stored bar(s)"),
        UnitStatus::NotPublished => "not published".to_string(),
        UnitStatus::Rejected { code, detail, .. } => format!("REFUSED {code}: {detail}"),
    }
}

pub fn main(args: Vec<String>) -> i32 {
    let cli = match parse_args(&args) {
        Ok(cli) => cli,
        Err(message) => {
            // `call` promises one JSON document on stdout for every exit,
            // argument errors included (docs/agent-api.md).
            if args.first().is_some_and(|arg| arg == "call") {
                println!(
                    "{}",
                    serde_json::json!({ "error": { "code": "Validation", "message": message, "retryable": false } })
                );
            }
            eprintln!("{message}\n\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let outcome: Result<i32, ServiceError> = match cli {
        Cli::RegisterCryptoListing(options) => {
            resolve_data_dir(options.data_dir.clone()).and_then(|dir| {
                let receipt = crate::market::crypto_listing::run(&dir, &options)
                    .map_err(ServiceError::from)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&receipt).map_err(|_| ServiceError::Other(
                        "registration receipt encoding failed".into()
                    ))?
                );
                Ok(EXIT_OK)
            })
        }
        Cli::TiingoStatus => match crate::market::tiingo_credentials::read() {
            Ok(_) => {
                println!("{{\"configured\":true}}");
                Ok(EXIT_OK)
            }
            Err(code) => {
                println!("{}", json!({"configured":false,"reason":code}));
                Ok(EXIT_RANGE_UNUSABLE)
            }
        },
        Cli::FetchTiingo(options) => resolve_data_dir(options.data_dir.clone()).and_then(|dir| {
            let reports =
                crate::market::tiingo_ingest::run(&dir, &options).map_err(ServiceError::from)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&reports)
                    .map_err(|_| ServiceError::Other("report encoding failed".into()))?
            );
            Ok(if reports.iter().all(|r| r.qualification_eligible) {
                EXIT_OK
            } else {
                EXIT_RANGE_UNUSABLE
            })
        }),
        Cli::FetchTwEtf(options) => resolve_data_dir(options.data_dir.clone()).and_then(|dir| {
            let reports =
                crate::market::tw_etf_ingest::run(&dir, &options).map_err(ServiceError::from)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&reports)
                    .map_err(|_| ServiceError::Other("report encoding failed".into()))?
            );
            Ok(if reports.iter().all(|r| r.qualification_eligible) {
                EXIT_OK
            } else {
                EXIT_RANGE_UNUSABLE
            })
        }),
        Cli::Help => {
            println!("{USAGE}");
            Ok(EXIT_OK)
        }
        Cli::Commands { json } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&super::agent_cli::catalog_json())
                        .unwrap_or_default()
                );
            } else {
                for entry in super::agent_cli::catalog() {
                    println!(
                        "{:<20} {:<13} {}",
                        entry.name,
                        entry.kind.as_str(),
                        entry.summary
                    );
                }
            }
            Ok(EXIT_OK)
        }
        Cli::Backup { data_dir, out } => resolve_data_dir(data_dir).and_then(|dir| {
            let manifest = backup::create(&dir, &out).map_err(ServiceError::from)?;
            println!("backed up to {}\n{manifest}", out.display());
            Ok(EXIT_OK)
        }),
        Cli::VerifyBackup { from } => backup::verify(&from)
            .map(|manifest| {
                println!("{} is complete\n{manifest}", from.display());
                EXIT_OK
            })
            .map_err(ServiceError::from),
        Cli::Restore { data_dir, from } => resolve_data_dir(data_dir).and_then(|dir| {
            let restored = backup::restore(&from, &dir).map_err(ServiceError::from)?;
            println!("restored to {}\n{restored}", dir.display());
            Ok(EXIT_OK)
        }),
        Cli::Call(call) => run_call(call),
        Cli::Mcp { data_dir } => super::mcp::serve_stdio(data_dir)
            .map(|()| EXIT_OK)
            .map_err(ServiceError::from),
        Cli::Run { data_dir } => resolve_data_dir(data_dir)
            .and_then(|dir| run(&dir, RunOptions::default()).map(|()| EXIT_OK)),
        Cli::Stop { data_dir } => {
            resolve_data_dir(data_dir).and_then(|dir| match stop(&dir, STOP_TIMEOUT)? {
                StopOutcome::Stopped => {
                    println!("service stopped");
                    Ok(EXIT_OK)
                }
                StopOutcome::NotPublished => {
                    println!("no service is published for {}", dir.display());
                    Ok(EXIT_NO_SERVICE)
                }
                StopOutcome::Stale(reason) => {
                    println!("stale endpoint in {}: {reason}", dir.display());
                    Ok(EXIT_NO_SERVICE)
                }
            })
        }
        Cli::Fetch {
            data_dir,
            options,
            json,
        } => resolve_data_dir(data_dir).and_then(|dir| {
            match crate::market::fetch::fetch(&dir, &options) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).unwrap_or_default()
                        );
                    } else {
                        print_fetch_report(&report);
                    }
                    Ok(match report.outcome {
                        crate::market::ingest::IngestOutcome::Snapshot(_) => EXIT_OK,
                        _ => EXIT_RANGE_UNUSABLE,
                    })
                }
                Err(error) => Err(ServiceError::from(error)),
            }
        }),
        Cli::Status { data_dir } => {
            resolve_data_dir(data_dir).and_then(|dir| match status(&dir)? {
                Some(status) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&status).unwrap_or_default()
                    );
                    Ok(if status["live"].is_null() {
                        EXIT_NO_SERVICE
                    } else {
                        EXIT_OK
                    })
                }
                None => {
                    println!("no service is published for {}", dir.display());
                    Ok(EXIT_NO_SERVICE)
                }
            })
        }
    };
    match outcome {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            error.exit_code()
        }
    }
}

/// `call`: read the payload, resolve the workspace, run one command, print
/// exactly one JSON document. Usage problems exit 64 with a JSON error too.
fn run_call(call: CallArgs) -> Result<i32, ServiceError> {
    let usage = |message: String| {
        println!(
            "{}",
            serde_json::json!({ "error": { "code": "Validation", "message": message, "retryable": false } })
        );
        Ok(EXIT_USAGE)
    };
    let text = match &call.payload {
        CallPayload::Default => "{}".to_string(),
        CallPayload::Inline(text) => text.clone(),
        CallPayload::File(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                return usage(format!(
                    "cannot read --payload-file {}: {error}",
                    path.display()
                ))
            }
        },
    };
    // Validated here for the usage exit; `call` keeps the exact text.
    if let Err(error) = serde_json::from_str::<serde_json::Value>(&text) {
        return usage(format!("payload is not valid JSON: {error}"));
    }
    // Catalog-scoped commands need no workspace: never resolve or create one.
    let catalog_only = super::agent_cli::find(&call.command)
        .is_some_and(|entry| entry.scope == super::agent_cli::Scope::Catalog);
    if catalog_only {
        let output = super::agent_cli::call(
            Path::new(""),
            &call.command,
            &text,
            None,
            &mut std::io::stderr(),
        )
        .map_err(ServiceError::from)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&output.document).unwrap_or_default()
        );
        return Ok(output.exit_code);
    }
    let dir = match super::agent_cli::resolve(call.data_dir) {
        Some(dir) => dir,
        None => return usage("cannot resolve the workspace directory; pass --data-dir".into()),
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return usage(format!("cannot create {}: {error}", dir.display()));
    }
    let output = match super::agent_cli::call(
        &dir,
        &call.command,
        &text,
        call.request_id.clone(),
        &mut std::io::stderr(),
    ) {
        Ok(output) => output,
        // The workspace could not be owned: still one JSON document.
        Err(error) => {
            let error = ServiceError::from(error);
            let (code, message, retryable) = match &error {
                ServiceError::NotOwner(message) => ("NotOwner", message.clone(), true),
                ServiceError::SchemaTooNew(message) => ("Validation", message.clone(), false),
                ServiceError::Other(message) => ("Validation", message.clone(), false),
            };
            println!(
                "{}",
                serde_json::json!({ "error": { "code": code, "message": message, "retryable": retryable } })
            );
            return Ok(error.exit_code());
        }
    };
    if let Some(path) = call
        .record_out
        .as_ref()
        .filter(|_| output.exit_code == super::agent_cli::EXIT_OK)
    {
        let record = &output.document["result"]["record"];
        if record.is_null() {
            eprintln!(
                "no record (the run is {}); --record-out {} not written",
                output.document["result"]["status"],
                path.display()
            );
        } else if let Err(error) = write_record(path, record) {
            let request_id = output.document["requestId"].clone();
            println!(
                "{}",
                serde_json::json!({
                    "error": {
                        "code": "Validation",
                        "message": format!("cannot write --record-out {}: {error}; the evaluation itself finished: repeat with --request-id {request_id} to replay it", path.display()),
                        "retryable": false,
                    },
                    "requestId": request_id,
                })
            );
            return Ok(super::agent_cli::EXIT_REFUSED);
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&output.document).unwrap_or_default()
    );
    Ok(output.exit_code)
}

/// `--record-out`: exactly `agent_cli::record_file_text`, parents created.
fn write_record(path: &Path, record: &serde_json::Value) -> std::io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, super::agent_cli::record_file_text(record))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::runtime::lease;
    use crate::test_dir::TestDir;

    // ---------- arguments and paths ----------

    fn parse(args: &[&str]) -> Result<Cli, String> {
        parse_args(args)
    }

    #[test]
    fn arguments_select_the_subcommand_and_the_data_dir() {
        assert_eq!(parse(&[]).unwrap(), Cli::Run { data_dir: None });
        assert_eq!(parse(&["run"]).unwrap(), Cli::Run { data_dir: None });
        assert_eq!(
            parse(&["run", "--data-dir", "x"]).unwrap(),
            Cli::Run {
                data_dir: Some("x".into())
            }
        );
        assert_eq!(
            parse(&["--data-dir=x", "stop"]).unwrap(),
            Cli::Stop {
                data_dir: Some("x".into())
            }
        );
        assert_eq!(parse(&["status"]).unwrap(), Cli::Status { data_dir: None });
        assert_eq!(parse(&["--help"]).unwrap(), Cli::Help);
        assert_eq!(parse(&["run", "-h"]).unwrap(), Cli::Help);
        assert!(parse(&["--data-dir"])
            .unwrap_err()
            .contains("needs a directory"));
        assert!(parse(&["serve"]).unwrap_err().contains("unexpected"));
        assert!(
            parse(&["run", "stop"]).unwrap_err().contains("unexpected"),
            "one subcommand"
        );
    }

    #[test]
    fn crypto_listing_registration_has_a_strict_public_cli() {
        assert_eq!(
            parse(&[
                "register-crypto-listing",
                "--settings=capture.json",
                "--data-dir",
                "w"
            ])
            .unwrap(),
            Cli::RegisterCryptoListing(crate::market::crypto_listing::Options {
                settings: "capture.json".into(),
                data_dir: Some("w".into()),
            })
        );
        for args in [
            vec!["register-crypto-listing"],
            vec!["register-crypto-listing", "--settings"],
            vec!["register-crypto-listing", "--settings", "--data-dir=w"],
            vec!["register-crypto-listing", "--settings="],
            vec!["register-crypto-listing", "--settings=x", "--settings=y"],
            vec![
                "register-crypto-listing",
                "--settings=x",
                "--data-dir=w",
                "--data-dir=z",
            ],
            vec![
                "register-crypto-listing",
                "--settings=x",
                "--from=2025-01-01",
            ],
            vec!["register-crypto-listing", "--settings=x", "--json"],
            vec!["run", "--settings=x"],
        ] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn tw_etf_fetch_is_wired_to_the_strict_bounded_options() {
        let Cli::FetchTwEtf(options) = parse(&[
            "fetch-tw-etf",
            "--settings=tw.json",
            "--from",
            "2025-06-09",
            "--to=2025-06-21",
            "--data-dir",
            "w",
        ])
        .unwrap() else {
            panic!("fetch-tw-etf")
        };
        assert_eq!(options.settings, PathBuf::from("tw.json"));
        assert_eq!(options.data_dir, Some(PathBuf::from("w")));
        assert_eq!(
            options.from,
            chrono::NaiveDate::from_ymd_opt(2025, 6, 9).unwrap()
        );
        assert_eq!(
            options.to,
            chrono::NaiveDate::from_ymd_opt(2025, 6, 21).unwrap()
        );
    }

    /// P07: `fetch` states what it retrieves, and an option that belongs to
    /// it cannot be smuggled into another subcommand.
    #[test]
    fn fetch_states_its_instrument_interval_and_utc_range() {
        use chrono::NaiveDate;
        let parsed = parse(&[
            "fetch",
            "--instrument",
            "crypto:binance:BTCUSDT",
            "--interval=1h",
            "--from",
            "2024-12-30",
            "--to=2025-01-03",
            "--cost-profile",
            "cost-profile-v1",
            "--data-dir",
            "w",
        ])
        .unwrap();
        assert_eq!(
            parsed,
            Cli::Fetch {
                data_dir: Some("w".into()),
                options: FetchOptions {
                    instrument_id: "crypto:binance:BTCUSDT".into(),
                    interval: "1h".into(),
                    from: NaiveDate::from_ymd_opt(2024, 12, 30).unwrap(),
                    to_exclusive: NaiveDate::from_ymd_opt(2025, 1, 3).unwrap(),
                    // The REST tail is on unless it is turned off.
                    allow_rest: true,
                    cost_profile_version: Some("cost-profile-v1".into()),
                },
                json: false,
            }
        );

        let Cli::Fetch { options, json, .. } = parse(&[
            "fetch",
            "--instrument=crypto:binance:ETHUSDT",
            "--interval=1h",
            "--from=2024-07-15",
            "--to=2024-07-16",
            "--no-rest",
            "--json",
        ])
        .unwrap() else {
            panic!("fetch")
        };
        assert!(!options.allow_rest && json && options.cost_profile_version.is_none());

        for (args, expected) in [
            (
                vec![
                    "fetch",
                    "--interval=1h",
                    "--from=2024-07-15",
                    "--to=2024-07-16",
                ],
                "needs --instrument",
            ),
            (
                vec![
                    "fetch",
                    "--instrument=x",
                    "--from=2024-07-15",
                    "--to=2024-07-16",
                ],
                "needs --interval",
            ),
            (
                vec![
                    "fetch",
                    "--instrument=x",
                    "--interval=1h",
                    "--to=2024-07-16",
                ],
                "needs --from",
            ),
            (
                vec![
                    "fetch",
                    "--instrument=x",
                    "--interval=1h",
                    "--from=2024-07-15",
                ],
                "needs --to",
            ),
            (
                vec![
                    "fetch",
                    "--instrument=x",
                    "--interval=1h",
                    "--from=15/07/2024",
                    "--to=2024-07-16",
                ],
                "not a YYYY-MM-DD date",
            ),
            (vec!["fetch", "--instrument"], "needs an instrument id"),
            // A retrieval option without `fetch` is a mistake worth naming.
            (vec!["run", "--instrument=x"], "belong to `fetch`"),
            (vec!["status", "--json"], "belong to `fetch`"),
        ] {
            let error = parse(&args).unwrap_err();
            assert!(error.contains(expected), "{args:?}: {error}");
        }
    }

    // The identifier itself is pinned to the desktop's config in
    // `runtime::boundary_tests` (this file must not name that config).
    #[test]
    fn the_default_data_dir_is_the_platform_data_dir_under_the_identifier() {
        let dir = default_data_dir().expect("a platform data dir");
        assert!(dir.ends_with(APP_IDENTIFIER), "{}", dir.display());
        #[cfg(windows)]
        assert_eq!(
            dir,
            PathBuf::from(std::env::var("APPDATA").unwrap()).join(APP_IDENTIFIER),
            "the CI smoke lane looks under %APPDATA%"
        );
    }

    // ---------- lifecycle, in-process ----------

    fn fresh_dir() -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("aff-service-test-{}-{n}", std::process::id()))
    }

    const TEST_TIMEOUT: Duration = Duration::from_secs(20);

    fn wait_for_manifest(dir: &Path) -> (EndpointManifest, ControlToken) {
        let deadline = Instant::now() + TEST_TIMEOUT;
        loop {
            if let Ok(Some(published)) = control_api::read_endpoint_files(dir) {
                return published;
            }
            assert!(
                Instant::now() < deadline,
                "no endpoint published in {}",
                dir.display()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn fast_options() -> RunOptions {
        RunOptions {
            heartbeat_period: Duration::from_millis(50),
            drain_timeout: Duration::from_secs(5),
        }
    }

    #[test]
    fn run_publishes_an_endpoint_serves_it_and_stop_withdraws_it_and_releases_the_lock() {
        let dir = fresh_dir();
        let _guard = TestDir::at(dir.clone());
        let service = {
            let dir = dir.clone();
            thread::spawn(move || run(&dir, fast_options()))
        };
        let (manifest, token) = wait_for_manifest(&dir);
        assert_eq!(manifest.holder_kind, "service");
        assert_eq!(manifest.epoch, 1);
        assert_eq!(manifest.pid, std::process::id());
        assert_eq!(manifest.service_version, SERVICE_VERSION);
        assert!(
            dir.join(db::DB_FILE_NAME).is_file(),
            "the workspace was created and migrated"
        );

        let client = ControlClient::new(manifest.port, token);
        let info = client.info().unwrap();
        assert_eq!(info["instanceId"], manifest.instance_id);
        assert_eq!(info["workspaceId"], manifest.workspace_id);

        // 雙啟: a second service on the same workspace is refused before it
        // touches anything, with the exit code the operator sees.
        let refused = run(&dir, fast_options()).unwrap_err();
        assert!(matches!(refused, ServiceError::NotOwner(_)), "{refused}");
        assert_eq!(refused.exit_code(), EXIT_NOT_OWNER);
        assert_eq!(
            status(&dir).unwrap().unwrap()["live"]["pid"],
            std::process::id(),
            "status sees the live one"
        );

        assert_eq!(stop(&dir, TEST_TIMEOUT).unwrap(), StopOutcome::Stopped);
        service
            .join()
            .unwrap()
            .expect("run returns Ok after a stop");
        assert_eq!(
            control_api::read_endpoint_files(&dir).unwrap(),
            None,
            "endpoint withdrawn"
        );
        let lock = lease::try_lock_workspace(&dir).expect("lock released");
        drop(lock);
        assert_eq!(stop(&dir, TEST_TIMEOUT).unwrap(), StopOutcome::NotPublished);
        assert_eq!(status(&dir).unwrap(), None);
    }

    #[test]
    fn a_manifest_nobody_answers_is_reported_stale_not_stopped() {
        let dir = fresh_dir();
        let _guard = TestDir::at(dir.clone());
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let dead_port = listener.local_addr().unwrap().port();
        drop(listener);
        let manifest = EndpointManifest {
            manifest_version: MANIFEST_VERSION.into(),
            port: dead_port,
            workspace_id: "w".repeat(32),
            epoch: 1,
            holder_kind: "service".into(),
            instance_id: "i".repeat(32),
            pid: 1,
            service_version: SERVICE_VERSION.into(),
            started_at: "2026-09-17T00:00:00Z".into(),
        };
        control_api::write_endpoint_files(&dir, &manifest, &ControlToken::generate().unwrap())
            .unwrap();
        let outcome = stop(&dir, Duration::from_secs(1)).unwrap();
        assert!(
            matches!(outcome, StopOutcome::Stale(ref reason) if reason.contains("nothing answers")),
            "{outcome:?}"
        );
        let status = status(&dir).unwrap().unwrap();
        assert!(status["live"].is_null());
        assert!(status["reason"].as_str().unwrap().contains("connection"));
        assert!(
            control_api::read_endpoint_files(&dir).unwrap().is_some(),
            "stop does not delete what it did not verify"
        );
    }

    #[test]
    fn review_status_rejects_a_live_endpoint_with_a_different_identity() {
        let dir = fresh_dir();
        let _guard = TestDir::at(dir.clone());
        let service_dir = dir.clone();
        let service = thread::spawn(move || run(&service_dir, fast_options()));
        let (manifest, token) = wait_for_manifest(&dir);
        let mut rejected = Vec::new();
        for field in ["instance", "workspace"] {
            let mut stale = manifest.clone();
            if field == "instance" {
                stale.instance_id = "stale-instance".into();
            } else {
                stale.workspace_id = "stale-workspace".into();
            }
            control_api::write_endpoint_files(&dir, &stale, &token).unwrap();
            let observed = status(&dir).unwrap().unwrap();
            rejected.push(observed["live"].is_null() && observed["reason"].as_str().is_some());
        }
        control_api::write_endpoint_files(&dir, &manifest, &token).unwrap();
        assert_eq!(stop(&dir, TEST_TIMEOUT).unwrap(), StopOutcome::Stopped);
        service.join().unwrap().unwrap();
        assert_eq!(
            rejected,
            vec![true, true],
            "a responsive endpoint is not proof of the published identity"
        );
    }

    #[test]
    fn a_newer_database_stops_the_service_before_it_publishes_anything() {
        let dir = fresh_dir();
        let _guard = TestDir::at(dir.clone());
        {
            let conn = db::open_at(&dir.join(db::DB_FILE_NAME)).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version) VALUES ('0099_from_the_future')",
                [],
            )
            .unwrap();
        }
        let error = run(&dir, fast_options()).unwrap_err();
        assert!(matches!(error, ServiceError::SchemaTooNew(_)), "{error}");
        assert_eq!(error.exit_code(), EXIT_SCHEMA_TOO_NEW);
        assert_eq!(control_api::read_endpoint_files(&dir).unwrap(), None);
    }
}

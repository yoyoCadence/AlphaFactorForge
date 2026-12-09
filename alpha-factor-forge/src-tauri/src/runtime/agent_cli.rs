//! AGENT-API-2 — the in-process agent command line
//! (docs/plans/agent-api-plan-v1.md §2, catalog `command-catalog-v1`).
//!
//! An agent builds `alpha-factor-forge-service` without GUI packages
//! (AGENT-API-1), reads `commands --json` — or `docs/agent-api.md`, rendered
//! from the same catalog and checked by a drift test — and runs
//! `call <command>` against a workspace directory. No long-running service,
//! loopback HTTP, token or desktop is involved: `call` owns the workspace in
//! this process exactly as `run` does (contract §1.2 order, host kind
//! `service`), dispatches ONE `research-command-v1` envelope through the same
//! `Dispatcher` every host uses, waits in the foreground for a run it started
//! or resumed to stop, and releases the workspace. A workspace already owned
//! by the desktop or a running service is refused with exit 2, as `fetch` is.
//!
//! Agent profile (plan §2.4 B5): a discovery or campaign start must carry the
//! frozen default Gate/Score configuration. Only this command line enforces
//! it; the desktop and the loopback API keep their existing behaviour.
//!
//! Exit codes are fixed: 0 success; 1 the command was refused (stdout carries
//! the structured error); 2 the workspace is owned by another host; 3 the
//! workspace schema is newer than this build; 64 usage. Stdout is exactly one
//! JSON document; progress and diagnostics go to stderr.

// Called by the service binary only; the desktop compiles this module unused.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use alpha_factor_forge::discovery_core::config::parse_discovery_config;
use alpha_factor_forge::discovery_core::config::{
    validate_dsl_strategy, validate_params_strategy, ConfigError,
};
use alpha_factor_forge::discovery_core::gate::DEFAULT_GATE_CONFIG;
use alpha_factor_forge::discovery_core::score::DEFAULT_SCORE_CONFIG;
use alpha_factor_forge::discovery_core::split::plan_validation_split;

use super::commands::{
    CommandError, Dispatcher, ErrorCode, InFlightRequests, COMMAND_PROTOCOL_VERSION,
    EVENT_PROTOCOL_VERSION,
};
use super::control_api::random_hex;
use super::open_workspace_with;
use crate::db::repositories::{self, Candle, Dataset, StrategyDef};
use crate::db::{
    self,
    ownership::{HolderKind, HEARTBEAT_PERIOD},
};
use crate::discovery_runner::{DiscoveryEvent, DiscoveryEventSink};
use crate::identity::manual_definition::{MANUAL_DEFINITION_VERSION, ROUNDED_NUMERIC_POLICY};

pub const CATALOG_VERSION: &str = "command-catalog-v1";
/// Where the rendered catalog lives, relative to the repository root.
pub const AGENT_API_DOC: &str = "docs/agent-api.md";

pub const EXIT_OK: i32 = 0;
pub const EXIT_REFUSED: i32 = 1;

/// How long a foreground wait sleeps between progress reads when no runner
/// event arrives; events wake it sooner.
const WAIT_POLL: Duration = Duration::from_millis(500);
/// Core count used only to resolve a config for the B5 comparison.
const PROFILE_PARSE_CORES: f64 = 65_536.0;
/// The longest agent strategy name (UTF-8 characters).
pub const MAX_STRATEGY_NAME: i64 = 200;
/// The most candles one `dataset.candles` page returns.
pub const MAX_CANDLE_PAGE: i64 = 5000;

// ---------- catalog ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// No side effect; not ledgered.
    Read,
    /// Idempotent by `requestId` (P03b): a repeat replays the first outcome.
    Mutating,
    /// Mutating, and `call` waits in the foreground until the run stops.
    LongRunning,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Read => "read",
            Kind::Mutating => "mutating",
            Kind::LongRunning => "long-running",
        }
    }
}

/// Whether the command needs an owned workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Handled by the command line itself; no workspace is opened.
    Catalog,
    /// Handled by the command line with the workspace it owns.
    Host,
    /// A `research-command-v1` command run by the `Dispatcher`.
    Dispatcher,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Catalog => "catalog",
            Scope::Host => "host",
            Scope::Dispatcher => "dispatcher",
        }
    }
}

pub struct Entry {
    pub name: &'static str,
    pub kind: Kind,
    pub scope: Scope,
    pub summary: &'static str,
    pub input_schema: Value,
    pub output_schema: Value,
    pub errors: &'static [&'static str],
    pub boundary: &'static [&'static str],
    pub example_payload: Value,
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn dataset_schema() -> Value {
    object(
        json!({
            "datasetId": { "type": "integer" },
            "exchange": { "type": "string" },
            "symbol": { "type": "string" },
            "interval": { "type": "string" },
            "source": { "type": "string" },
            "startTime": { "type": "integer" },
            "endTime": { "type": "integer" },
            "candleCount": { "type": "integer" },
            "datasetHash": { "type": "string" },
            "agentVisibleBars": { "type": "integer" },
        }),
        &[
            "datasetId",
            "exchange",
            "symbol",
            "interval",
            "source",
            "startTime",
            "endTime",
            "candleCount",
            "datasetHash",
            "agentVisibleBars",
        ],
    )
}

/// How a repeated call behaves.
pub fn idempotency(entry: &Entry) -> &'static str {
    match (entry.kind, entry.scope) {
        (Kind::Read, _) => "none",
        (_, Scope::Dispatcher) => "requestId",
        _ => "content",
    }
}

fn run_id_input() -> Value {
    object(
        json!({ "runId": { "type": "integer", "minimum": 1 } }),
        &["runId"],
    )
}

fn run_id_output() -> Value {
    object(
        json!({ "runId": { "type": "integer", "minimum": 1 } }),
        &["runId"],
    )
}

fn run_snapshot_output() -> Value {
    object(
        json!({
            "run": { "type": ["object", "null"], "description": "Run progress snapshot (status, counts, best strategy), or null." },
            "stateVersion": { "type": "integer" },
        }),
        &["run", "stateVersion"],
    )
}

/// The complete agent catalog, in a fixed order. Every `research-command-v1`
/// whitelist entry appears exactly once (checked by test).
pub fn catalog() -> Vec<Entry> {
    let discovery_config = json!({
        "type": "object",
        "description": "A discovery-config-v1/v2/v3 envelope (docs/discovery-config-contract.md). Agent profile: gateConfig and scoreConfig must equal the frozen defaults.",
    });
    vec![
        Entry {
            name: "commands.list",
            kind: Kind::Read,
            scope: Scope::Catalog,
            summary: "This catalog: every command with its kind, JSON Schemas, errors and boundary rules. Needs no workspace.",
            input_schema: object(json!({}), &[]),
            output_schema: object(
                json!({ "catalogVersion": { "const": CATALOG_VERSION }, "commands": { "type": "array" } }),
                &["catalogVersion", "commands"],
            ),
            errors: &["Validation"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "system.info",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Identity of the opened workspace and the protocol versions this build speaks.",
            input_schema: object(json!({}), &[]),
            output_schema: object(
                json!({
                    "workspaceId": { "type": "string" },
                    "epoch": { "type": "integer" },
                    "holderKind": { "type": "string" },
                    "dataDir": { "type": "string" },
                    "catalogVersion": { "const": CATALOG_VERSION },
                    "commandProtocolVersion": { "const": COMMAND_PROTOCOL_VERSION },
                    "eventProtocolVersion": { "const": EVENT_PROTOCOL_VERSION },
                    "serviceVersion": { "type": "string" },
                }),
                &["workspaceId", "epoch", "holderKind", "dataDir", "catalogVersion", "commandProtocolVersion", "eventProtocolVersion", "serviceVersion"],
            ),
            errors: &["Validation"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "dataset.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Every dataset in the workspace with its content hash and the agent-visible prefix (B2).",
            input_schema: object(json!({}), &[]),
            output_schema: object(json!({ "datasets": { "type": "array", "items": dataset_schema() } }), &["datasets"]),
            errors: &["Busy"],
            boundary: &["B2"],
            example_payload: json!({}),
        },
        Entry {
            name: "dataset.import",
            kind: Kind::Mutating,
            scope: Scope::Host,
            summary: "Import candles as an immutable dataset; the content hash is computed here and the existing quality checks apply. Idempotent by content.",
            input_schema: object(
                json!({
                    "dataset": object(
                        json!({
                            "exchange": { "type": "string", "minLength": 1 },
                            "symbol": { "type": "string", "minLength": 1 },
                            "interval": { "type": "string", "minLength": 1 },
                            "source": { "type": "string" },
                        }),
                        &["exchange", "symbol", "interval", "source"],
                    ),
                    "candles": {
                        "type": "array",
                        "minItems": 1,
                        "items": object(
                            json!({
                                "timestamp": { "type": "integer" },
                                "open": { "type": "number" },
                                "high": { "type": "number" },
                                "low": { "type": "number" },
                                "close": { "type": "number" },
                                "volume": { "type": "number" },
                            }),
                            &["timestamp", "open", "high", "low", "close", "volume"],
                        ),
                    },
                }),
                &["dataset", "candles"],
            ),
            output_schema: dataset_schema(),
            errors: &["Validation", "Busy"],
            boundary: &["B2"],
            example_payload: json!({
                "dataset": { "exchange": "binance", "symbol": "BTCUSDT", "interval": "1h", "source": "agent-file" },
                "candles": [{ "timestamp": 1_704_067_200_000_i64, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1.0 }],
            }),
        },
        Entry {
            name: "dataset.splitPlan",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "The v1 Train/Validation/Test bar ranges of a dataset for an embargo (ranges only, never Test results).",
            input_schema: object(
                json!({
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "embargoBars": { "type": "integer", "minimum": 0, "default": 0 },
                }),
                &["datasetId"],
            ),
            output_schema: object(
                json!({ "plan": { "type": "object" }, "agentVisibleBars": { "type": "integer" } }),
                &["plan", "agentVisibleBars"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B2"],
            example_payload: json!({ "datasetId": 1, "embargoBars": 0 }),
        },
        Entry {
            name: "dataset.candles",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "A page of a dataset's candles by bar index, only inside the agent-visible prefix before any possible Test bar (B2).",
            input_schema: object(
                json!({
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "from": { "type": "integer", "minimum": 0, "default": 0 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_CANDLE_PAGE, "default": MAX_CANDLE_PAGE },
                }),
                &["datasetId"],
            ),
            output_schema: object(
                json!({
                    "candles": { "type": "array" },
                    "from": { "type": "integer" },
                    "nextFrom": { "type": ["integer", "null"] },
                    "agentVisibleBars": { "type": "integer" },
                    "totalBars": { "type": "integer" },
                }),
                &["candles", "from", "nextFrom", "agentVisibleBars", "totalBars"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B2"],
            example_payload: json!({ "datasetId": 1, "from": 0, "limit": 500 }),
        },
        Entry {
            name: "strategy.validate",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it.",
            input_schema: object(
                json!({ "strategy": { "type": "object", "description": "A params strategy (docs/strategy-dsl-contract.md for DSL envelopes)" } }),
                &["strategy"],
            ),
            output_schema: object(
                json!({
                    "valid": { "type": "boolean" },
                    "mode": { "type": ["string", "null"] },
                    "errors": { "type": "array", "items": { "type": "string" } },
                    "strategyHash": { "type": ["string", "null"] },
                }),
                &["valid", "mode", "errors", "strategyHash"],
            ),
            errors: &["Validation"],
            boundary: &["B6"],
            example_payload: json!({ "strategy": { "mode": "params", "...": "the 25 params-strategy keys" } }),
        },
        Entry {
            name: "strategy.save",
            kind: Kind::Mutating,
            scope: Scope::Host,
            summary: "Save a valid params strategy to the library as an agent candidate (source ai, lifecycle candidate). Idempotent by content; an existing identical strategy is returned unchanged.",
            input_schema: object(
                json!({
                    "name": { "type": "string", "minLength": 1, "maxLength": MAX_STRATEGY_NAME },
                    "strategy": { "type": "object", "description": "A params strategy (mode params); code, blocks and DSL are refused (B6)" },
                }),
                &["name", "strategy"],
            ),
            output_schema: object(
                json!({
                    "strategyId": { "type": "integer" },
                    "strategyHash": { "type": "string" },
                    "created": { "type": "boolean" },
                }),
                &["strategyId", "strategyHash", "created"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &["B6"],
            example_payload: json!({ "name": "agent candidate 1", "strategy": { "mode": "params", "...": "the 25 params-strategy keys" } }),
        },
        Entry {
            name: "strategy.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Every library strategy's id, name, type, source, lifecycle and identity (no definitions).",
            input_schema: object(json!({}), &[]),
            output_schema: object(json!({ "strategies": { "type": "array" } }), &["strategies"]),
            errors: &["Busy"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "strategy.get",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "One library strategy with its verified definition.",
            input_schema: object(json!({ "strategyId": { "type": "integer", "minimum": 1 } }), &["strategyId"]),
            output_schema: object(
                json!({
                    "strategyId": { "type": "integer" },
                    "name": { "type": "string" },
                    "type": { "type": "string" },
                    "source": { "type": "string" },
                    "lifecycle": { "type": "string" },
                    "strategyHash": { "type": "string" },
                    "parentStrategyId": { "type": ["integer", "null"] },
                    "definition": { "type": "object" },
                }),
                &["strategyId", "name", "type", "source", "lifecycle", "strategyHash", "parentStrategyId", "definition"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &[],
            example_payload: json!({ "strategyId": 1 }),
        },
        Entry {
            name: "ownership.read",
            kind: Kind::Read,
            scope: Scope::Dispatcher,
            summary: "The workspace ownership row (epoch, holder, heartbeat) and workspace id.",
            input_schema: object(json!({}), &[]),
            output_schema: object(
                json!({ "ownership": { "type": ["object", "null"] }, "workspaceId": { "type": "string" } }),
                &["ownership", "workspaceId"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "events.read",
            kind: Kind::Read,
            scope: Scope::Dispatcher,
            summary: "One page of the committed research event ledger after a cursor (research-event-v1).",
            input_schema: object(
                json!({
                    "afterEventId": { "type": "integer", "minimum": 0, "default": 0 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 500 },
                }),
                &[],
            ),
            output_schema: object(
                json!({
                    "events": { "type": "array" },
                    "lastEventId": { "type": "integer" },
                    "stateVersion": { "type": "integer" },
                    "ledgerGap": {},
                    "ledgerDegraded": { "type": "boolean" },
                }),
                &["events", "lastEventId", "stateVersion", "ledgerGap", "ledgerDegraded"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({ "afterEventId": 0, "limit": 50 }),
        },
        Entry {
            name: "discovery.active",
            kind: Kind::Read,
            scope: Scope::Dispatcher,
            summary: "The active discovery run's progress snapshot, or null when none is active.",
            input_schema: object(json!({}), &[]),
            output_schema: run_snapshot_output(),
            errors: &["Busy"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "discovery.progress",
            kind: Kind::Read,
            scope: Scope::Dispatcher,
            summary: "One run's progress snapshot by id.",
            input_schema: run_id_input(),
            output_schema: run_snapshot_output(),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &[],
            example_payload: json!({ "runId": 1 }),
        },
        Entry {
            name: "discovery.start",
            kind: Kind::LongRunning,
            scope: Scope::Dispatcher,
            summary: "Start a discovery run from a discovery config; waits in the foreground until the run stops.",
            input_schema: discovery_config.clone(),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &["B5"],
            example_payload: json!({ "envelopeVersion": "discovery-config-v1", "...": "see docs/discovery-config-contract.md" }),
        },
        Entry {
            name: "discovery.pause",
            kind: Kind::Mutating,
            scope: Scope::Dispatcher,
            summary: "Pause a run at its next checkpoint.",
            input_schema: run_id_input(),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &[],
            example_payload: json!({ "runId": 1 }),
        },
        Entry {
            name: "discovery.resume",
            kind: Kind::LongRunning,
            scope: Scope::Dispatcher,
            summary: "Resume a paused run; waits in the foreground until it stops again.",
            input_schema: run_id_input(),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &[],
            example_payload: json!({ "runId": 1 }),
        },
        Entry {
            name: "discovery.cancel",
            kind: Kind::Mutating,
            scope: Scope::Dispatcher,
            summary: "Cancel a run; completed results are kept.",
            input_schema: run_id_input(),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &[],
            example_payload: json!({ "runId": 1 }),
        },
        Entry {
            name: "campaign.freeze",
            kind: Kind::Mutating,
            scope: Scope::Dispatcher,
            summary: "Validate and store a research campaign declaration; returns its content id.",
            input_schema: object(
                json!({ "declaration": { "type": "object", "description": "docs/research-campaign-declaration-v1.md" } }),
                &["declaration"],
            ),
            output_schema: object(json!({ "campaignId": { "type": "string" } }), &["campaignId"]),
            errors: &["Validation", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &[],
            example_payload: json!({ "declaration": { "...": "see docs/research-campaign-declaration-v1.md" } }),
        },
        Entry {
            name: "campaign.start",
            kind: Kind::LongRunning,
            scope: Scope::Dispatcher,
            summary: "Start discovery for one instrument of a frozen campaign; waits in the foreground until the run stops.",
            input_schema: object(
                json!({
                    "config": discovery_config,
                    "campaignId": { "type": "string" },
                    "instrumentId": { "type": "string" },
                }),
                &["config", "campaignId", "instrumentId"],
            ),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &["B5"],
            example_payload: json!({ "config": { "...": "discovery config" }, "campaignId": "<64 hex>", "instrumentId": "crypto:binance:BTCUSDT" }),
        },
    ]
}

pub fn find(name: &str) -> Option<Entry> {
    catalog().into_iter().find(|entry| entry.name == name)
}

pub fn catalog_json() -> Value {
    let commands: Vec<Value> = catalog()
        .into_iter()
        .map(|e| {
            json!({
                "name": e.name,
                "kind": e.kind.as_str(),
                "scope": e.scope.as_str(),
                "idempotency": idempotency(&e),
                "summary": e.summary,
                "inputSchema": e.input_schema,
                "outputSchema": e.output_schema,
                "errors": e.errors,
                "boundary": e.boundary,
                "examplePayload": e.example_payload,
            })
        })
        .collect();
    json!({ "catalogVersion": CATALOG_VERSION, "commands": commands })
}

// ---------- agent profile ----------

/// B5: an agent start must use the frozen default Gate/Score configuration.
/// The runner's own parser resolves the config, so no second interpretation
/// of the envelope exists; anything it refuses is left for the dispatcher.
pub fn check_agent_profile(command: &str, payload: &Value) -> Result<(), CommandError> {
    let config = match command {
        "discovery.start" => payload,
        "campaign.start" => match payload.get("config") {
            Some(config) => config,
            None => return Ok(()),
        },
        _ => return Ok(()),
    };
    // `maxConcurrency` is the only rule that depends on the core count, so a
    // ceiling no machine reaches accepts every config the runner accepts.
    let Ok(resolved) = parse_discovery_config(config, PROFILE_PARSE_CORES) else {
        return Ok(());
    };
    if resolved.gate_config != DEFAULT_GATE_CONFIG || resolved.score_config != DEFAULT_SCORE_CONFIG
    {
        return Err(CommandError::new(
            ErrorCode::Validation,
            "agent profile (B5): gateConfig and scoreConfig must equal the frozen defaults",
            false,
        ));
    }
    Ok(())
}

// ---------- the call host ----------

/// Wakes a foreground wait whenever the runner emits an event.
#[derive(Default)]
struct WakeSink {
    events: Mutex<u64>,
    changed: Condvar,
}

impl DiscoveryEventSink for WakeSink {
    fn emit(&self, _event: &DiscoveryEvent) -> Result<(), String> {
        let mut events = self
            .events
            .lock()
            .map_err(|_| "wake sink poisoned".to_string())?;
        *events += 1;
        self.changed.notify_all();
        Ok(())
    }
}

impl WakeSink {
    fn wait(&self, seen: u64) -> u64 {
        let Ok(events) = self.events.lock() else {
            return seen;
        };
        if *events != seen {
            return *events;
        }
        match self.changed.wait_timeout(events, WAIT_POLL) {
            Ok((events, _)) => *events,
            Err(_) => seen,
        }
    }
}

/// What one `call` produced: the stdout document and the exit code.
pub struct CallOutput {
    pub document: Value,
    pub exit_code: i32,
}

fn refused(error: CommandError, request_id: Option<&str>) -> CallOutput {
    let mut document = json!({ "error": error });
    if let Some(id) = request_id {
        document["requestId"] = json!(id);
    }
    CallOutput {
        document,
        exit_code: EXIT_REFUSED,
    }
}

fn terminal(status: &str) -> bool {
    matches!(status, "paused" | "completed" | "failed" | "cancelled")
}

/// Run one catalog command. `open_workspace` errors (another owner, a newer
/// schema) are returned to the caller, which maps them to exit codes.
pub fn call(
    data_dir: &Path,
    command: &str,
    payload_text: &str,
    request_id: Option<String>,
    progress: &mut dyn Write,
) -> Result<CallOutput, crate::error::AppError> {
    // The text is kept: strategy definitions must read every number from the
    // caller's own token with the rounded policy, not from a lossy re-parse.
    let payload: Value = match serde_json::from_str(payload_text) {
        Ok(payload) => payload,
        Err(error) => {
            return Ok(refused(
                validation(format!("payload is not valid JSON: {error}")),
                None,
            ))
        }
    };
    let Some(entry) = find(command) else {
        return Ok(refused(
            CommandError::new(
                ErrorCode::Validation,
                format!("unknown command: {command} (see `commands --json`)"),
                false,
            ),
            None,
        ));
    };
    if !payload.is_object() {
        return Ok(refused(
            CommandError::new(
                ErrorCode::Validation,
                "payload must be a JSON object",
                false,
            ),
            None,
        ));
    }
    if entry.scope == Scope::Catalog {
        return Ok(CallOutput {
            document: json!({ "result": catalog_json() }),
            exit_code: EXIT_OK,
        });
    }
    if let Err(error) = check_agent_profile(command, &payload) {
        return Ok(refused(error, None));
    }

    let workspace = open_workspace_with(
        &data_dir.join(db::DB_FILE_NAME),
        HolderKind::Service,
        HEARTBEAT_PERIOD,
    )?;
    let wake = Arc::new(WakeSink::default());
    let dispatcher = Dispatcher::new(
        workspace.db.clone(),
        workspace.discovery.clone(),
        workspace.ownership.epoch,
        workspace.workspace_id.clone(),
        wake.clone(),
        Arc::new(InFlightRequests::default()),
    );
    if entry.scope == Scope::Host && command != "system.info" {
        let result = {
            let mut conn = workspace
                .db
                .lock()
                .map_err(|_| crate::error::AppError::Other("db lock poisoned".into()))?;
            host_command(&mut conn, command, &payload, payload_text)
        };
        return Ok(match result {
            Ok(result) => CallOutput {
                document: json!({ "result": result }),
                exit_code: EXIT_OK,
            },
            Err(error) => refused(error, None),
        });
    }
    if entry.scope == Scope::Host {
        let info = json!({
            "workspaceId": workspace.workspace_id,
            "epoch": workspace.ownership.epoch,
            "holderKind": workspace.ownership.kind.as_str(),
            "dataDir": data_dir.display().to_string(),
            "catalogVersion": CATALOG_VERSION,
            "commandProtocolVersion": COMMAND_PROTOCOL_VERSION,
            "eventProtocolVersion": EVENT_PROTOCOL_VERSION,
            "serviceVersion": env!("CARGO_PKG_VERSION"),
        });
        return Ok(CallOutput {
            document: json!({ "result": info }),
            exit_code: EXIT_OK,
        });
    }

    let request_id = match request_id {
        Some(id) => id,
        None => random_hex(16)
            .map_err(|error| crate::error::AppError::Other(format!("os randomness: {error}")))?,
    };
    let envelope = |command: &str, payload: Value, request_id: &str| {
        json!({
            "protocolVersion": COMMAND_PROTOCOL_VERSION,
            "workspaceId": workspace.workspace_id,
            "requestId": request_id,
            "command": command,
            "payload": payload,
        })
    };
    let result = match dispatcher.dispatch(envelope(command, payload, &request_id)) {
        Ok(result) => result,
        Err(error) => {
            return Ok(refused(
                error,
                (entry.kind != Kind::Read).then_some(request_id.as_str()),
            ))
        }
    };
    let mut document = json!({ "result": result });
    if entry.kind != Kind::Read {
        document["requestId"] = json!(request_id);
    }
    if entry.kind == Kind::LongRunning {
        let run_id = document["result"]["runId"].as_i64().unwrap_or(0);
        let mut seen = 0;
        let mut last_line = String::new();
        let finished = loop {
            let snapshot = match dispatcher.dispatch(envelope(
                "discovery.progress",
                json!({ "runId": run_id }),
                "progress",
            )) {
                Ok(snapshot) => snapshot,
                Err(error) => return Ok(refused(error, Some(request_id.as_str()))),
            };
            let status = snapshot["run"]["status"].as_str().unwrap_or("").to_owned();
            let line = format!("run {run_id}: {status} {}", snapshot["run"]["counts"]);
            if line != last_line {
                let _ = writeln!(progress, "{line}");
                last_line = line;
            }
            // A terminal status is committed before the run's coordinator
            // exits; release only once it is gone, as the service's drain does.
            let coordinator_alive = workspace
                .discovery
                .active_coordinator_run_ids()
                .map(|ids| ids.contains(&run_id))
                .unwrap_or(true);
            if terminal(&status) && !coordinator_alive {
                break snapshot["run"].clone();
            }
            if workspace.ownership.lost() {
                return Ok(refused(
                    CommandError::new(
                        ErrorCode::StaleOwner,
                        "workspace ownership was lost while waiting",
                        false,
                    ),
                    Some(request_id.as_str()),
                ));
            }
            seen = wake.wait(seen);
        };
        document["finalRun"] = finished;
    }
    drop(dispatcher);
    drop(workspace);
    Ok(CallOutput {
        document,
        exit_code: EXIT_OK,
    })
}

/// The data directory `call` uses when `--data-dir` is absent: the same
/// resolution as `run` (AFF_DATA_DIR, then the platform directory).
pub fn resolve(data_dir: Option<PathBuf>) -> Option<PathBuf> {
    data_dir.or_else(super::service::default_data_dir)
}

// ---------- dataset commands (B2) ----------

/// B2: the bars an agent may read. Test always ends the series and its start
/// never moves earlier as the embargo grows, so the Test range at embargo 0
/// starts earliest; everything before it is never Test under any embargo.
/// Fewer than five bars cannot be split at all and expose nothing.
pub fn agent_visible_bars(total_bars: i64) -> i64 {
    plan_validation_split(total_bars, 0).map_or(0, |plan| plan.test.from)
}

fn validation(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::Validation, message, false)
}

fn positive_id(payload: &Value, key: &str) -> Result<i64, CommandError> {
    payload
        .get(key)
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| validation(format!("payload.{key} must be a positive integer")))
}

fn optional_integer(
    payload: &Value,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, CommandError> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_i64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| {
                validation(format!(
                    "payload.{key} must be an integer in [{min}, {max}]"
                ))
            }),
    }
}

fn only_keys(payload: &Value, keys: &[&str]) -> Result<(), CommandError> {
    match payload.as_object() {
        Some(object) => match object.keys().find(|key| !keys.contains(&key.as_str())) {
            Some(key) => Err(validation(format!("unknown payload key: {key}"))),
            None => Ok(()),
        },
        None => Err(validation("payload must be a JSON object")),
    }
}

fn dataset_json(dataset: &Dataset) -> Value {
    json!({
        "datasetId": dataset.id,
        "exchange": dataset.exchange,
        "symbol": dataset.symbol,
        "interval": dataset.interval,
        "source": dataset.source,
        "startTime": dataset.start_time,
        "endTime": dataset.end_time,
        "candleCount": dataset.candle_count,
        "datasetHash": dataset.dataset_hash,
        "agentVisibleBars": agent_visible_bars(dataset.candle_count),
    })
}

fn find_dataset(conn: &rusqlite::Connection, dataset_id: i64) -> Result<Dataset, CommandError> {
    repositories::list_datasets(conn)
        .map_err(CommandError::from)?
        .into_iter()
        .find(|dataset| dataset.id == Some(dataset_id))
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::NotFound,
                format!("dataset {dataset_id} not found"),
                false,
            )
        })
}

fn host_command(
    conn: &mut rusqlite::Connection,
    command: &str,
    payload: &Value,
    payload_text: &str,
) -> Result<Value, CommandError> {
    match command {
        "dataset.list" => {
            only_keys(payload, &[])?;
            let datasets = repositories::list_datasets(conn).map_err(CommandError::from)?;
            Ok(json!({ "datasets": datasets.iter().map(dataset_json).collect::<Vec<_>>() }))
        }
        "dataset.import" => {
            only_keys(payload, &["dataset", "candles"])?;
            let meta = payload
                .get("dataset")
                .ok_or_else(|| validation("payload.dataset is required"))?;
            only_keys(meta, &["exchange", "symbol", "interval", "source"])?;
            let text = |key: &str| {
                meta.get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| validation(format!("payload.dataset.{key} must be a string")))
            };
            let candles: Vec<Candle> =
                serde_json::from_value(payload.get("candles").cloned().unwrap_or(Value::Null))
                    .map_err(|error| validation(format!("payload.candles: {error}")))?;
            let normalized =
                crate::identity::normalize_dataset_candles(&candles).map_err(CommandError::from)?;
            let first = normalized.first().map(|c| c.timestamp).unwrap_or_default();
            let last = normalized.last().map(|c| c.timestamp).unwrap_or_default();
            let mut dataset = Dataset {
                id: None,
                exchange: text("exchange")?,
                symbol: text("symbol")?,
                interval: text("interval")?,
                start_time: first,
                end_time: last,
                candle_count: normalized.len() as i64,
                source: text("source")?,
                dataset_hash: String::new(),
            };
            dataset.dataset_hash = crate::identity::dataset_content_hash(&dataset, &normalized)
                .map_err(CommandError::from)?;
            let id = repositories::import_dataset_with_candles(conn, &dataset, &normalized)
                .map_err(CommandError::from)?;
            dataset.id = Some(id);
            Ok(dataset_json(&dataset))
        }
        "dataset.splitPlan" => {
            only_keys(payload, &["datasetId", "embargoBars"])?;
            let dataset = find_dataset(conn, positive_id(payload, "datasetId")?)?;
            let embargo = optional_integer(payload, "embargoBars", 0, 0, dataset.candle_count)?;
            let plan = plan_validation_split(dataset.candle_count, embargo)
                .map_err(|error| validation(error.0))?;
            Ok(
                json!({ "plan": plan, "agentVisibleBars": agent_visible_bars(dataset.candle_count) }),
            )
        }
        "dataset.candles" => {
            only_keys(payload, &["datasetId", "from", "limit"])?;
            let dataset = find_dataset(conn, positive_id(payload, "datasetId")?)?;
            let visible = agent_visible_bars(dataset.candle_count);
            let from = optional_integer(payload, "from", 0, 0, i64::MAX)?;
            let limit = optional_integer(payload, "limit", MAX_CANDLE_PAGE, 1, MAX_CANDLE_PAGE)?;
            let take = (visible - from).clamp(0, limit);
            let candles = if take == 0 {
                Vec::new()
            } else {
                let mut statement = conn
                    .prepare(
                        "SELECT timestamp, open, high, low, close, volume FROM candles
                          WHERE dataset_id = ?1 ORDER BY timestamp LIMIT ?2 OFFSET ?3",
                    )
                    .map_err(|error| CommandError::from(crate::error::AppError::from(error)))?;
                let rows = statement
                    .query_map(rusqlite::params![dataset.id, take, from], |row| {
                        Ok(json!({
                            "timestamp": row.get::<_, i64>(0)?,
                            "open": row.get::<_, f64>(1)?,
                            "high": row.get::<_, f64>(2)?,
                            "low": row.get::<_, f64>(3)?,
                            "close": row.get::<_, f64>(4)?,
                            "volume": row.get::<_, f64>(5)?,
                        }))
                    })
                    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                    .map_err(|error| CommandError::from(crate::error::AppError::from(error)))?;
                rows
            };
            let next = from + take;
            Ok(json!({
                "candles": candles,
                "from": from,
                "nextFrom": if take > 0 && next < visible { json!(next) } else { Value::Null },
                "agentVisibleBars": visible,
                "totalBars": dataset.candle_count,
            }))
        }
        "strategy.validate" => {
            only_keys(payload, &["strategy"])?;
            let strategy = payload
                .get("strategy")
                .ok_or_else(|| validation("payload.strategy is required"))?;
            Ok(validate_strategy(
                strategy,
                &raw_member(payload_text, "strategy")?,
            ))
        }
        "strategy.save" => {
            only_keys(payload, &["name", "strategy"])?;
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| {
                    !name.trim().is_empty() && name.chars().count() as i64 <= MAX_STRATEGY_NAME
                })
                .ok_or_else(|| {
                    validation(format!(
                        "payload.name must be 1..{MAX_STRATEGY_NAME} characters"
                    ))
                })?;
            let strategy = payload
                .get("strategy")
                .ok_or_else(|| validation("payload.strategy is required"))?;
            let raw = raw_member(payload_text, "strategy")?;
            let checked = validate_strategy(strategy, &raw);
            if checked["mode"] != "params" {
                return Err(validation(
                    "agent profile (B6): only params strategies can be saved",
                ));
            }
            if checked["valid"] != true {
                return Err(validation(format!(
                    "strategy is invalid: {}",
                    checked["errors"]
                )));
            }
            let (definition_json, hash) = params_definition(&raw)?;
            let existing = repositories::list_strategies(conn)
                .map_err(CommandError::from)?
                .into_iter()
                .find(|row| row.strategy_hash == hash);
            if let Some(existing) = existing {
                // Never rename or relabel an existing row (it may be a person's).
                return Ok(
                    json!({ "strategyId": existing.id, "strategyHash": hash, "created": false }),
                );
            }
            let row = StrategyDef {
                id: None,
                name: name.to_owned(),
                kind: "params".into(),
                dsl_json: None,
                original_definition_json: definition_json,
                param_schema_json: None,
                source: "ai".into(),
                ai_prompt_hash: None,
                strategy_hash: hash.clone(),
                lifecycle: "candidate".into(),
                parent_strategy_id: None,
            };
            let id =
                repositories::insert_verified_strategy(conn, &row).map_err(CommandError::from)?;
            Ok(json!({ "strategyId": id, "strategyHash": hash, "created": true }))
        }
        "strategy.list" => {
            only_keys(payload, &[])?;
            let rows = repositories::list_strategies(conn).map_err(CommandError::from)?;
            Ok(json!({
                "strategies": rows.iter().map(|row| json!({
                    "strategyId": row.id,
                    "name": row.name,
                    "type": row.kind,
                    "source": row.source,
                    "lifecycle": row.lifecycle,
                    "strategyHash": row.strategy_hash,
                })).collect::<Vec<_>>(),
            }))
        }
        "strategy.get" => {
            only_keys(payload, &["strategyId"])?;
            let id = positive_id(payload, "strategyId")?;
            let row = repositories::get_strategy_by_id(conn, id).map_err(CommandError::from)?;
            let (_, definition) =
                crate::identity::verified_strategy_definition(&row).map_err(CommandError::from)?;
            Ok(json!({
                "strategyId": row.id,
                "name": row.name,
                "type": row.kind,
                "source": row.source,
                "lifecycle": row.lifecycle,
                "strategyHash": row.strategy_hash,
                "parentStrategyId": row.parent_strategy_id,
                "definition": definition,
            }))
        }
        other => Err(validation(format!("{other} is not a workspace command"))),
    }
}

// ---------- strategy commands (B6) ----------

/// One member of the payload object, as the caller's exact JSON text.
fn raw_member(payload_text: &str, key: &str) -> Result<String, CommandError> {
    let members: std::collections::BTreeMap<String, Box<serde_json::value::RawValue>> =
        serde_json::from_str(payload_text).map_err(|error| validation(error.to_string()))?;
    members
        .get(key)
        .map(|raw| raw.get().to_owned())
        .ok_or_else(|| validation(format!("payload.{key} is required")))
}

/// The engine's own admission rules; never an error, so an agent can iterate.
/// `raw` is the strategy's own JSON text: a params strategy is checked as the
/// definition the library would store, numbers read with the rounded policy.
fn validate_strategy(strategy: &Value, raw: &str) -> Value {
    let mode = strategy.get("mode").and_then(Value::as_str);
    let checked = match mode {
        Some("params") => match marked_definition(raw) {
            Ok((text, mut definition)) => {
                if let Some(object) = definition.as_object_mut() {
                    object.remove("definitionVersion");
                    object.remove("numericPolicy");
                }
                validate_params_strategy(&definition).and_then(|()| {
                    strategy_hash(&text)
                        .map(Some)
                        .map_err(|error| ConfigError(error.message))
                })
            }
            Err(error) => Err(ConfigError(error.message)),
        },
        Some("dsl") => validate_dsl_strategy(strategy).map(|()| None),
        Some(other) => Err(ConfigError(format!(
            "strategy.mode {other} is not available to agents (B6: params or dsl only)"
        ))),
        None => Err(ConfigError("strategy.mode must be a string".into())),
    };
    match checked {
        Ok(hash) => json!({ "valid": true, "mode": mode, "errors": [], "strategyHash": hash }),
        Err(error) => {
            json!({ "valid": false, "mode": mode, "errors": [error.0], "strategyHash": null })
        }
    }
}

/// The library definition document: the caller's own strategy JSON text with
/// the desktop's manual-definition markers inserted in front, so every number
/// keeps its original token and is read with the rounded policy (never through
/// serde_json's default, not-always-correctly-rounded float parse). A strategy
/// that carries its own markers is refused: the rounded parser rejects the
/// duplicate key, or the header rejects a different policy.
fn marked_definition(raw_strategy: &str) -> Result<(String, Value), CommandError> {
    let inner = raw_strategy
        .trim()
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'))
        .ok_or_else(|| validation("payload.strategy must be a JSON object"))?;
    let markers = format!(
        "\"definitionVersion\":\"{MANUAL_DEFINITION_VERSION}\",\"numericPolicy\":\"{ROUNDED_NUMERIC_POLICY}\""
    );
    let text = if inner.trim().is_empty() {
        format!("{{{markers}}}")
    } else {
        format!("{{{markers},{inner}}}")
    };
    let (policy, definition) = crate::identity::manual_definition::parse_definition_json(&text)
        .map_err(CommandError::from)?;
    if policy != crate::identity::manual_definition::DefinitionPolicy::Rounded {
        return Err(validation(
            "strategy must not declare its own numeric policy",
        ));
    }
    Ok((text, definition))
}

/// The marked definition text and its strategy-v2 identity.
fn params_definition(raw_strategy: &str) -> Result<(String, String), CommandError> {
    let (text, _) = marked_definition(raw_strategy)?;
    let hash = strategy_hash(&text)?;
    Ok((text, hash))
}

/// The strategy-v2 identity, composed from `identity`'s public pieces
/// (definition parser, canonical encoder, version). `src/identity.rs` is a
/// frozen source pin of the market conformance fixtures and must not change,
/// so its private composition is mirrored here; a parity test compares the
/// two, and `insert_verified_strategy` re-verifies every save with the
/// original, so a divergence could only ever refuse, never store.
fn strategy_hash(definition_json: &str) -> Result<String, CommandError> {
    use sha2::{Digest, Sha256};
    let (_, definition) =
        crate::identity::manual_definition::parse_definition_json(definition_json)
            .map_err(CommandError::from)?;
    let object = definition
        .as_object()
        .ok_or_else(|| validation("strategy definition must be a JSON object"))?;
    let numeric = |key: &str| {
        object
            .get(key)
            .filter(|value| value.as_f64().is_some_and(f64::is_finite))
            .cloned()
            .ok_or_else(|| validation(format!("strategy {key} must be a finite number")))
    };
    let payload = json!({
        "definition": definition,
        "execModel": { "feePct": numeric("feePct")?, "slippagePct": numeric("slipPct")? },
    });
    let encoded = crate::identity::canonical_bytes(&payload).map_err(CommandError::from)?;
    let mut hasher = Sha256::new();
    hasher.update(crate::identity::STRATEGY_HASH_VERSION.as_bytes());
    hasher.update([0]);
    hasher.update(&encoded);
    Ok(format!(
        "{}:{}",
        crate::identity::STRATEGY_HASH_VERSION,
        hex::encode(hasher.finalize())
    ))
}

// ---------- docs/agent-api.md ----------

/// The complete agent API document. `docs/agent-api.md` must equal this
/// (drift test); regenerate with
/// `AFF_WRITE_AGENT_API_DOC=1 cargo test agent_api_doc_matches_the_catalog`.
pub fn render_markdown() -> String {
    let mut out = String::new();
    out.push_str("<!-- Generated from runtime/agent_cli.rs (command-catalog-v1). Do not edit by hand:\n     AFF_WRITE_AGENT_API_DOC=1 cargo test agent_api_doc_matches_the_catalog -->\n");
    out.push_str("# AlphaFactorForge agent API (`command-catalog-v1`)\n\n");
    out.push_str("Agents call research functions through one command line instead of driving the UI or reading the source. ");
    out.push_str("Everything runs in the agent's own environment: no desktop, long-running service or network endpoint is needed. ");
    out.push_str(
        "Plan and decisions: [`docs/plans/agent-api-plan-v1.md`](plans/agent-api-plan-v1.md).\n\n",
    );
    out.push_str("## Build (no GUI packages needed)\n\n```bash\ncd alpha-factor-forge/src-tauri\ncargo build --locked --no-default-features --bin alpha-factor-forge-service\n```\n\n");
    out.push_str(
        "The binary is `target/debug/alpha-factor-forge-service` (`.exe` on Windows).\n\n",
    );
    out.push_str("## Use\n\n```bash\nalpha-factor-forge-service commands --json\nalpha-factor-forge-service call <command> --data-dir <workspace> [--payload '<json>' | --payload-file <file>] [--request-id <id>]\n```\n\n");
    out.push_str("- `--data-dir` is the workspace directory (created on first use; defaults to `AFF_DATA_DIR`, then the desktop's data directory). ");
    out.push_str("Every workspace of one user shares the trial registry at `<local data dir>/com.alphafactorforge.trial-ledger` (Linux: `~/.local/share/…`), outside any workspace; keep it for durable trial counts.\n");
    out.push_str("- Each `call` owns the workspace for that one command and releases it. It is refused (exit 2) while the desktop or a service owns the same workspace.\n");
    out.push_str("- Stdout is exactly one JSON document: `{\"result\": …}` or `{\"error\": {\"code\", \"message\", \"retryable\"}}`. Each command declares its `idempotency`: `requestId` commands return `requestId`, and repeating a call with the same `--request-id` replays the first outcome instead of acting twice; `content` commands (`dataset.import`) return the same result for the same content.\n");
    out.push_str("- Long-running commands wait in the foreground until the run is paused, completed, failed or cancelled and its coordinator has exited, print progress lines to stderr, and add the final snapshot as `finalRun`. An interrupted run is paused on the next open and can be continued with `discovery.resume`.\n");
    out.push_str("- Exit codes: 0 success; 1 refused (see `error.code`); 2 workspace owned by another host (`error.code` `NotOwner`, retryable once it is released); 3 workspace schema newer than this build; 64 usage. Every exit prints the JSON document.\n\n");
    out.push_str("## Boundary rules\n\n");
    out.push_str("- **B2**: candles are readable only before the earliest bar that can ever be Test (`agentVisibleBars`, the Test start at embargo 0). Split plans expose bar ranges, never Test results.\n");
    out.push_str("- **B6**: agents save only params strategies, as `source` `ai` and `lifecycle` `candidate`; code, blocks and DSL library saves are refused, and an identical existing strategy is never renamed or relabelled.\n");
    out.push_str("- **B5**: a discovery or campaign start must carry the frozen default `gateConfig`/`scoreConfig`. Agents cannot tune the gate.\n");
    out.push_str("- Not offered: shell, SQL, file paths inside the API, live trading, API keys, Test-segment results.\n\n");
    out.push_str("## Commands\n\n| Command | Kind | Summary |\n| --- | --- | --- |\n");
    for e in catalog() {
        out.push_str(&format!(
            "| `{}` | {} | {} |\n",
            e.name,
            e.kind.as_str(),
            e.summary
        ));
    }
    for e in catalog() {
        out.push_str(&format!("\n### `{}`\n\n", e.name));
        out.push_str(&format!(
            "{} Kind: {}. Idempotency: {}. Errors: {}.",
            e.summary,
            e.kind.as_str(),
            idempotency(&e),
            e.errors.join(", ")
        ));
        if !e.boundary.is_empty() {
            out.push_str(&format!(" Boundary: {}.", e.boundary.join(", ")));
        }
        out.push_str("\n\nInput schema:\n\n```json\n");
        out.push_str(&serde_json::to_string_pretty(&e.input_schema).unwrap_or_default());
        out.push_str("\n```\n\nOutput (`result`) schema:\n\n```json\n");
        out.push_str(&serde_json::to_string_pretty(&e.output_schema).unwrap_or_default());
        out.push_str("\n```\n\nExample:\n\n```bash\n");
        out.push_str(&format!(
            "alpha-factor-forge-service call {} --data-dir ./workspace --payload '{}'\n```\n",
            e.name,
            serde_json::to_string(&e.example_payload).unwrap_or_default()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::commands::Command;
    use crate::runtime::service::{parse_args, CallArgs, CallPayload, Cli};

    #[test]
    fn the_catalog_covers_every_dispatcher_command_exactly_once() {
        let entries = catalog();
        let mut names: Vec<&str> = entries.iter().map(|e| e.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), entries.len(), "unique names");
        for command in Command::ALL {
            let entry = entries
                .iter()
                .find(|e| e.name == command.name())
                .unwrap_or_else(|| panic!("{} missing", command.name()));
            assert_eq!(entry.scope, Scope::Dispatcher, "{}", entry.name);
            assert_eq!(
                entry.kind != Kind::Read,
                command.mutates(),
                "{}: kind matches the ledger rule",
                entry.name
            );
        }
        let dispatcher = entries
            .iter()
            .filter(|e| e.scope == Scope::Dispatcher)
            .count();
        assert_eq!(
            dispatcher,
            Command::ALL.len(),
            "no catalog-only dispatcher command"
        );
        let long: Vec<&str> = entries
            .iter()
            .filter(|e| e.kind == Kind::LongRunning)
            .map(|e| e.name)
            .collect();
        assert_eq!(
            long,
            ["discovery.start", "discovery.resume", "campaign.start"]
        );
        let b5: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B5"))
            .map(|e| e.name)
            .collect();
        assert_eq!(b5, ["discovery.start", "campaign.start"]);
    }

    #[test]
    fn every_schema_is_an_object_and_closed_unless_it_is_a_named_contract() {
        for entry in catalog() {
            for (which, schema) in [
                ("input", &entry.input_schema),
                ("output", &entry.output_schema),
            ] {
                assert_eq!(schema["type"], "object", "{} {which}", entry.name);
                let closed = schema["additionalProperties"] == false;
                let contract = schema["description"]
                    .as_str()
                    .is_some_and(|d| d.contains("docs/"));
                assert!(
                    closed || contract,
                    "{} {which} must be closed or name its contract",
                    entry.name
                );
            }
            assert!(entry.example_payload.is_object(), "{}", entry.name);
        }
        assert_eq!(catalog_json()["catalogVersion"], CATALOG_VERSION);
    }

    #[test]
    fn the_test_start_never_moves_earlier_as_the_embargo_grows() {
        // B2's premise, exhaustively for small series: the embargo-0 Test start
        // is the earliest Test bar under every embargo, so the prefix before it
        // is never Test.
        for total in 0..5 {
            assert_eq!(agent_visible_bars(total), 0, "{total} bars cannot be split");
        }
        for total in 5..=400_i64 {
            let visible = agent_visible_bars(total);
            assert_eq!(visible, plan_validation_split(total, 0).unwrap().test.from);
            for embargo in 0..=(total - 5) / 2 {
                let plan = plan_validation_split(total, embargo).unwrap();
                assert!(plan.test.from >= visible, "total {total} embargo {embargo}");
                assert_eq!(plan.test.to, total - 1, "Test always ends the series");
            }
        }
    }

    #[test]
    fn host_writes_are_content_idempotent_and_reads_have_none() {
        let entries = catalog();
        let of = |name: &str| idempotency(entries.iter().find(|e| e.name == name).unwrap());
        assert_eq!(of("dataset.import"), "content");
        assert_eq!(of("discovery.start"), "requestId");
        assert_eq!(of("dataset.candles"), "none");
        assert_eq!(of("strategy.save"), "content");
        let b6: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B6"))
            .map(|e| e.name)
            .collect();
        assert_eq!(b6, ["strategy.validate", "strategy.save"]);
        let b2: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B2"))
            .map(|e| e.name)
            .collect();
        assert_eq!(
            b2,
            [
                "dataset.list",
                "dataset.import",
                "dataset.splitPlan",
                "dataset.candles"
            ]
        );
    }

    #[test]
    fn the_mirrored_strategy_identity_equals_the_frozen_original() {
        let base: Value = serde_json::from_str(
            r#"{"mode":"params","fastMA":10,"slowMA":30,"feePct":0.05,"slipPct":0.02,"x":[1,2.5,-0.0,1e-7]}"#,
        )
        .unwrap();
        for (fee, slip) in [
            (json!(0.05), json!(0.02)),
            (json!(0), json!(0)),
            (json!(1e-9), json!(100)),
            (json!(0.1), json!(0.30000000000000004)),
        ] {
            let mut strategy = base.clone();
            strategy["feePct"] = fee;
            strategy["slipPct"] = slip;
            let (text, hash) = params_definition(&strategy.to_string()).unwrap();
            assert_eq!(
                hash,
                crate::identity::strategy_hash_from_definition_json(&text).unwrap(),
                "{text}"
            );
        }
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove("slipPct");
        assert!(params_definition(&missing.to_string()).is_err());
    }

    #[test]
    fn agent_api_doc_matches_the_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(AGENT_API_DOC);
        let expected = render_markdown();
        if std::env::var_os("AFF_WRITE_AGENT_API_DOC").is_some() {
            std::fs::write(&path, &expected).unwrap();
        }
        let actual = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| {
                panic!(
                    "{}: {e}; regenerate with AFF_WRITE_AGENT_API_DOC=1",
                    path.display()
                )
            })
            .replace("\r\n", "\n");
        assert_eq!(actual, expected, "docs/agent-api.md drifted; regenerate with AFF_WRITE_AGENT_API_DOC=1 cargo test agent_api_doc_matches_the_catalog");
    }

    #[test]
    fn call_and_commands_parse_their_arguments() {
        assert_eq!(
            parse_args(&["commands"]).unwrap(),
            Cli::Commands { json: false }
        );
        assert_eq!(
            parse_args(&["commands", "--json"]).unwrap(),
            Cli::Commands { json: true }
        );
        assert!(parse_args(&["commands", "--data-dir", "x"]).is_err());
        assert_eq!(
            parse_args(&[
                "call",
                "discovery.progress",
                "--data-dir",
                "ws",
                "--payload",
                r#"{"runId":1}"#,
                "--request-id",
                "r1"
            ])
            .unwrap(),
            Cli::Call(CallArgs {
                command: "discovery.progress".into(),
                data_dir: Some(PathBuf::from("ws")),
                payload: CallPayload::Inline(r#"{"runId":1}"#.into()),
                request_id: Some("r1".into()),
            })
        );
        assert_eq!(
            parse_args(&["call", "--payload-file=p.json", "events.read"]).unwrap(),
            Cli::Call(CallArgs {
                command: "events.read".into(),
                data_dir: None,
                payload: CallPayload::File("p.json".into()),
                request_id: None
            })
        );
        for bad in [
            &["call"][..],
            &["call", "a", "b"],
            &["call", "a", "--payload", "{}", "--payload-file", "f"],
            &["call", "a", "--payload"],
            &["call", "a", "--unknown"],
        ] {
            assert!(parse_args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn non_start_commands_and_unparseable_configs_are_left_to_the_dispatcher() {
        assert!(check_agent_profile("discovery.progress", &json!({ "runId": 1 })).is_ok());
        assert!(check_agent_profile("discovery.start", &json!({ "not": "a config" })).is_ok());
        assert!(check_agent_profile("campaign.start", &json!({})).is_ok());
    }
}

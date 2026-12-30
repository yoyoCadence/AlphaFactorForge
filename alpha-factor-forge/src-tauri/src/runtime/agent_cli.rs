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
    params_strategy_schema, validate_dsl_strategy, validate_params_strategy, ConfigError,
};
use alpha_factor_forge::discovery_core::gate::DEFAULT_GATE_CONFIG;
use alpha_factor_forge::discovery_core::judge::JUDGE_V2;
use alpha_factor_forge::discovery_core::market_foundation::{interval_ms, INTERVAL_MS};
use alpha_factor_forge::discovery_core::score::DEFAULT_SCORE_CONFIG;
use alpha_factor_forge::discovery_core::split::plan_validation_split;

use super::agent_examples;
use super::agent_market;
use super::commands::{
    CommandError, Dispatcher, ErrorCode, InFlightRequests, COMMAND_PROTOCOL_VERSION,
    EVENT_PROTOCOL_VERSION,
};
use super::control_api::random_hex;
use super::{open_workspace_with, Workspace};
use crate::db::repositories::{self, Candle, Dataset, LibraryStrategy, StrategyDef};
use crate::db::{
    self,
    ownership::{HolderKind, HEARTBEAT_PERIOD},
};
use crate::discovery_runner::numeric_admission::{first_unstorable_number, STORABLE_NUMBER_ADVICE};
use crate::discovery_runner::{DiscoveryEvent, DiscoveryEventSink};
use crate::identity::manual_definition::{MANUAL_DEFINITION_VERSION, ROUNDED_NUMERIC_POLICY};
use crate::market::http::{HttpFetcher, UreqFetcher};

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
/// The most rows one `validation.list` / `result.list` page returns.
pub const MAX_RESULT_PAGE: i64 = 200;
pub const DEFAULT_RESULT_PAGE: i64 = 50;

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

pub(super) fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

pub(super) fn dataset_schema() -> Value {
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
        (Kind::LongRunning, _) | (_, Scope::Dispatcher) => "requestId",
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
/// `agent-search-cost-v1` (docs/plans/score-agent-001-v1.md §3.1).
fn search_schema() -> Value {
    json!({
        "type": ["object", "null"],
        "description": "agent-search-cost-v1, NON-AUTHORITATIVE and computed at read time (docs/plans/score-agent-001-v1.md): version, datasetTrialCount K (current), runTestedCombinations N, dataMiningWeight, runPenalty, searchPenalty and scoreAtSearch, the score-v1 score with its data-mining N raised to max(N, K). Never stored in the record or its digest, never used to rank or gate; null when the gate fails or the run did not complete.",
    })
}

pub fn catalog() -> Vec<Entry> {
    let [market_instruments, market_fetch, market_snapshots] = agent_market::entries();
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
            summary: "Import candles as an immutable dataset; the content hash is computed here and the existing quality checks apply. `interval` must be a supported one and match the most common distance between the bars, because annualised metrics depend on it. Idempotent by content.",
            input_schema: object(
                json!({
                    "dataset": object(
                        json!({
                            "exchange": { "type": "string", "minLength": 1 },
                            "symbol": { "type": "string", "minLength": 1 },
                            "interval": { "enum": INTERVAL_MS.map(|(name, _)| name) },
                            "source": { "type": "string" },
                        }),
                        &["exchange", "symbol", "interval", "source"],
                    ),
                    "candles": {
                        "type": "array",
                        "minItems": 1,
                        "items": object(
                            json!({
                                "timestamp": { "type": "integer", "description": "The bar's start, Unix milliseconds, UTC." },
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
                "candles": [
                    { "timestamp": 1_704_067_200_000_i64, "open": 42283.58, "high": 42554.57, "low": 42261.02, "close": 42475.23, "volume": 1271.68 },
                    { "timestamp": 1_704_070_800_000_i64, "open": 42475.23, "high": 42775.0, "low": 42431.65, "close": 42613.56, "volume": 1196.37 },
                ],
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
        market_instruments,
        market_fetch,
        market_snapshots,
        Entry {
            name: "strategy.validate",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Check a params strategy or a DSL candidate envelope with the engine's own rules; for params, also the identity the library would give it.",
            input_schema: object(
                json!({ "strategy": agent_examples::same_as("The strategy strategy.save takes, or a DSL candidate (`mode` `dsl`, docs/strategy-dsl-contract.md).") }),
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
            example_payload: json!({ "strategy": agent_examples::strategy() }),
        },
        Entry {
            name: "strategy.save",
            kind: Kind::Mutating,
            scope: Scope::Host,
            summary: "Save a valid params strategy to the library as an agent candidate (source ai, lifecycle candidate). Idempotent by content; an existing identical strategy is returned unchanged.",
            input_schema: object(
                json!({
                    "name": { "type": "string", "minLength": 1, "maxLength": MAX_STRATEGY_NAME },
                    "strategy": params_strategy_schema(),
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
            example_payload: json!({ "name": "agent candidate 1", "strategy": agent_examples::strategy() }),
        },
        Entry {
            name: "strategy.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Every library strategy's id, name, type, source, lifecycle, identity and whether it is hidden from the app's list (no definitions).",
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
            name: "strategy.setHidden",
            kind: Kind::Mutating,
            scope: Scope::Host,
            summary: "Hide a strategy from the app's library list, or list it again. Nothing is deleted: its results, runs and research history stay. Refused for a strategy that a person saved.",
            input_schema: object(
                json!({
                    "strategyId": { "type": "integer", "minimum": 1 },
                    "hidden": { "type": "boolean" },
                }),
                &["strategyId", "hidden"],
            ),
            output_schema: object(
                json!({ "strategyId": { "type": "integer" }, "hidden": { "type": "boolean" } }),
                &["strategyId", "hidden"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B6"],
            example_payload: json!({ "strategyId": 1, "hidden": true }),
        },
        Entry {
            name: "evaluation.run",
            kind: Kind::LongRunning,
            scope: Scope::Host,
            summary: "Evaluate one library params strategy on one dataset under the frozen agent profile (single-candidate discovery, default Gate/Score, 200 Random Entry runs); waits in the foreground and returns Train/Validation evidence, the trial count and a reproducibility record.",
            input_schema: object(
                json!({
                    "strategyId": { "type": "integer", "minimum": 1 },
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "rootSeed": { "type": "integer", "minimum": 0, "maximum": u32::MAX, "description": "Default: derived from the strategy and dataset identities (agent-evaluation-seed-v1)." },
                    "holdingAllowanceBars": { "type": "integer", "minimum": 0, "default": 0 },
                }),
                &["strategyId", "datasetId"],
            ),
            output_schema: object(
                json!({
                    "runId": { "type": "integer" },
                    "status": { "type": "string", "enum": ["completed", "failed", "cancelled", "paused"] },
                    "dataset": { "type": "object" },
                    "sourceStrategy": { "type": "object" },
                    "evaluatedStrategy": { "type": "object" },
                    "outcome": { "type": ["object", "null"], "description": "gatePassed, score (null when the gate fails), validationRecordId, train, validation; null unless completed. Never Test or full-range values." },
                    "trials": { "type": "object", "description": "datasetTrialCount (effective trials on this dataset in the bound registry, this one included) and this run's eventIds." },
                    "search": search_schema(),
                    "record": { "type": ["object", "null"], "description": "agent-evaluation-record-v1 (docs/plans/agent-api-evaluation-v1.md §3); null unless completed." },
                }),
                &["runId", "status", "dataset", "sourceStrategy", "evaluatedStrategy", "outcome", "trials", "search", "record"],
            ),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &["B1", "B4", "B5", "B6", "B8"],
            example_payload: json!({ "strategyId": 1, "datasetId": 1 }),
        },
        Entry {
            name: "validation.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Validation records (append-only Train/Validation assessments), newest first, without their documents.",
            input_schema: object(
                json!({
                    "strategyId": { "type": "integer", "minimum": 1 },
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_RESULT_PAGE, "default": DEFAULT_RESULT_PAGE },
                }),
                &[],
            ),
            output_schema: object(json!({ "records": { "type": "array" } }), &["records"]),
            errors: &["Validation", "Busy"],
            boundary: &["B1"],
            example_payload: json!({ "strategyId": 2, "limit": 20 }),
        },
        Entry {
            name: "validation.get",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "One validation record with its document; refused whole if the document carries any key outside the Train/Validation allowlist (B7).",
            input_schema: object(
                json!({ "validationRecordId": { "type": "integer", "minimum": 1 } }),
                &["validationRecordId"],
            ),
            output_schema: object(
                json!({
                    "validationRecordId": { "type": "integer" },
                    "strategyId": { "type": "integer" },
                    "datasetId": { "type": "integer" },
                    "gatePassed": { "type": "boolean" },
                    "score": { "type": ["number", "null"] },
                    "createdAt": { "type": "string" },
                    "record": { "type": "object" },
                }),
                &["validationRecordId", "strategyId", "datasetId", "gatePassed", "score", "createdAt", "record"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B1", "B7"],
            example_payload: json!({ "validationRecordId": 1 }),
        },
        Entry {
            name: "evaluation.searchCost",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Re-measure one validation record's score against its dataset's CURRENT trial count (agent-search-cost-v1, non-authoritative): the score-v1 data-mining penalty with N raised to that count, nothing else changed; refused whole like validation.get (B7).",
            input_schema: object(
                json!({ "validationRecordId": { "type": "integer", "minimum": 1 } }),
                &["validationRecordId"],
            ),
            output_schema: object(
                json!({
                    "validationRecordId": { "type": "integer" },
                    "datasetId": { "type": "integer" },
                    "gatePassed": { "type": "boolean" },
                    "score": { "type": ["number", "null"] },
                    "search": search_schema(),
                }),
                &["validationRecordId", "datasetId", "gatePassed", "score", "search"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B1", "B7"],
            example_payload: json!({ "validationRecordId": 1 }),
        },
        Entry {
            name: "result.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Latest backtest summaries for the train and validation segments only; test and full rows are never returned.",
            input_schema: object(
                json!({
                    "strategyId": { "type": "integer", "minimum": 1 },
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_RESULT_PAGE, "default": DEFAULT_RESULT_PAGE },
                }),
                &[],
            ),
            output_schema: object(json!({ "summaries": { "type": "array" } }), &["summaries"]),
            errors: &["Validation", "Busy"],
            boundary: &["B1"],
            example_payload: json!({ "strategyId": 2, "datasetId": 1 }),
        },
        Entry {
            name: "result.get",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "One train or validation summary with its trades; a test or full summary is refused (B1).",
            input_schema: object(
                json!({ "summaryId": { "type": "integer", "minimum": 1 } }),
                &["summaryId"],
            ),
            output_schema: object(
                json!({ "summary": { "type": "object" }, "trades": { "type": "array" } }),
                &["summary", "trades"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B1"],
            example_payload: json!({ "summaryId": 1 }),
        },
        Entry {
            name: "research.attempt.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Research attempts (one per candidate a run evaluated), newest first, with their outcome summary.",
            input_schema: object(
                json!({
                    "discoveryRunId": { "type": "integer", "minimum": 1 },
                    "strategyId": { "type": "integer", "minimum": 1 },
                    "datasetId": { "type": "integer", "minimum": 1 },
                    "hypothesisId": { "type": "integer", "minimum": 1 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": DEFAULT_ATTEMPT_PAGE },
                }),
                &[],
            ),
            output_schema: object(json!({ "attempts": { "type": "array" } }), &["attempts"]),
            errors: &["Validation", "Busy"],
            boundary: &["B1"],
            example_payload: json!({ "discoveryRunId": 1 }),
        },
        Entry {
            name: "research.attempt.get",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "One attempt with its hypothesis and immutable result document (Train/Validation summaries, trades and record); refused whole if the document carries anything outside the allowlist.",
            input_schema: object(
                json!({ "attemptId": { "type": "integer", "minimum": 1 } }),
                &["attemptId"],
            ),
            output_schema: object(
                json!({
                    "attempt": { "type": "object" },
                    "hypothesis": { "type": ["object", "null"] },
                    "result": { "type": ["object", "null"], "description": "candidate-result-v1/v2, or null without an artifact." },
                    "resultError": { "type": ["string", "null"], "description": "Why a stored artifact cannot be read (missing or altered file)." },
                }),
                &["attempt", "hypothesis", "result", "resultError"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B1", "B7"],
            example_payload: json!({ "attemptId": 1 }),
        },
        Entry {
            name: "research.hypothesis.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "The registered hypotheses (mechanism, applicability, failure modes, strategy identity), newest first.",
            input_schema: object(
                json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": DEFAULT_ATTEMPT_PAGE } }),
                &[],
            ),
            output_schema: object(json!({ "hypotheses": { "type": "array" } }), &["hypotheses"]),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({ "limit": 20 }),
        },
        Entry {
            name: "report.build",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "A train or validation report of one completed attempt, built from its immutable result document: JSON (agent-report-v1) or a trades CSV. Deterministic, with no export time or workspace serials; returned as text, nothing is written.",
            input_schema: object(
                json!({
                    "attemptId": { "type": "integer", "minimum": 1 },
                    "segment": { "type": "string", "enum": ["train", "validation"] },
                    "format": { "type": "string", "enum": ["json", "csv"], "default": "json" },
                }),
                &["attemptId", "segment"],
            ),
            output_schema: object(
                json!({
                    "attemptId": { "type": "integer" },
                    "segment": { "type": "string" },
                    "format": { "type": "string" },
                    "reportVersion": { "const": AGENT_REPORT_VERSION },
                    "text": { "type": "string", "description": "The report: pretty JSON or CSV, LF line endings, trailing newline." },
                }),
                &["attemptId", "segment", "format", "reportVersion", "text"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B1", "B7", "B8"],
            example_payload: json!({ "attemptId": 1, "segment": "validation", "format": "csv" }),
        },
        Entry {
            name: "campaign.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Every stored research campaign with its validated declaration and the runs started for it.",
            input_schema: object(json!({}), &[]),
            output_schema: object(json!({ "campaigns": { "type": "array" } }), &["campaigns"]),
            errors: &["Busy"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: "campaign.preview",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Validate a campaign declaration without storing it: the campaign id campaign.freeze would give and, per instrument, whether its declared snapshot resolves.",
            input_schema: object(
                json!({ "declaration": agent_examples::same_as("The declaration campaign.freeze takes.") }),
                &["declaration"],
            ),
            output_schema: object(
                json!({ "campaignId": { "type": "string" }, "instruments": { "type": "array" } }),
                &["campaignId", "instruments"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({ "declaration": agent_examples::declaration() }),
        },
        Entry {
            name: "campaign.admission",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "A campaign-bound run's admission decision and report, or null for a run that is not campaign-bound.",
            input_schema: run_id_input(),
            output_schema: object(
                json!({ "admission": { "type": ["object", "null"] } }),
                &["admission"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({ "runId": 1 }),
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
            input_schema: agent_examples::discovery_config_schema(),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &["B5"],
            example_payload: agent_examples::discovery_config(),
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
                json!({ "declaration": agent_examples::declaration_schema() }),
                &["declaration"],
            ),
            output_schema: object(json!({ "campaignId": { "type": "string" } }), &["campaignId"]),
            errors: &["Validation", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &[],
            example_payload: json!({ "declaration": agent_examples::declaration() }),
        },
        Entry {
            name: "campaign.start",
            kind: Kind::LongRunning,
            scope: Scope::Dispatcher,
            summary: "Start discovery for one instrument of a frozen campaign; waits in the foreground until the run stops.",
            input_schema: object(
                json!({
                    "config": agent_examples::same_as("The config discovery.start takes, as `discovery-config-v3` with `walkForward`. B5 applies."),
                    "campaignId": { "type": "string" },
                    "instrumentId": { "type": "string" },
                }),
                &["config", "campaignId", "instrumentId"],
            ),
            output_schema: run_id_output(),
            errors: &["Validation", "NotFound", "DuplicateRequest", "Busy", "NotOwner", "StaleOwner"],
            boundary: &["B5"],
            example_payload: json!({
                "config": agent_examples::campaign_config(),
                "campaignId": agent_examples::CAMPAIGN_ID,
                "instrumentId": "crypto:binance:BTCUSDT",
            }),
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

/// B5: an agent start must use the frozen default Gate/Score configuration and
/// the current Gate version. The older one is weaker and only serves resumes.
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
    if *resolved.judge() != JUDGE_V2 {
        return Err(validation(format!(
            "agent profile (B5): a new run must pin contracts.gate \"{}\" and contracts.randomEntry \"{}\"; the older pair only resumes and reproduces old runs",
            JUDGE_V2.gate, JUDGE_V2.random_entry
        )));
    }
    let binance = payload["instrumentId"]
        .as_str()
        .is_some_and(|id| id.starts_with("crypto:binance:"));
    let costs = &resolved.benchmark_costs;
    if command == "campaign.start"
        && binance
        && (costs.fee_pct < agent_market::CONFIRMED_FEE_PCT
            || costs.slip_pct < agent_market::CONFIRMED_SLIP_PCT)
    {
        return Err(validation(format!(
            "agent profile (B5): a campaign on Binance data must assume at least the confirmed costs, feePct {} and slipPct {} (docs/research-costs-v1.md)",
            agent_market::CONFIRMED_FEE_PCT, agent_market::CONFIRMED_SLIP_PCT
        )));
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
    let binance = UreqFetcher::for_binance();
    call_with(
        data_dir,
        command,
        payload_text,
        request_id,
        progress,
        &binance,
    )
}

/// `call`, with the way out to the network that `market.fetch` uses.
pub(crate) fn call_with(
    data_dir: &Path,
    command: &str,
    payload_text: &str,
    request_id: Option<String>,
    progress: &mut dyn Write,
    fetcher: &dyn HttpFetcher,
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
    if command == EVALUATION_RUN {
        return evaluation_run(
            &workspace,
            &dispatcher,
            &wake,
            &payload,
            request_id,
            progress,
        );
    }
    if entry.scope == Scope::Host && command != "system.info" {
        let result = if command == agent_market::FETCH {
            // It takes the lock itself, and not while it waits for the network.
            let epoch = workspace.ownership.epoch;
            agent_market::fetch(&workspace.db, epoch, data_dir, fetcher, &payload, progress)
        } else {
            let mut conn = workspace
                .db
                .lock()
                .map_err(|_| crate::error::AppError::Other("db lock poisoned".into()))?;
            host_command(
                &mut conn,
                command,
                &payload,
                payload_text,
                workspace.discovery.artifact_store(),
                workspace.discovery.trial_ledger(),
            )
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
    let result = match dispatcher.dispatch(command_envelope(
        &workspace.workspace_id,
        command,
        payload,
        &request_id,
    )) {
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
        match wait_for_run(&workspace, &dispatcher, &wake, run_id, progress) {
            Ok(finished) => document["finalRun"] = finished,
            Err(error) => return Ok(refused(error, Some(request_id.as_str()))),
        }
    }
    drop(dispatcher);
    drop(workspace);
    Ok(CallOutput {
        document,
        exit_code: EXIT_OK,
    })
}

fn command_envelope(workspace_id: &str, command: &str, payload: Value, request_id: &str) -> Value {
    json!({
        "protocolVersion": COMMAND_PROTOCOL_VERSION,
        "workspaceId": workspace_id,
        "requestId": request_id,
        "command": command,
        "payload": payload,
    })
}

/// The foreground wait of a long-running command: progress lines go to
/// `progress`, and the final snapshot is returned once the run is terminal
/// and its coordinator has exited.
fn wait_for_run(
    workspace: &Workspace,
    dispatcher: &Dispatcher,
    wake: &WakeSink,
    run_id: i64,
    progress: &mut dyn Write,
) -> Result<Value, CommandError> {
    let mut seen = 0;
    let mut last_line = String::new();
    loop {
        let snapshot = dispatcher.dispatch(command_envelope(
            &workspace.workspace_id,
            "discovery.progress",
            json!({ "runId": run_id }),
            "progress",
        ))?;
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
            return Ok(snapshot["run"].clone());
        }
        if workspace.ownership.lost() {
            return Err(CommandError::new(
                ErrorCode::StaleOwner,
                "workspace ownership was lost while waiting",
                false,
            ));
        }
        seen = wake.wait(seen);
    }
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

pub(super) fn validation(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::Validation, message, false)
}

fn positive_id(payload: &Value, key: &str) -> Result<i64, CommandError> {
    payload
        .get(key)
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| validation(format!("payload.{key} must be a positive integer")))
}

pub(super) fn optional_integer(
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

pub(super) fn only_keys(payload: &Value, keys: &[&str]) -> Result<(), CommandError> {
    match payload.as_object() {
        Some(object) => match object.keys().find(|key| !keys.contains(&key.as_str())) {
            Some(key) => Err(validation(format!("unknown payload key: {key}"))),
            None => Ok(()),
        },
        None => Err(validation("payload must be a JSON object")),
    }
}

pub(super) fn dataset_json(dataset: &Dataset) -> Value {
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

pub(super) fn find_dataset(
    conn: &rusqlite::Connection,
    dataset_id: i64,
) -> Result<Dataset, CommandError> {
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

/// A dataset's interval sets how its metrics are annualised (CAGR, Sharpe), and
/// an unknown one is annualised as days, so a wrong label gives wrong numbers
/// with nothing to show for it. The most common distance between neighbouring
/// bars, the shorter on a tie, must be the interval's; gaps are allowed. The
/// same rule as `src/services/candleSpacing.ts`. `candles` are in time order.
fn check_interval(interval: &str, candles: &[Candle]) -> Result<(), CommandError> {
    let Some(expected) = interval_ms(interval) else {
        return Err(validation(format!(
            "payload.dataset.interval must be one of {}",
            INTERVAL_MS.map(|(name, _)| name).join(", ")
        )));
    };
    let mut counts = std::collections::BTreeMap::<i64, usize>::new();
    for pair in candles.windows(2) {
        *counts
            .entry(pair[1].timestamp - pair[0].timestamp)
            .or_default() += 1;
    }
    let step = counts
        .iter()
        .max_by_key(|(distance, count)| (**count, std::cmp::Reverse(**distance)))
        .map(|(distance, _)| *distance);
    match step {
        Some(step) if step != expected => Err(validation(format!(
            "payload.dataset.interval is {interval} ({expected} ms), but the bars are {step} ms apart{}",
            INTERVAL_MS
                .iter()
                .find(|(_, ms)| *ms == step)
                .map_or(String::new(), |(name, _)| format!(" ({name})"))
        ))),
        _ => Ok(()),
    }
}

fn host_command(
    conn: &mut rusqlite::Connection,
    command: &str,
    payload: &Value,
    payload_text: &str,
    artifacts: Option<&crate::research::artifacts::ArtifactStore>,
    ledger: Option<&crate::research::trial_ledger::TrialLedger>,
) -> Result<Value, CommandError> {
    match command {
        "market.instrument.list" => agent_market::instruments(conn, payload),
        "market.snapshot.list" => agent_market::snapshots(conn, payload),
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
            check_interval(&dataset.interval, &normalized)?;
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
            let rows = repositories::list_library(conn).map_err(CommandError::from)?;
            Ok(json!({
                "strategies": rows.iter().map(|LibraryStrategy { strategy: row, hidden }| json!({
                    "strategyId": row.id,
                    "name": row.name,
                    "type": row.kind,
                    "source": row.source,
                    "lifecycle": row.lifecycle,
                    "strategyHash": row.strategy_hash,
                    "hidden": hidden,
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
        "strategy.setHidden" => {
            only_keys(payload, &["strategyId", "hidden"])?;
            let id = positive_id(payload, "strategyId")?;
            let hidden = payload
                .get("hidden")
                .and_then(Value::as_bool)
                .ok_or_else(|| validation("payload.hidden must be true or false"))?;
            let row = repositories::get_strategy_by_id(conn, id).map_err(CommandError::from)?;
            if row.source == "manual" {
                return Err(validation(format!(
                    "agent profile (B6): a person saved strategy {id}; only a person hides or lists it"
                )));
            }
            repositories::set_strategy_hidden(conn, id, hidden).map_err(CommandError::from)?;
            Ok(json!({ "strategyId": id, "hidden": hidden }))
        }
        "validation.list" => {
            only_keys(payload, &["strategyId", "datasetId", "limit"])?;
            let (strategy_id, dataset_id, limit) = result_filter(payload)?;
            let mut statement = conn
                .prepare(
                    "SELECT id, strategy_id, dataset_id, gate_passed, score, created_at
                       FROM validation_records
                      WHERE (?1 IS NULL OR strategy_id = ?1) AND (?2 IS NULL OR dataset_id = ?2)
                      ORDER BY id DESC LIMIT ?3",
                )
                .map_err(sql_error)?;
            let records = statement
                .query_map(rusqlite::params![strategy_id, dataset_id, limit], |row| {
                    Ok(json!({
                        "validationRecordId": row.get::<_, i64>(0)?,
                        "strategyId": row.get::<_, i64>(1)?,
                        "datasetId": row.get::<_, i64>(2)?,
                        "gatePassed": row.get::<_, bool>(3)?,
                        "score": row.get::<_, Option<f64>>(4)?,
                        "createdAt": row.get::<_, String>(5)?,
                    }))
                })
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(sql_error)?;
            Ok(json!({ "records": records }))
        }
        "validation.get" => {
            only_keys(payload, &["validationRecordId"])?;
            let row = stored_validation_record(conn, positive_id(payload, "validationRecordId")?)?;
            Ok(json!({
                "validationRecordId": row.id,
                "strategyId": row.strategy_id,
                "datasetId": row.dataset_id,
                "gatePassed": row.gate_passed,
                "score": row.score,
                "createdAt": row.created_at,
                "record": row.record,
            }))
        }
        "evaluation.searchCost" => {
            only_keys(payload, &["validationRecordId"])?;
            let row = stored_validation_record(conn, positive_id(payload, "validationRecordId")?)?;
            let dataset_hash = row.record["datasetHash"].as_str().ok_or_else(|| {
                validation(format!(
                    "validation record {} carries no datasetHash",
                    row.id
                ))
            })?;
            let search = search_view(&row, dataset_trial_count(ledger, dataset_hash)?)?;
            Ok(json!({
                "validationRecordId": row.id,
                "datasetId": row.dataset_id,
                "gatePassed": row.gate_passed,
                "score": row.score,
                "search": search,
            }))
        }
        "result.list" => {
            only_keys(payload, &["strategyId", "datasetId", "limit"])?;
            let (strategy_id, dataset_id, limit) = result_filter(payload)?;
            // B1: the Test and full segments are filtered here, in SQL; they
            // never leave the database through this command.
            let mut statement = conn
                .prepare(&format!(
                    "{SUMMARY_SELECT}
                      WHERE segment IN ('train', 'validation')
                        AND (?1 IS NULL OR strategy_id = ?1) AND (?2 IS NULL OR dataset_id = ?2)
                      ORDER BY id DESC LIMIT ?3"
                ))
                .map_err(sql_error)?;
            let summaries = statement
                .query_map(
                    rusqlite::params![strategy_id, dataset_id, limit],
                    summary_json,
                )
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(sql_error)?;
            Ok(json!({ "summaries": summaries }))
        }
        "result.get" => {
            use rusqlite::OptionalExtension;
            only_keys(payload, &["summaryId"])?;
            let summary_id = positive_id(payload, "summaryId")?;
            let summary = conn
                .query_row(
                    &format!("{SUMMARY_SELECT} WHERE id = ?1"),
                    [summary_id],
                    summary_json,
                )
                .optional()
                .map_err(sql_error)?
                .ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::NotFound,
                        format!("summary {summary_id} not found"),
                        false,
                    )
                })?;
            if !matches!(summary["segment"].as_str(), Some("train" | "validation")) {
                return Err(validation(format!(
                    "summary {summary_id} is a {} result; agents read Train and Validation only (B1)",
                    summary["segment"]
                )));
            }
            let trades = repositories::list_trades(conn, summary_id)
                .map_err(CommandError::from)?
                .iter()
                .map(|trade| {
                    json!({
                        "entryTime": trade.entry_time,
                        "exitTime": trade.exit_time,
                        "side": trade.side,
                        "entryPrice": trade.entry_price,
                        "exitPrice": trade.exit_price,
                        "pnl": trade.pnl,
                        "pnlPct": trade.pnl_pct,
                        "reason": trade.reason,
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({ "summary": summary, "trades": trades }))
        }
        "research.attempt.list" => {
            use crate::research::history::{list_attempts, AttemptFilter, MAX_ATTEMPT_PAGE};
            only_keys(
                payload,
                &[
                    "discoveryRunId",
                    "strategyId",
                    "datasetId",
                    "hypothesisId",
                    "limit",
                ],
            )?;
            let filter = AttemptFilter {
                discovery_run_id: optional_id(payload, "discoveryRunId")?,
                strategy_id: optional_id(payload, "strategyId")?,
                dataset_id: optional_id(payload, "datasetId")?,
                hypothesis_id: optional_id(payload, "hypothesisId")?,
                limit: Some(optional_integer(
                    payload,
                    "limit",
                    DEFAULT_ATTEMPT_PAGE,
                    1,
                    MAX_ATTEMPT_PAGE as i64,
                )? as usize),
            };
            let attempts = list_attempts(conn, &filter)
                .map_err(CommandError::from)?
                .iter()
                .map(attempt_json)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({ "attempts": attempts }))
        }
        "research.attempt.get" => {
            use crate::research::history::{get_attempt, get_hypothesis};
            only_keys(payload, &["attemptId"])?;
            let attempt_id = positive_id(payload, "attemptId")?;
            let attempt = get_attempt(conn, attempt_id)
                .map_err(CommandError::from)?
                .ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::NotFound,
                        format!("attempt {attempt_id} not found"),
                        false,
                    )
                })?;
            let hypothesis =
                get_hypothesis(conn, attempt.hypothesis_id).map_err(CommandError::from)?;
            let (result, result_error) = match &attempt.result_artifact {
                None => (Value::Null, Value::Null),
                Some(stored) => match read_artifact(artifacts, &stored.reference) {
                    Ok(document) => {
                        check_artifact_keys(attempt_id, &document)?;
                        (document, Value::Null)
                    }
                    Err(error) => (Value::Null, json!(error)),
                },
            };
            Ok(json!({
                "attempt": attempt_json(&attempt)?,
                "hypothesis": hypothesis,
                "result": result,
                "resultError": result_error,
            }))
        }
        "research.hypothesis.list" => {
            use crate::research::history::{list_hypotheses, MAX_ATTEMPT_PAGE};
            only_keys(payload, &["limit"])?;
            let limit = optional_integer(
                payload,
                "limit",
                DEFAULT_ATTEMPT_PAGE,
                1,
                MAX_ATTEMPT_PAGE as i64,
            )?;
            let hypotheses = list_hypotheses(conn, limit as usize).map_err(CommandError::from)?;
            Ok(json!({ "hypotheses": hypotheses }))
        }
        "report.build" => {
            use crate::research::history::get_attempt;
            only_keys(payload, &["attemptId", "segment", "format"])?;
            let attempt_id = positive_id(payload, "attemptId")?;
            let segment = match payload.get("segment").and_then(Value::as_str) {
                Some(segment @ ("train" | "validation")) => segment,
                Some(other) => {
                    return Err(validation(format!(
                        "segment {other:?} is not available: reports cover train or validation only (B1)"
                    )))
                }
                None => return Err(validation("payload.segment must be \"train\" or \"validation\"")),
            };
            let format = match payload.get("format") {
                None | Some(Value::Null) => "json",
                Some(Value::String(format)) if format == "json" || format == "csv" => {
                    format.as_str()
                }
                Some(_) => return Err(validation("payload.format must be \"json\" or \"csv\"")),
            };
            let attempt = get_attempt(conn, attempt_id)
                .map_err(CommandError::from)?
                .ok_or_else(|| {
                    CommandError::new(
                        ErrorCode::NotFound,
                        format!("attempt {attempt_id} not found"),
                        false,
                    )
                })?;
            attempt_json(&attempt)?;
            let stored = attempt.result_artifact.as_ref().ok_or_else(|| {
                validation(format!(
                    "attempt {attempt_id} has no result document (status {})",
                    serde_json::to_value(attempt.status).unwrap_or(Value::Null)
                ))
            })?;
            let document = read_artifact(artifacts, &stored.reference)
                .map_err(|error| validation(format!("attempt {attempt_id}: {error}")))?;
            check_artifact_keys(attempt_id, &document)?;
            let text = report_text(conn, &document, segment, format)?;
            Ok(json!({
                "attemptId": attempt_id,
                "segment": segment,
                "format": format,
                "reportVersion": AGENT_REPORT_VERSION,
                "text": text,
            }))
        }
        "campaign.list" => {
            only_keys(payload, &[])?;
            let campaigns =
                crate::db::campaign::list_campaigns(conn).map_err(CommandError::from)?;
            Ok(json!({ "campaigns": campaigns }))
        }
        "campaign.preview" => {
            only_keys(payload, &["declaration"])?;
            let declaration = payload
                .get("declaration")
                .ok_or_else(|| validation("payload.declaration is required"))?;
            campaign_preview(conn, declaration)
        }
        "campaign.admission" => {
            only_keys(payload, &["runId"])?;
            let run_id = positive_id(payload, "runId")?;
            let admission = crate::db::campaign::get_campaign_admission(conn, run_id)
                .map_err(CommandError::from)?;
            Ok(json!({ "admission": admission }))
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
                    refuse_unstorable_strategy_number(&definition)?;
                    strategy_hash(&text)
                        .map(Some)
                        .map_err(|error| ConfigError(error.message))
                })
            }
            Err(error) => Err(ConfigError(error.message)),
        },
        Some("dsl") => validate_dsl_strategy(strategy)
            .and_then(|()| refuse_unstorable_strategy_number(strategy))
            .map(|()| None),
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

/// NUMERIC-JSON-002b-1 (D2): the runner stores and re-reads a strategy with
/// serde_json's default float parse, so a number that round trip changes could
/// be saved here but never evaluated. Same check as a new run's own guard.
fn refuse_unstorable_strategy_number(strategy: &Value) -> Result<(), ConfigError> {
    match first_unstorable_number(strategy).map_err(|error| ConfigError(error.to_string()))? {
        Some(number) => Err(ConfigError(format!(
            "strategy.{number}: {STORABLE_NUMBER_ADVICE}"
        ))),
        None => Ok(()),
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

// ---------- stored documents ----------

/// A JSON document the engine stored (validation `record_json`, result
/// artifacts), read with correctly rounded binary64 numbers. serde_json's
/// default float parse is not always correctly rounded, so a value read with
/// it can differ from the stored one by an ulp; every number an agent reads
/// from a stored document goes through this reader instead.
pub fn parse_stored_json(text: &str) -> Result<Value, String> {
    crate::identity::manual_definition::parse_json_rounded(text).map_err(|error| error.to_string())
}

// ---------- evaluation and result commands (AGENT-API-5) ----------
//
// Contract: docs/plans/agent-api-evaluation-v1.md (`agent-evaluation-v1`).

pub const EVALUATION_RUN: &str = "evaluation.run";
pub const EVALUATION_RECORD_VERSION: &str = "agent-evaluation-record-v1";
pub const EVALUATION_SEED_VERSION: &str = "agent-evaluation-seed-v1";
/// The single base preset's id in every evaluation config (§2.2).
pub const EVALUATION_BASE_ID: &str = "agent-evaluation";
/// The desktop's `DISCOVERY_DEFAULT_START_EQUITY` (E5).
const EVALUATION_START_EQUITY: i64 = 10_000;
const JS_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// §2.1: every other key is a frozen part of the profile (B5).
const EVALUATION_KEYS: [&str; 4] = [
    "strategyId",
    "datasetId",
    "rootSeed",
    "holdingAllowanceBars",
];

/// B7: the only top-level keys a validation record document may carry (E7;
/// the runner and the desktop both write v2 and v3 records with exactly
/// these). Anything else refuses the whole record; nothing is filtered.
pub const VALIDATION_RECORD_KEYS: [&str; 15] = [
    "version",
    "contracts",
    "strategyId",
    "strategyHash",
    "datasetId",
    "datasetHash",
    "embargo",
    "splitPlan",
    "trainMetrics",
    "validationMetrics",
    "benchmark",
    "gate",
    "gatePassed",
    "score",
    "testedCombinations",
];

/// `backtest_summary` metric columns 6..=21, as `result.list` names them.
const SUMMARY_METRICS: [&str; 16] = [
    "netReturn",
    "cagr",
    "maxDrawdown",
    "sharpe",
    "sortino",
    "calmar",
    "winRate",
    "tradeCount",
    "profitFactor",
    "avgTradeReturn",
    "medianTradeReturn",
    "exposure",
    "turnover",
    "largestWin",
    "largestLoss",
    "consecutiveLosses",
];

fn sql_error(error: rusqlite::Error) -> CommandError {
    CommandError::from(crate::error::AppError::from(error))
}

fn optional_id(payload: &Value, key: &str) -> Result<Option<i64>, CommandError> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => positive_id(payload, key).map(Some),
    }
}

/// `{ strategyId?, datasetId?, limit }` of the two list commands.
fn result_filter(payload: &Value) -> Result<(Option<i64>, Option<i64>, i64), CommandError> {
    Ok((
        optional_id(payload, "strategyId")?,
        optional_id(payload, "datasetId")?,
        optional_integer(payload, "limit", DEFAULT_RESULT_PAGE, 1, MAX_RESULT_PAGE)?,
    ))
}

/// B7, fail-closed: every top-level key must be on the allowlist.
pub fn check_record_keys(record_id: i64, record: &Value) -> Result<(), CommandError> {
    let object = record.as_object().ok_or_else(|| {
        validation(format!(
            "validation record {record_id} is not a JSON object"
        ))
    })?;
    match object
        .keys()
        .find(|key| !VALIDATION_RECORD_KEYS.contains(&key.as_str()))
    {
        Some(key) => Err(validation(format!(
            "validation record {record_id} carries {key:?}, outside the Train/Validation allowlist (B7); the record is refused whole"
        ))),
        None => Ok(()),
    }
}

struct StoredRecord {
    id: i64,
    strategy_id: i64,
    dataset_id: i64,
    gate_passed: bool,
    score: Option<f64>,
    created_at: String,
    discovery_run_id: Option<i64>,
    record: Value,
}

/// One validation record whose document passed B7.
fn stored_validation_record(
    conn: &rusqlite::Connection,
    record_id: i64,
) -> Result<StoredRecord, CommandError> {
    use rusqlite::OptionalExtension;
    let row = conn
        .query_row(
            "SELECT id, strategy_id, dataset_id, gate_passed, score, created_at,
                    discovery_run_id, record_json
               FROM validation_records WHERE id = ?1",
            [record_id],
            |row| {
                Ok((
                    StoredRecord {
                        id: row.get(0)?,
                        strategy_id: row.get(1)?,
                        dataset_id: row.get(2)?,
                        gate_passed: row.get(3)?,
                        score: row.get(4)?,
                        created_at: row.get(5)?,
                        discovery_run_id: row.get(6)?,
                        record: Value::Null,
                    },
                    row.get::<_, String>(7)?,
                ))
            },
        )
        .optional()
        .map_err(sql_error)?;
    let (mut stored, text) = row.ok_or_else(|| {
        CommandError::new(
            ErrorCode::NotFound,
            format!("validation record {record_id} not found"),
            false,
        )
    })?;
    stored.record = parse_stored_json(&text).map_err(|error| {
        validation(format!(
            "validation record {record_id} is not valid JSON: {error}"
        ))
    })?;
    check_record_keys(record_id, &stored.record)?;
    Ok(stored)
}

/// B4's live count: effective trials on this dataset in the bound registry.
fn dataset_trial_count(
    ledger: Option<&crate::research::trial_ledger::TrialLedger>,
    dataset_hash: &str,
) -> Result<u64, CommandError> {
    ledger
        .ok_or_else(|| validation("this workspace is not bound to a trial registry"))?
        .effective_dataset_trials(dataset_hash)
        .map_err(|error| validation(format!("trial registry: {error}")))
}

/// SCORE-AGENT-001 §3.1: the `search` block of one stored record at the
/// dataset's current trial count `k`; null when the gate failed (D3). The
/// row, its document and the breakdown must agree, or nothing is returned.
fn search_view(stored: &StoredRecord, k: u64) -> Result<Value, CommandError> {
    let breakdown = &stored.record["score"];
    let refuse = |why: String| {
        validation(format!(
            "validation record {}: {why}; no search cost is derived from it",
            stored.id
        ))
    };
    match (stored.gate_passed, stored.score, breakdown.is_null()) {
        (false, None, true) => Ok(Value::Null),
        (true, Some(score), false) if breakdown["score"].as_f64() == Some(score) => {
            crate::runtime::agent_search_cost::search_cost(breakdown, k).map_err(refuse)
        }
        _ => Err(refuse(
            "its gate verdict, score column and score breakdown disagree".into(),
        )),
    }
}

/// §2.1 default seed: the first four bytes (big-endian) of
/// `sha256("agent-evaluation-seed-v1" ‖ 0x00 ‖ sourceStrategyHash ‖ 0x00 ‖ datasetHash)`.
pub fn evaluation_root_seed(source_strategy_hash: &str, dataset_hash: &str) -> u32 {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(EVALUATION_SEED_VERSION.as_bytes());
    hasher.update([0]);
    hasher.update(source_strategy_hash.as_bytes());
    hasher.update([0]);
    hasher.update(dataset_hash.as_bytes());
    let digest = hasher.finalize();
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
}

/// §2.2: the `discovery-config-v1` envelope the desktop's
/// `buildDiscoveryConfig` would build for this strategy with no axes, the
/// default Gate/Score, 200 Random Entry runs and the default caps.
pub fn evaluation_config(
    dataset_id: i64,
    dataset_hash: &str,
    strategy: &Value,
    root_seed: u32,
    holding_allowance_bars: i64,
) -> Result<Value, CommandError> {
    use alpha_factor_forge::discovery_core::config::{
        new_run_contract_versions, DISCOVERY_CONFIG_VERSION, DISCOVERY_DEFAULT_CANDIDATE_CAP,
        DISCOVERY_PRESET_VERSION,
    };
    use alpha_factor_forge::discovery_core::random_entry::DEFAULT_RANDOM_ENTRY_RUNS;
    let cost = |key: &str| {
        strategy
            .get(key)
            .filter(|value| value.is_number())
            .cloned()
            .ok_or_else(|| validation(format!("strategy {key} must be a number")))
    };
    let encode = |value: Result<Value, serde_json::Error>| {
        value.map_err(|error| validation(format!("frozen profile: {error}")))
    };
    Ok(json!({
        "envelopeVersion": DISCOVERY_CONFIG_VERSION,
        "contracts": encode(serde_json::to_value(new_run_contract_versions(
            DISCOVERY_CONFIG_VERSION
        )))?,
        "dataset": { "id": dataset_id, "contentHash": dataset_hash },
        "bases": [{
            "id": EVALUATION_BASE_ID,
            "presetVersion": DISCOVERY_PRESET_VERSION,
            "strategy": strategy,
            "axes": [],
        }],
        "embargo": { "holdingAllowanceBars": holding_allowance_bars },
        "execution": { "startEquity": EVALUATION_START_EQUITY },
        "benchmarkCosts": { "feePct": cost("feePct")?, "slipPct": cost("slipPct")? },
        "randomEntry": { "runs": DEFAULT_RANDOM_ENTRY_RUNS },
        "gateConfig": encode(serde_json::to_value(DEFAULT_GATE_CONFIG))?,
        "scoreConfig": encode(serde_json::to_value(DEFAULT_SCORE_CONFIG))?,
        "rootSeed": root_seed,
        "caps": { "candidates": DISCOVERY_DEFAULT_CANDIDATE_CAP },
        "maxConcurrency": null,
    }))
}

/// What one evaluation will run, checked before anything is written.
struct EvaluationPlan {
    config: Value,
    strategy: Value,
    source_strategy_id: i64,
    source_strategy_hash: String,
    dataset_id: i64,
    dataset_hash: String,
    root_seed: u32,
    holding_allowance_bars: i64,
}

fn plan_evaluation(
    conn: &rusqlite::Connection,
    payload: &Value,
) -> Result<EvaluationPlan, CommandError> {
    let object = payload
        .as_object()
        .ok_or_else(|| validation("payload must be a JSON object"))?;
    if let Some(key) = object
        .keys()
        .find(|key| !EVALUATION_KEYS.contains(&key.as_str()))
    {
        return Err(validation(format!(
            "unknown payload key: {key} (agent profile B5: the evaluation configuration is frozen; only {} are accepted)",
            EVALUATION_KEYS.join(", ")
        )));
    }
    let strategy_id = positive_id(payload, "strategyId")?;
    let dataset_id = positive_id(payload, "datasetId")?;
    let holding_allowance_bars =
        optional_integer(payload, "holdingAllowanceBars", 0, 0, JS_MAX_SAFE_INTEGER)?;
    let explicit_seed = match payload.get("rootSeed") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|seed| u32::try_from(seed).ok())
                .ok_or_else(|| {
                    validation(format!(
                        "payload.rootSeed must be an integer in [0, {}]",
                        u32::MAX
                    ))
                })?,
        ),
    };
    let dataset = find_dataset(conn, dataset_id)?;
    let row = repositories::get_strategy_by_id(conn, strategy_id).map_err(CommandError::from)?;
    if row.kind != "params" {
        return Err(validation(format!(
            "agent profile (B6): only params strategies can be evaluated; strategy {strategy_id} is {}",
            row.kind
        )));
    }
    let (_, mut strategy) =
        crate::identity::verified_strategy_definition(&row).map_err(CommandError::from)?;
    if let Some(object) = strategy.as_object_mut() {
        object.remove("definitionVersion");
        object.remove("numericPolicy");
    }
    let root_seed = explicit_seed
        .unwrap_or_else(|| evaluation_root_seed(&row.strategy_hash, &dataset.dataset_hash));
    let config = evaluation_config(
        dataset_id,
        &dataset.dataset_hash,
        &strategy,
        root_seed,
        holding_allowance_bars,
    )?;
    // The runner's own parser is the admission authority; a refusal here
    // means no dispatch, so no run and no trial event exist (§6 item 4).
    parse_discovery_config(&config, PROFILE_PARSE_CORES)
        .map_err(|error| validation(format!("evaluation config: {}", error.0)))?;
    Ok(EvaluationPlan {
        config,
        strategy,
        source_strategy_id: strategy_id,
        source_strategy_hash: row.strategy_hash,
        dataset_id,
        dataset_hash: dataset.dataset_hash,
        root_seed,
        holding_allowance_bars,
    })
}

fn lock_db(
    workspace: &Workspace,
) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, crate::error::AppError> {
    workspace
        .db
        .lock()
        .map_err(|_| crate::error::AppError::Other("db lock poisoned".into()))
}

/// `evaluation.run`: build the frozen config, start it through the
/// dispatcher's `discovery.start` (idempotent by `requestId`), wait, then
/// read the outcome from THIS run's own research attempt (E4).
fn evaluation_run(
    workspace: &Workspace,
    dispatcher: &Dispatcher,
    wake: &WakeSink,
    payload: &Value,
    request_id: Option<String>,
    progress: &mut dyn Write,
) -> Result<CallOutput, crate::error::AppError> {
    let plan = plan_evaluation(&*lock_db(workspace)?, payload);
    let plan = match plan {
        Ok(plan) => plan,
        Err(error) => return Ok(refused(error, None)),
    };
    let request_id = match request_id {
        Some(id) => id,
        None => random_hex(16)
            .map_err(|error| crate::error::AppError::Other(format!("os randomness: {error}")))?,
    };
    let started = match dispatcher.dispatch(command_envelope(
        &workspace.workspace_id,
        "discovery.start",
        plan.config.clone(),
        &request_id,
    )) {
        Ok(started) => started,
        Err(error) => return Ok(refused(error, Some(request_id.as_str()))),
    };
    let run_id = started["runId"].as_i64().unwrap_or(0);
    let final_run = match wait_for_run(workspace, dispatcher, wake, run_id, progress) {
        Ok(final_run) => final_run,
        Err(error) => return Ok(refused(error, Some(request_id.as_str()))),
    };
    let status = final_run["status"].as_str().unwrap_or("").to_owned();
    let result = evaluation_result(
        &*lock_db(workspace)?,
        workspace.discovery.trial_ledger(),
        &plan,
        run_id,
        &status,
    );
    Ok(match result {
        Ok(result) => CallOutput {
            document: json!({ "result": result, "requestId": request_id, "finalRun": final_run }),
            exit_code: EXIT_OK,
        },
        Err(error) => refused(error, Some(request_id.as_str())),
    })
}

fn evaluation_result(
    conn: &rusqlite::Connection,
    ledger: Option<&crate::research::trial_ledger::TrialLedger>,
    plan: &EvaluationPlan,
    run_id: i64,
    status: &str,
) -> Result<Value, CommandError> {
    use crate::research::history::{list_attempts, AttemptFilter};
    let attempts = list_attempts(
        conn,
        &AttemptFilter {
            discovery_run_id: Some(run_id),
            limit: Some(2),
            ..AttemptFilter::default()
        },
    )
    .map_err(CommandError::from)?;
    let [attempt] = attempts.as_slice() else {
        return Err(validation(format!(
            "run {run_id} is not a single-candidate evaluation ({} attempts)",
            attempts.len()
        )));
    };
    if attempt.dataset_id != plan.dataset_id {
        return Err(validation(format!(
            "run {run_id} evaluated dataset {}, not {}",
            attempt.dataset_id, plan.dataset_id
        )));
    }
    let evaluated =
        repositories::get_strategy_by_id(conn, attempt.strategy_id).map_err(CommandError::from)?;
    let event_ids = {
        let mut statement = conn
            .prepare(
                "SELECT trial_event_id FROM research_attempts
                  WHERE discovery_run_id = ?1 AND trial_event_id IS NOT NULL
                  ORDER BY candidate_index",
            )
            .map_err(sql_error)?;
        let ids = statement
            .query_map([run_id], |row| row.get::<_, String>(0))
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .map_err(sql_error)?;
        ids
    };
    let dataset_trial_count = dataset_trial_count(ledger, &plan.dataset_hash)?;

    let (outcome, search, record) = if status == "completed" {
        let record_id = attempt
            .outcome
            .as_ref()
            .and_then(|outcome| outcome.get("recordId"))
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                validation(format!(
                    "run {run_id} completed without a validation record link"
                ))
            })?;
        let stored = stored_validation_record(conn, record_id)?;
        if stored.discovery_run_id != Some(run_id)
            || stored.strategy_id != attempt.strategy_id
            || stored.dataset_id != attempt.dataset_id
        {
            return Err(validation(format!(
                "validation record {record_id} does not belong to run {run_id}"
            )));
        }
        let evidence = json!({
            "gatePassed": stored.gate_passed,
            "score": stored.score,
            "train": stored.record["trainMetrics"],
            "validation": stored.record["validationMetrics"],
        });
        let mut outcome = evidence.clone();
        outcome["validationRecordId"] = json!(stored.id);
        // SCORE-AGENT-001: beside the record, never inside it (§3.2).
        let search = search_view(&stored, dataset_trial_count)?;
        let record = evaluation_record(
            plan,
            &evaluated.strategy_hash,
            evidence,
            dataset_trial_count,
        )?;
        (outcome, search, record)
    } else {
        (Value::Null, Value::Null, Value::Null)
    };
    Ok(json!({
        "runId": run_id,
        "status": status,
        "dataset": { "datasetId": plan.dataset_id, "datasetHash": plan.dataset_hash },
        "sourceStrategy": {
            "strategyId": plan.source_strategy_id,
            "strategyHash": plan.source_strategy_hash,
        },
        "evaluatedStrategy": {
            "strategyId": evaluated.id,
            "strategyHash": evaluated.strategy_hash,
        },
        "outcome": outcome,
        "trials": { "datasetTrialCount": dataset_trial_count, "eventIds": event_ids },
        "search": search,
        "record": record,
    }))
}

/// §3 `agent-evaluation-record-v1`: no workspace serial, run id, path or
/// time, so records from different workspaces compare directly.
fn evaluation_record(
    plan: &EvaluationPlan,
    evaluated_strategy_hash: &str,
    outcome: Value,
    dataset_trial_count: u64,
) -> Result<Value, CommandError> {
    use sha2::{Digest, Sha256};
    let mut config = plan.config.clone();
    if let Some(dataset) = config.get_mut("dataset").and_then(Value::as_object_mut) {
        dataset.remove("id");
    }
    let encoded = crate::identity::canonical_bytes(&outcome).map_err(CommandError::from)?;
    let digest = format!("sha256:{}", hex::encode(Sha256::digest(&encoded)));
    Ok(json!({
        "recordVersion": EVALUATION_RECORD_VERSION,
        "engine": {
            "serviceVersion": env!("CARGO_PKG_VERSION"),
            "catalogVersion": CATALOG_VERSION,
            "contracts": plan.config["contracts"],
        },
        "inputs": {
            "datasetHash": plan.dataset_hash,
            "sourceStrategyHash": plan.source_strategy_hash,
            "evaluatedStrategyHash": evaluated_strategy_hash,
            "strategy": plan.strategy,
            "config": config,
            "rootSeed": plan.root_seed,
            "holdingAllowanceBars": plan.holding_allowance_bars,
        },
        "outcome": outcome,
        "trials": { "datasetTrialCount": dataset_trial_count },
        "outcomeDigest": digest,
    }))
}

/// §3 N2: where a record is committed in the repository, relative to its root.
pub fn evaluation_record_path(record: &Value) -> Option<String> {
    let prefix = |key: &str| {
        record["inputs"][key]
            .as_str()
            .and_then(|hash| hash.split_once(':'))
            .map(|(_, hex)| hex.chars().take(12).collect::<String>())
            .filter(|hex| hex.len() == 12)
    };
    Some(format!(
        "research-runs/agent/{}/{}-{}.json",
        prefix("datasetHash")?,
        prefix("evaluatedStrategyHash")?,
        record["inputs"]["rootSeed"].as_u64()?
    ))
}

/// The `--record-out` file: pretty JSON, LF line endings, trailing newline.
pub fn record_file_text(record: &Value) -> String {
    let mut text = serde_json::to_string_pretty(record).unwrap_or_default();
    text.push('\n');
    text
}

// ---------- research history and campaign reads (AGENT-API-6a) ----------

/// The columns `result.list` / `result.get` project (`summary_json`).
const SUMMARY_SELECT: &str = "SELECT id, strategy_id, dataset_id, segment, start_time, end_time,
        net_return, cagr, max_drawdown, sharpe, sortino, calmar, win_rate,
        trade_count, profit_factor, avg_trade_return, median_trade_return,
        exposure, turnover, largest_win, largest_loss, consecutive_losses,
        gate_passed, score, created_at
   FROM backtest_summary";

fn summary_json(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut metrics = serde_json::Map::new();
    for (index, key) in SUMMARY_METRICS.iter().enumerate() {
        let value = if matches!(*key, "tradeCount" | "consecutiveLosses") {
            json!(row.get::<_, Option<i64>>(6 + index)?)
        } else {
            json!(row.get::<_, Option<f64>>(6 + index)?)
        };
        metrics.insert((*key).to_owned(), value);
    }
    Ok(json!({
        "summaryId": row.get::<_, i64>(0)?,
        "strategyId": row.get::<_, i64>(1)?,
        "datasetId": row.get::<_, i64>(2)?,
        "segment": row.get::<_, String>(3)?,
        "startTime": row.get::<_, i64>(4)?,
        "endTime": row.get::<_, i64>(5)?,
        "metrics": metrics,
        "gatePassed": row.get::<_, Option<bool>>(22)?,
        "score": row.get::<_, Option<f64>>(23)?,
        "createdAt": row.get::<_, String>(24)?,
    }))
}

/// The desktop's default attempt / hypothesis page.
pub const DEFAULT_ATTEMPT_PAGE: i64 = 100;

/// B1, fail-closed: every `outcome_json` the runner writes uses only these
/// keys (completed: the first five; failed: `error`; skipped: `reason`).
pub const ATTEMPT_OUTCOME_KEYS: [&str; 7] = [
    "recordId",
    "trainSummaryId",
    "validationSummaryId",
    "gatePassed",
    "score",
    "error",
    "reason",
];

/// B1/B7, fail-closed: the top-level keys of a `candidate-result-v1/v2`
/// artifact (`discovery_runner::store_candidate_artifact`). The runner never
/// builds a Test backtest, and walk-forward folds stay inside the outer
/// Train range (docs/research-walk-forward-v1.md); anything else refuses
/// the read, and the embedded validation record must pass B7 too.
pub const CANDIDATE_RESULT_KEYS: [&str; 11] = [
    "version",
    "attemptKey",
    "runId",
    "candidateIndex",
    "strategy",
    "dataset",
    "train",
    "validation",
    "record",
    "digest",
    "walkForward",
];

fn first_foreign_key<'a>(value: &'a Value, allowed: &[&str]) -> Option<&'a str> {
    value
        .as_object()?
        .keys()
        .map(String::as_str)
        .find(|key| !allowed.contains(key))
}

/// One attempt row, refused if its outcome carries an unknown key.
fn attempt_json(attempt: &crate::research::history::AttemptRow) -> Result<Value, CommandError> {
    if let Some(outcome) = &attempt.outcome {
        if !outcome.is_object() {
            return Err(validation(format!(
                "attempt {} has a non-object outcome; refused (B1)",
                attempt.id
            )));
        }
        if let Some(key) = first_foreign_key(outcome, &ATTEMPT_OUTCOME_KEYS) {
            return Err(validation(format!(
                "attempt {} outcome carries {key:?}, outside the allowlist (B1); refused",
                attempt.id
            )));
        }
    }
    serde_json::to_value(attempt).map_err(|error| validation(error.to_string()))
}

/// B1/B7 for a result artifact: closed top level, closed segment objects,
/// and the embedded record row with its document on the validation-record
/// allowlist.
pub fn check_artifact_keys(attempt_id: i64, document: &Value) -> Result<(), CommandError> {
    let refuse = |what: String| {
        Err(validation(format!(
            "attempt {attempt_id} result {what}, outside the Train/Validation allowlist (B1); the result is refused whole"
        )))
    };
    if !document.is_object() {
        return refuse("is not a JSON object".into());
    }
    if let Some(key) = first_foreign_key(document, &CANDIDATE_RESULT_KEYS) {
        return refuse(format!("carries {key:?}"));
    }
    for segment in ["train", "validation"] {
        if let Some(key) = document
            .get(segment)
            .and_then(|value| first_foreign_key(value, &["summary", "trades"]))
        {
            return refuse(format!("{segment} carries {key:?}"));
        }
    }
    // The embedded record is the stored `validation_records` row (snake_case
    // columns, the document as `record_json` text): its columns are closed,
    // and the document inside must pass B7.
    let Some(row) = document.get("record") else {
        return Ok(());
    };
    if !row.is_object() {
        return refuse("record is not a JSON object".into());
    }
    if let Some(key) = first_foreign_key(row, &ARTIFACT_RECORD_ROW_KEYS) {
        return refuse(format!("record carries {key:?}"));
    }
    let text = row["record_json"].as_str().ok_or_else(|| {
        validation(format!(
            "attempt {attempt_id} result record has no record_json text"
        ))
    })?;
    let record: Value = parse_stored_json(text).map_err(|error| {
        validation(format!(
            "attempt {attempt_id} result record_json is not valid JSON: {error}"
        ))
    })?;
    // The artifact is written before the record row exists, so the embedded
    // row has no id yet; name the attempt instead.
    check_record_keys(attempt_id, &record).map_err(|error| {
        validation(error.message.replacen(
            &format!("validation record {attempt_id}"),
            &format!("attempt {attempt_id} result record"),
            1,
        ))
    })
}

/// The `ValidationRecordRow` columns a result artifact embeds as `record`.
pub const ARTIFACT_RECORD_ROW_KEYS: [&str; 9] = [
    "id",
    "strategy_id",
    "dataset_id",
    "record_version",
    "gate_passed",
    "score",
    "record_json",
    "created_at",
    "discovery_run_id",
];

/// `campaign.preview`: the desktop's preview (validate the draft, then
/// resolve each declared instrument against its exact snapshot), built from
/// the same shared pieces; nothing is stored.
fn campaign_preview(
    conn: &rusqlite::Connection,
    declaration: &Value,
) -> Result<Value, CommandError> {
    let frozen = alpha_factor_forge::discovery_core::campaign::freeze_campaign(declaration)
        .map_err(|error| validation(error.to_string()))?;
    let ids: Vec<String> = frozen.document()["instruments"]
        .as_array()
        .map(|instruments| {
            instruments
                .iter()
                .filter_map(|instrument| instrument["instrumentId"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let instruments: Vec<Value> = ids
        .into_iter()
        .map(
            |instrument_id| match crate::research::campaign_snapshot::resolve_campaign_instrument(
                conn,
                &frozen,
                &instrument_id,
            ) {
                Ok(resolved) => json!({
                    "instrumentId": instrument_id,
                    "resolved": true,
                    "barCount": resolved.bar_count,
                    "error": null,
                }),
                Err(error) => json!({
                    "instrumentId": instrument_id,
                    "resolved": false,
                    "barCount": null,
                    "error": error.to_string(),
                }),
            },
        )
        .collect();
    Ok(json!({ "campaignId": frozen.campaign_id(), "instruments": instruments }))
}

// ---------- reports (AGENT-API-6b) ----------

pub const AGENT_REPORT_VERSION: &str = "agent-report-v1";
const REPORT_APP: &str = "AlphaFactorForge";
/// The desktop's trades CSV columns (`src/services/reportExport.ts`) without
/// `bars`, which stored trades do not carry, plus the exit `reason`.
pub const REPORT_CSV_COLUMNS: [&str; 10] = [
    "entry_time",
    "entry_time_iso",
    "exit_time",
    "exit_time_iso",
    "side",
    "entry_price",
    "exit_price",
    "pnl",
    "pnl_pct",
    "reason",
];

/// An attempt's result document, or why it cannot be read (missing or
/// altered file, invalid JSON, no artifact store).
fn read_artifact(
    artifacts: Option<&crate::research::artifacts::ArtifactStore>,
    reference: &crate::research::artifacts::ArtifactRef,
) -> Result<Value, String> {
    let store = artifacts.ok_or("this workspace keeps no result artifacts")?;
    let bytes = store.read(reference).map_err(|error| error.to_string())?;
    let text =
        std::str::from_utf8(&bytes).map_err(|error| format!("artifact is not UTF-8: {error}"))?;
    parse_stored_json(text).map_err(|error| format!("artifact is not valid JSON: {error}"))
}

/// `Date.prototype.toISOString` for a millisecond UTC timestamp.
pub fn iso_millis(ms: i64) -> Option<String> {
    use chrono::TimeZone;
    chrono::Utc
        .timestamp_millis_opt(ms)
        .single()
        .map(|time| time.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// RFC-4180-style: quote a cell only when it holds a comma, quote or newline.
fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A JSON scalar as one CSV cell: numbers in their JSON form, strings as
/// they are, null as empty.
fn csv_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => csv_cell(text),
        other => csv_cell(&other.to_string()),
    }
}

/// The report text for one segment of a checked result document. Nothing in
/// it depends on the workspace (no ids, paths or times), so the same
/// evaluation in two workspaces gives byte-identical reports (B8).
fn report_text(
    conn: &rusqlite::Connection,
    document: &Value,
    segment: &str,
    format: &str,
) -> Result<String, CommandError> {
    let malformed = |what: &str| validation(format!("result document has no valid {what}"));
    let record: Value = document["record"]["record_json"]
        .as_str()
        .and_then(|text| parse_stored_json(text).ok())
        .ok_or_else(|| malformed("record"))?;
    let metrics = &record[if segment == "train" {
        "trainMetrics"
    } else {
        "validationMetrics"
    }];
    if !metrics["values"].is_object() || !metrics["nonFinite"].is_object() {
        return Err(malformed("segment metrics"));
    }
    let summary = &document[segment]["summary"];
    let trades = document[segment]["trades"]
        .as_array()
        .ok_or_else(|| malformed("trades"))?;
    let dataset_id = document["dataset"]["id"]
        .as_i64()
        .ok_or_else(|| malformed("dataset"))?;
    let dataset = find_dataset(conn, dataset_id)?;
    if document["dataset"]["hash"] != dataset.dataset_hash.as_str() {
        return Err(validation(format!(
            "dataset {dataset_id} no longer has the content this result was computed on"
        )));
    }
    let time = |value: &Value| {
        value
            .as_i64()
            .and_then(iso_millis)
            .map_or(Value::Null, Value::from)
    };
    let trades: Vec<Value> = trades
        .iter()
        .map(|trade| {
            json!({
                "entryTime": trade["entry_time"],
                "exitTime": trade["exit_time"],
                "side": trade["side"],
                "entryPrice": trade["entry_price"],
                "exitPrice": trade["exit_price"],
                "pnl": trade["pnl"],
                "pnlPct": trade["pnl_pct"],
                "reason": trade["reason"],
            })
        })
        .collect();
    let mut text = if format == "csv" {
        let mut lines = vec![REPORT_CSV_COLUMNS.join(",")];
        for trade in &trades {
            lines.push(
                [
                    csv_value(&trade["entryTime"]),
                    csv_value(&time(&trade["entryTime"])),
                    csv_value(&trade["exitTime"]),
                    csv_value(&time(&trade["exitTime"])),
                    csv_value(&trade["side"]),
                    csv_value(&trade["entryPrice"]),
                    csv_value(&trade["exitPrice"]),
                    csv_value(&trade["pnl"]),
                    csv_value(&trade["pnlPct"]),
                    csv_value(&trade["reason"]),
                ]
                .join(","),
            );
        }
        lines.join("\n")
    } else {
        let report = json!({
            "app": REPORT_APP,
            "reportVersion": AGENT_REPORT_VERSION,
            "segment": segment,
            "strategy": {
                "hash": document["strategy"]["hash"],
                "definition": document["strategy"]["definition"],
            },
            "dataset": {
                "hash": dataset.dataset_hash,
                "exchange": dataset.exchange,
                "symbol": dataset.symbol,
                "interval": dataset.interval,
            },
            "range": {
                "startTime": summary["start_time"],
                "startTimeIso": time(&summary["start_time"]),
                "endTime": summary["end_time"],
                "endTimeIso": time(&summary["end_time"]),
            },
            "metrics": metrics["values"],
            "metricsNonFinite": metrics["nonFinite"],
            "tradeCount": trades.len(),
            "trades": trades,
            "assessment": {
                "gatePassed": document["digest"]["gatePassed"],
                "score": document["digest"]["score"],
            },
        });
        serde_json::to_string_pretty(&report).map_err(|error| validation(error.to_string()))?
    };
    text.push('\n');
    Ok(text)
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
    out.push_str("## Use\n\n```bash\nalpha-factor-forge-service commands --json\nalpha-factor-forge-service call <command> --data-dir <workspace> [--payload '<json>' | --payload-file <file>] [--request-id <id>] [--record-out <file>]\n```\n\n");
    out.push_str("- `--data-dir` is the workspace directory (created on first use; defaults to `AFF_DATA_DIR`, then the desktop's data directory). ");
    out.push_str("Every workspace of one user shares the trial registry at `<local data dir>/com.alphafactorforge.trial-ledger` (Linux: `~/.local/share/…`), outside any workspace; keep it for durable trial counts.\n");
    out.push_str("- Each `call` owns the workspace for that one command and releases it. It is refused (exit 2) while the desktop or a service owns the same workspace.\n");
    out.push_str("- Stdout is exactly one JSON document: `{\"result\": …}` or `{\"error\": {\"code\", \"message\", \"retryable\"}}`. Each command declares its `idempotency`: `requestId` commands return `requestId`, and repeating a call with the same `--request-id` replays the first outcome instead of acting twice; `content` commands (`dataset.import`, `strategy.save`, `market.fetch`) do not act twice on the same content.\n");
    out.push_str("- Long-running commands wait in the foreground until the run is paused, completed, failed or cancelled and its coordinator has exited, print progress lines to stderr, and add the final snapshot as `finalRun`. An interrupted run is paused on the next open and can be continued with `discovery.resume`.\n");
    out.push_str("- Exit codes: 0 success; 1 refused (see `error.code`); 2 workspace owned by another host (`error.code` `NotOwner`, retryable once it is released); 3 workspace schema newer than this build; 64 usage. Every exit prints the JSON document.\n");
    out.push_str("- `--record-out <file>` (only `evaluation.run`) writes `result.record` as pretty JSON with LF line endings, creating parent directories; it is a client-side write, and no command takes a path. Commit records as `research-runs/agent/<first 12 hex of datasetHash>/<first 12 hex of evaluatedStrategyHash>-<rootSeed>.json`; never commit the workspace database or raw candles.\n\n");
    out.push_str(
        "## MCP (stdio)\n\n```bash\nalpha-factor-forge-service mcp --data-dir ./workspace\n```\n\n",
    );
    out.push_str("The same catalog served as MCP tools (JSON-RPC 2.0, one message per line; design: [`docs/plans/agent-api-mcp-v1.md`](plans/agent-api-mcp-v1.md)). ");
    out.push_str("Tool names replace `.` with `_` (`dataset.import` is `dataset_import`). Commands with `requestId` idempotency take an optional `requestId` argument. ");
    out.push_str("A refused command is a tool result with `isError: true` carrying the same JSON document `call` prints; each tool call owns the workspace only for that call. ");
    out.push_str("There is no `--record-out`: `evaluation_run` returns the record in its result, and the agent writes it under `research-runs/agent/` itself. ");
    out.push_str("Claude Code configuration (`.mcp.json`, after building the binary; never name the server `memory`):\n\n");
    out.push_str("```json\n{\n  \"mcpServers\": {\n    \"alphafactorforge\": {\n      \"command\": \"alpha-factor-forge/src-tauri/target/debug/alpha-factor-forge-service\",\n      \"args\": [\"mcp\", \"--data-dir\", \"./workspace\"]\n    }\n  }\n}\n```\n\n");
    out.push_str("## Evaluate a strategy\n\n");
    out.push_str("```bash\nalpha-factor-forge-service call dataset.import --data-dir ./workspace --payload-file candles.json     # result.datasetId\nalpha-factor-forge-service call strategy.save --data-dir ./workspace --payload-file strategy.json    # result.strategyId\nalpha-factor-forge-service call evaluation.run --data-dir ./workspace --payload '{\"strategyId\":1,\"datasetId\":1}'\n```\n\n");
    out.push_str("Start both files from the example of their command below. Every example there runs as written: only the values marked `<…>` have to be filled in, from the command that the mark names, and the ids are those of a workspace whose first dataset is your own. ");
    out.push_str("`strategy.validate` checks a strategy without saving it, and `dataset.list` shows what is already there.\n\n");
    out.push_str("No candles yet? `market.fetch` downloads them from Binance as a dataset. A year of 1h bars is enough for a first look: `--payload '{\"instrumentId\":\"crypto:binance:BTCUSDT\",\"interval\":\"1h\",\"from\":\"2025-01-01\",\"to\":\"2025-12-31\"}'`. ");
    out.push_str("It needs `data.binance.vision` to be reachable, and `api.binance.com` for about the last two days. Without them, ask the person for the access or for a file; invented candles say nothing about a strategy. ");
    out.push_str("Set `feePct` 0.1 and `slipPct` 0.02 for it: the maintainer confirmed these costs (docs/research-costs-v1.md), and a result with lower ones says too much.\n\n");
    out.push_str("The evaluation is a single-candidate discovery run under the frozen agent profile; contract: [`docs/plans/agent-api-evaluation-v1.md`](plans/agent-api-evaluation-v1.md). ");
    out.push_str("Its `outcome` is read from the validation record that this run itself wrote, so a replay by `--request-id` always answers with that run. ");
    out.push_str("The record's `outcomeDigest` is `sha256` of the canonical encoding of `record.outcome`: rerunning the same `inputs` on the same data in any workspace must give the same digest. ");
    out.push_str("Report `trials.datasetTrialCount` with every score: the score's data-mining penalty counts only one run, so it does not grow as one dataset is evaluated again and again.\n\n");
    out.push_str("A strategy that closes no Validation trades is rejected: the last Gate criterion says so and the record's `benchmark.randomEntry` is null. ");
    out.push_str("A record whose `contracts.gate` is `gate-v1` compared the strategy with random long trades that use all the capital. For a strategy that goes short or both ways, or uses part of the capital, evaluate it again instead of quoting that Gate.\n\n");
    out.push_str("### Search cost (non-authoritative)\n\n");
    out.push_str("A completed, gate-passing evaluation also returns `search` (`agent-search-cost-v1`; design: [`docs/plans/score-agent-001-v1.md`](plans/score-agent-001-v1.md)): `scoreAtSearch` is the same score-v1 score with its data-mining N raised to `max(N, K)`, K being the dataset's current `datasetTrialCount`, so the more you have tried a dataset the more each score there is discounted. ");
    out.push_str("Weight and cap come from the record's own score breakdown. `search` is computed when read: it is never stored in the record, never part of `outcomeDigest`, and never used to rank, gate or promote. ");
    out.push_str("To compare earlier evaluations at today's count, call `evaluation.searchCost` on their validation records instead of re-running them. ");
    out.push_str("A low `scoreAtSearch` does not mean a strategy failed and a high one passes no test: the multiple-testing correction that counts is confirmation's (P13).\n\n");
    out.push_str("## Run a campaign\n\n");
    out.push_str("A campaign states the data, the sample lengths and the statistics before any result is seen. Data from `market.fetch` serves one; imported candles do not.\n\n");
    out.push_str("1. `market.fetch`, for example the year above. Keep `result.snapshotId` and `result.dataset`.\n");
    out.push_str("2. Fill the example of `campaign.freeze`: `snapshotId`, `datasetHash`, `fromMs` and `toMs` (the dataset's `startTime` and `endTime`), `listedAtMs` (from `market.instrument.list`), and your own reason in `rationale`. `campaign.preview` takes the same declaration, stores nothing and says what does not fit.\n");
    out.push_str("3. `campaign.freeze`. Its `campaignId` stands for exactly this declaration.\n");
    out.push_str("4. `campaign.start` with your strategies, that `campaignId` and the dataset's `id` and hash. B5 sets the lowest costs. It waits until the run ends.\n");
    out.push_str("5. `campaign.admission` says whether the sample and the number of trials were enough (`ELIGIBLE`), and `validation.list` which candidates passed the Gate. Neither confirms a strategy: that is P13's work and not offered here.\n\n");
    out.push_str("Then repeat the passing strategies with twice the slippage (`slipPct` 0.04). One that only works with low costs is not a finding.\n\n");
    out.push_str("## Boundary rules\n\n");
    out.push_str("- **B1**: results never include Test or full-range evidence: `evaluation.run` returns Train/Validation metrics only, `result.list` filters the `test` and `full` segments out in the database query, `result.get` refuses them, and research history (attempt outcomes and result documents) is read through fixed allowlists that refuse a row whole rather than filter it.\n");
    out.push_str("- **B2**: candles are readable only before the earliest bar that can ever be Test (`agentVisibleBars`, the Test start at embargo 0). Split plans expose bar ranges, never Test results.\n");
    out.push_str("- **B4**: every evaluation registers its trial in the trial registry, and `trials.datasetTrialCount` counts the effective trials on that dataset (a replay by request id adds none).\n");
    out.push_str("- **B5**: a discovery or campaign start must carry the frozen default `gateConfig`/`scoreConfig` and pin the current Gate (`gate-v2` with `random-entry-v2`); `evaluation.run` accepts only `strategyId`, `datasetId`, `rootSeed` and `holdingAllowanceBars`. Agents cannot tune the gate. A campaign on Binance data must also assume at least the costs that the maintainer confirmed: `feePct` 0.1 and `slipPct` 0.02 (docs/research-costs-v1.md).\n");
    out.push_str("- **B6**: agents save only params strategies, as `source` `ai` and `lifecycle` `candidate`; code, blocks and DSL library saves are refused, an identical existing strategy is never renamed or relabelled, a strategy that a person saved cannot be hidden, and `evaluation.run` evaluates params strategies only. DSL bases in `discovery.start`/`campaign.start` configs should be `strategy-dsl-v2` (three-valued logic; docs/strategy-dsl-contract.md): a new run refuses a `strategy-dsl-v1` document that uses `NOT`, whose warm-up bars would otherwise fire signals (DSL-WARMUP-NOT-001). `strategy.validate`, `strategy.save` and every new run also refuse a number the runner's storage would change, naming its field: write numbers with at most 15 significant digits, and when an axis computes such a value (`min + i * step`), change that axis's `min` or `step` (NUMERIC-JSON-002b). A new run also refuses a dataset whose price changes by a factor of 1.6 or more between two bars before the Test part: a split, a redenominated token, or another coin under the same symbol (docs/market-data-quality-contract.md §8). Import prices adjusted for it, or only the bars on one side.\n");
    out.push_str("- **B7**: `validation.get` and `research.attempt.get` return a validation record, and `evaluation.searchCost` reads one, only if every top-level key of its document is on the Train/Validation allowlist; otherwise the whole answer is refused.\n");
    out.push_str("- **B8**: `evaluation.run` returns an `agent-evaluation-record-v1` reproducibility record without workspace serials, run ids, paths or times, and `report.build` text (`agent-report-v1` JSON or trades CSV) carries none either, so the same evaluation gives byte-identical reports in any workspace. Numbers read from stored documents (records, result artifacts) are parsed with correctly rounded binary64 arithmetic, so they equal what the engine stored.\n");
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
            [
                "evaluation.run",
                "discovery.start",
                "discovery.resume",
                "campaign.start"
            ]
        );
        let b5: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B5"))
            .map(|e| e.name)
            .collect();
        assert_eq!(b5, ["evaluation.run", "discovery.start", "campaign.start"]);
        let b1: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B1"))
            .map(|e| e.name)
            .collect();
        assert_eq!(
            b1,
            [
                "evaluation.run",
                "validation.list",
                "validation.get",
                "evaluation.searchCost",
                "result.list",
                "result.get",
                "research.attempt.list",
                "research.attempt.get",
                "report.build"
            ]
        );
        let b7: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B7"))
            .map(|e| e.name)
            .collect();
        assert_eq!(
            b7,
            [
                "validation.get",
                "evaluation.searchCost",
                "research.attempt.get",
                "report.build"
            ]
        );
        let b8: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B8"))
            .map(|e| e.name)
            .collect();
        assert_eq!(b8, ["evaluation.run", "report.build"]);
        let reads_only: Vec<&str> = entries
            .iter()
            .filter(|e| e.name.starts_with("research.") || e.name.starts_with("result."))
            .filter(|e| e.kind != Kind::Read)
            .map(|e| e.name)
            .collect();
        assert!(
            reads_only.is_empty(),
            "history and results are read-only: {reads_only:?}"
        );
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
        assert_eq!(of("market.fetch"), "content");
        assert_eq!(
            of("evaluation.run"),
            "requestId",
            "a host-built run is still a request"
        );
        assert_eq!(of("validation.get"), "none");
        assert_eq!(
            of("evaluation.searchCost"),
            "none",
            "a read, though it reads a live count"
        );
        let b6: Vec<&str> = entries
            .iter()
            .filter(|e| e.boundary.contains(&"B6"))
            .map(|e| e.name)
            .collect();
        assert_eq!(
            b6,
            [
                "strategy.validate",
                "strategy.save",
                "strategy.setHidden",
                "evaluation.run"
            ]
        );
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
                "dataset.candles",
                "market.fetch"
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

    /// An agent starts at one of these two files; without the link it finds the
    /// API only by searching.
    #[test]
    fn the_repository_entry_files_lead_to_the_agent_api() {
        for file in ["AGENTS.md", "README.md"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(file);
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                text.contains(AGENT_API_DOC),
                "{file} must name {AGENT_API_DOC}"
            );
        }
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
                record_out: None,
            })
        );
        assert_eq!(
            parse_args(&["call", "--payload-file=p.json", "events.read"]).unwrap(),
            Cli::Call(CallArgs {
                command: "events.read".into(),
                data_dir: None,
                payload: CallPayload::File("p.json".into()),
                request_id: None,
                record_out: None,
            })
        );
        assert_eq!(
            parse_args(&["call", "evaluation.run", "--record-out", "r/e.json"]).unwrap(),
            Cli::Call(CallArgs {
                command: "evaluation.run".into(),
                data_dir: None,
                payload: CallPayload::Default,
                request_id: None,
                record_out: Some("r/e.json".into()),
            })
        );
        assert_eq!(parse_args(&["mcp"]).unwrap(), Cli::Mcp { data_dir: None });
        for args in [&["mcp", "--data-dir", "ws"][..], &["mcp", "--data-dir=ws"]] {
            assert_eq!(
                parse_args(args).unwrap(),
                Cli::Mcp {
                    data_dir: Some(PathBuf::from("ws"))
                },
                "{args:?}"
            );
        }
        for bad in [
            &["mcp", "ws"][..],
            &["mcp", "--data-dir"],
            &["mcp", "--payload", "{}"],
            &["call"][..],
            &["call", "a", "b"],
            &["call", "a", "--payload", "{}", "--payload-file", "f"],
            &["call", "a", "--payload"],
            &["call", "a", "--unknown"],
            &["call", "discovery.start", "--record-out", "r.json"],
            &["call", "evaluation.run", "--record-out"],
        ] {
            assert!(parse_args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_interval_must_be_the_most_common_distance_between_bars() {
        const HOUR: i64 = 3_600_000;
        let bars = |hours: &[i64]| -> Vec<Candle> {
            hours
                .iter()
                .map(|hour| Candle {
                    timestamp: 1_600_000_000_000 + hour * HOUR,
                    open: 1.0,
                    high: 1.0,
                    low: 1.0,
                    close: 1.0,
                    volume: 1.0,
                })
                .collect()
        };
        // Gaps do not change it, and nothing contradicts a single bar.
        for hours in [&[0, 1, 2, 3][..], &[0, 1, 2, 9, 10, 40], &[0]] {
            assert!(check_interval("1h", &bars(hours)).is_ok(), "{hours:?}");
        }
        // On a tie the shorter distance is the bar and the longer one a gap.
        assert!(check_interval("1h", &bars(&[0, 4, 5])).is_ok());
        assert!(check_interval("4h", &bars(&[0, 4, 5])).is_err());
        // More bars four hours apart than one: the hour is the odd one out.
        assert!(check_interval("4h", &bars(&[0, 4, 5, 9])).is_ok());
        // Two hours is regular, but no supported interval says so.
        let error = check_interval("1h", &bars(&[0, 2, 4])).unwrap_err();
        assert!(
            error.message.ends_with("the bars are 7200000 ms apart"),
            "{}",
            error.message
        );
        assert!(check_interval("2h", &bars(&[0, 2, 4])).is_err());
    }

    #[test]
    fn stored_documents_are_read_with_correctly_rounded_numbers() {
        let token = "0.0036944444444444438";
        let exact: f64 = token.parse().unwrap();
        let default: Value = serde_json::from_str(&format!("[{token}]")).unwrap();
        assert_ne!(
            default[0].as_f64().unwrap(),
            exact,
            "premise: serde_json's default parse is an ulp off for this token"
        );
        let stored =
            parse_stored_json(&format!("{{\"v\":[{token}],\"n\":3,\"s\":\"x\"}}")).unwrap();
        assert_eq!(stored["v"][0].as_f64().unwrap(), exact);
        assert_eq!(stored["n"], json!(3), "integers stay integers");
        assert_eq!(stored["s"], "x");
        assert!(
            parse_stored_json("{\"a\":1,\"a\":2}").is_err(),
            "duplicate keys refused"
        );
    }

    #[test]
    fn report_times_and_cells_match_the_desktop_formatters() {
        // `Date.prototype.toISOString` values.
        assert_eq!(iso_millis(0).unwrap(), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso_millis(1_600_000_000_000).unwrap(),
            "2020-09-13T12:26:40.000Z"
        );
        assert_eq!(
            iso_millis(1_600_000_000_123).unwrap(),
            "2020-09-13T12:26:40.123Z"
        );
        assert_eq!(iso_millis(-1).unwrap(), "1969-12-31T23:59:59.999Z");
        assert_eq!(
            iso_millis(951_782_400_000).unwrap(),
            "2000-02-29T00:00:00.000Z"
        );
        // reportExport.ts `csvCell`: quote only on comma, quote or newline.
        assert_eq!(csv_cell("signal"), "signal");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"x\""), "\"say \"\"x\"\"\"");
        assert_eq!(csv_cell("a\nb"), "\"a\nb\"");
        assert_eq!(csv_value(&Value::Null), "");
        assert_eq!(
            csv_value(&json!(0.30000000000000004)),
            "0.30000000000000004"
        );
        assert_eq!(csv_value(&json!(42)), "42");
    }

    #[test]
    fn non_start_commands_and_unparseable_configs_are_left_to_the_dispatcher() {
        assert!(check_agent_profile("discovery.progress", &json!({ "runId": 1 })).is_ok());
        assert!(check_agent_profile("discovery.start", &json!({ "not": "a config" })).is_ok());
        assert!(check_agent_profile("campaign.start", &json!({})).is_ok());
    }

    #[test]
    fn a_campaign_on_binance_data_assumes_at_least_the_confirmed_costs() {
        let check = |command: &str, instrument: &str, fee: f64, slip: f64| {
            let mut config = agent_examples::campaign_config();
            config["dataset"]["contentHash"] = json!(format!("dataset-content-v2:{:064x}", 1));
            for costs in ["/benchmarkCosts", "/bases/0/strategy"] {
                let costs = config.pointer_mut(costs).unwrap();
                costs["feePct"] = json!(fee);
                costs["slipPct"] = json!(slip);
            }
            assert!(parse_discovery_config(&config, PROFILE_PARSE_CORES).is_ok());
            let payload = match command {
                "campaign.start" => json!({ "instrumentId": instrument, "config": config }),
                _ => config,
            };
            check_agent_profile(command, &payload)
        };
        let bitcoin = "crypto:binance:BTCUSDT";
        for (fee, slip) in [(0.1, 0.02), (0.1, 0.04), (0.2, 0.02)] {
            assert!(check("campaign.start", bitcoin, fee, slip).is_ok());
        }
        for (fee, slip) in [(0.099, 0.02), (0.1, 0.019), (0.0, 0.0), (0.0, 1.0)] {
            let error = check("campaign.start", bitcoin, fee, slip).unwrap_err();
            assert!(
                error.message.contains("feePct 0.1 and slipPct 0.02"),
                "{}",
                error.message
            );
        }
        // These costs say nothing about another market, and exploring is free.
        assert!(check("campaign.start", "tw-etf:twse:0050", 0.0, 0.0).is_ok());
        assert!(check("discovery.start", bitcoin, 0.0, 0.0).is_ok());
    }

    #[test]
    fn the_confirmed_costs_are_those_of_the_maintainers_page() {
        let page = include_str!("../../../../docs/research-costs-v1.md");
        for (name, value) in [
            ("feePct", agent_market::CONFIRMED_FEE_PCT),
            ("slipPct", agent_market::CONFIRMED_SLIP_PCT),
        ] {
            assert!(page.contains(&format!("| `{name}` | {value} |")), "{name}");
        }
    }
}

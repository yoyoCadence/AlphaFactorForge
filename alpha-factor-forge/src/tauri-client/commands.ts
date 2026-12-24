// FULL — typed wrappers around Tauri `invoke`. The frontend talks to the
// backend ONLY through these functions. No direct SQLite, no direct AI calls.
//
// Uses @tauri-apps/api v2. In a non-Tauri context (e.g. plain `vite` in a
// browser for component dev), `isTauri()` is false and callers should guard.

import { invoke, isTauri } from '@tauri-apps/api/core';
import type { ValidationResult as DslValidationResult } from '../core/strategy-dsl/validator';
// Type-only: the runner's status/count vocabulary is defined once, next to the
// event payloads that share it.
import type { DiscoveryProgressCounts, RunStatus } from './events';

export { isTauri };

/** PARITY-002 (Rust `market/download.rs`). Days are `YYYY-MM-DD` in UTC, both included. */
export interface DownloadRequest {
  instrumentId: string;
  interval: string;
  from: string;
  to: string;
}
export interface DownloadProgress {
  requests: number;
  file: string;
}
export interface DownloadResult {
  /** Null when nothing was imported. */
  datasetId: number | null;
  bars: number;
  missing: { firstMs: number; lastMs: number; bars: number }[];
  /** Files whose checksum or content was refused. */
  refused: string[];
  /** Two files disagree about a bar, so nothing was imported. */
  conflict: boolean;
}

/** P14 (Rust `file_commands.rs`). */
export interface WorkspaceBackup {
  /** The new folder. */
  path: string;
  bytes: number;
  /** Paths in the workspace folder that were left out. */
  notIncluded: string[];
}

// ---- shared shapes (mirror Rust DTOs / SQLite schema) ----
/** Rows of one table that depend on a dataset. */
export interface DatasetUse {
  table: string;
  rows: number;
}
export interface Dataset {
  id?: number;
  exchange: string;
  symbol: string;
  interval: string;
  start_time: number;
  end_time: number;
  candle_count: number;
  source: string;
  dataset_hash: string;
}

export interface Candle {
  timestamp: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

export interface StrategyDef {
  id?: number;
  name: string;
  type: 'params' | 'blocks' | 'code' | 'dsl' | 'ai_dsl';
  dsl_json?: string | null;
  original_definition_json: string;
  param_schema_json?: string | null;
  source: 'manual' | 'sweep' | 'traditional' | 'ai';
  ai_prompt_hash?: string | null;
  strategy_hash: string;
  lifecycle: 'candidate' | 'validated' | 'rejected';
  parent_strategy_id?: number | null;
}

/** A saved strategy. `hidden` keeps it out of the library list, nothing else. */
export interface LibraryStrategy extends StrategyDef {
  hidden: boolean;
}

/** A verified editor view. Original row text/hash remain in getStrategies. */
export interface PreparedSavedStrategy {
  sourceStrategyId: number;
  sourceStrategyHash: string;
  numericPolicy: 'serde-json-default-v1' | 'json-f64-roundtrip-v1';
  interpretedDefinitionJson: string;
}

// One backtest_summary row. snake_case mirrors the SQLite columns / Rust DTO.
// NOTE: core/metrics emits a camelCase `Metrics`; map it onto these fields when
// saving (e.g. netReturn -> net_return). gate_passed/score/*_json are Phase B.
export interface BacktestSummary {
  id?: number;
  strategy_id: number;
  dataset_id: number;
  segment: 'train' | 'validation' | 'test' | 'full';
  start_time: number;
  end_time: number;
  net_return?: number | null;
  cagr?: number | null;
  max_drawdown?: number | null;
  sharpe?: number | null;
  sortino?: number | null;
  calmar?: number | null;
  win_rate?: number | null;
  trade_count?: number | null;
  profit_factor?: number | null;
  avg_trade_return?: number | null;
  median_trade_return?: number | null;
  exposure?: number | null;
  turnover?: number | null;
  largest_win?: number | null;
  largest_loss?: number | null;
  consecutive_losses?: number | null;
  gate_passed?: boolean | null;
  score?: number | null;
  score_breakdown_json?: string | null;
  benchmark_result_json?: string | null;
  created_at?: string;
}

/** `get_backtest_result_detail` result: the pair the database held at one
 *  instant (mirrors Rust `BacktestResultDetail`). */
export interface BacktestResultDetail {
  summary: BacktestSummary;
  trades: TradeRow[];
}

// One validation_records row (PERSIST-001): an append-only immutable decision
// audit snapshot. `record_json` is a self-contained versioned envelope;
// v1 rows remain readable legacy evidence and new writes use v2.
// envelope; gate fail => score null, gate pass => finite score (DB CHECK).
export interface ValidationRecordRow {
  id?: number;
  strategy_id: number;
  dataset_id: number;
  record_version: string;
  gate_passed: boolean;
  score?: number | null;
  record_json: string;
  created_at?: string;
  /** The discovery run that produced this assessment (migration 0003), or
   *  null for a manual save. Read-only: the backend ignores it on writes. */
  discovery_run_id?: number | null;
}

// One closed trade written under a backtest_summary row. `bars` is not part of
// the Phase A schema; fee/slippage remain NULL in Rust until recorded per trade.
export interface TradeRow {
  entry_time: number;
  exit_time: number;
  side: 'LONG' | 'SHORT';
  entry_price: number;
  exit_price: number;
  pnl: number;
  pnl_pct: number;
  reason: string | null;
}

// ---- Database ----
export const db = {
  init: () => invoke<string>('init_database'),
  runMigrations: () => invoke<string>('run_migrations'),
  getDatasets: () => invoke<Dataset[]>('get_datasets'),
  getCandles: (dataset_id: number, from: number, to: number) =>
    invoke<Candle[]>('get_candles', { datasetId: dataset_id, from, to }),
  importCandles: (dataset: Dataset, candles: Candle[]) =>
    invoke<number>('import_candles', { dataset, candles }),
  /** Resolves when it is done, which can take minutes; to null when cancelled. */
  downloadCandles: (request: DownloadRequest) =>
    invoke<DownloadResult | null>('download_candles', { request }),
  /** Null when no download is running. */
  getDownloadProgress: () => invoke<DownloadProgress | null>('get_download_progress'),
  cancelDownload: () => invoke<void>('cancel_download'),
  /** Deletes the dataset unless something depends on it. Resolves to what does. */
  deleteDataset: (dataset_id: number) =>
    invoke<DatasetUse[]>('delete_dataset', { datasetId: dataset_id }),
  /** What the last session left open, as `services/workspaceState` wrote it. */
  getUiState: () => invoke<string | null>('get_ui_state'),
  saveUiState: (stateJson: string) => invoke<void>('save_ui_state', { stateJson }),
  saveStrategy: (strategy: StrategyDef) => invoke<number>('save_strategy', { strategy }),
  /** Every strategy, the hidden ones included. */
  getStrategies: () => invoke<LibraryStrategy[]>('get_strategies'),
  /** Hide a strategy from the library list, or list it again. Its results stay. */
  setStrategyHidden: (strategyId: number, hidden: boolean) =>
    invoke<void>('set_strategy_hidden', { strategyId, hidden }),
  prepareSavedStrategy: (strategyId: number) =>
    invoke<PreparedSavedStrategy>('prepare_saved_strategy', { strategyId }),
  saveBacktestResult: (summary: BacktestSummary, trades: TradeRow[]) =>
    invoke<number>('save_backtest_result', { summary, trades }),
  getBacktestResults: (strategyId?: number) =>
    invoke<BacktestSummary[]>('get_backtest_results', { strategyId }),
  /** P01 Results Explorer: one summary row and its stored trades, read in one
   *  backend transaction. The reader compares `summary` with the row it is
   *  displaying before it shows `trades`, because a re-save of the same
   *  strategy/dataset/segment reuses the id and replaces the rows (the
   *  `created_at` stamp survives the upsert, so only the whole row tells the
   *  two saves apart). `null` when the summary no longer exists. */
  getBacktestResultDetail: (summaryId: number) =>
    invoke<BacktestResultDetail | null>('get_backtest_result_detail', { summaryId }),
  /** PERSIST-001: atomically save Train + Validation summaries/trades and the
   *  immutable validation record in ONE backend transaction. */
  saveValidationRecord: (
    trainSummary: BacktestSummary,
    trainTrades: TradeRow[],
    validationSummary: BacktestSummary,
    validationTrades: TradeRow[],
    record: ValidationRecordRow,
  ) =>
    invoke<number>('save_validation_record', {
      trainSummary,
      trainTrades,
      validationSummary,
      validationTrades,
      record,
    }),
  listValidationRecords: (strategyId?: number) =>
    invoke<ValidationRecordRow[]>('list_validation_records', { strategyId }),
  getValidationRecord: (id: number) => invoke<ValidationRecordRow>('get_validation_record', { id }),
};

// ---- Files ----
export const files = {
  saveReport: (suggestedFilename: string, contents: string) =>
    invoke<string>('save_report', { suggestedFilename, contents }),
  /** Backs the whole workspace up and checks the backup. Takes seconds. */
  backupWorkspace: () => invoke<WorkspaceBackup>('backup_workspace'),
};

// ---- Secrets (Phase C) ----
export const secrets = {
  saveKey: (provider: string, key: string) => invoke<void>('save_ai_api_key', { provider, key }),
  keyStatus: (provider: string) => invoke<boolean>('get_ai_api_key_status', { provider }),
  deleteKey: (provider: string) => invoke<void>('delete_ai_api_key', { provider }),
  testConnection: (provider: string) => invoke<boolean>('test_ai_connection', { provider }),
};

// ---- AI (Phase C) ----
export const ai = {
  generateDSL: (promptContext: unknown) =>
    invoke<unknown>('generate_strategy_dsl', { promptContext }),
  validateDSL: (dsl: unknown) => invoke<DslValidationResult>('validate_strategy_dsl', { dsl }),
};

// ---- Discovery (Phase B) ----

// One `get_discovery_progress` / `get_active_discovery_run` result. Mirrors
// `DiscoveryProgressSnapshot` in `discovery_runner/mod.rs` field for field; the
// counts and status vocabulary are shared with the event payloads, whose shape
// is pinned from both languages (see `events.ts`). The DATABASE is the source of
// truth for progress — events are a fast path — so the UI must be able to
// re-query this at any time, including after dropping an unparseable event.
export interface DiscoveryProgressSnapshot {
  /** `discovery-progress-v1`. */
  version: string;
  runId: number;
  name: string;
  status: RunStatus;
  counts: DiscoveryProgressCounts;
  /** Candidate indexes currently claimed by workers. */
  currentCandidateIndexes: number[];
  bestStrategyId: number | null;
  errorMessage: string | null;
  /** Highest event sequence already emitted, so a late subscriber can tell
   *  whether an incoming event is newer than the snapshot it started from. */
  lastEventSequence: number;
}

export const discovery = {
  start: (config: unknown) => invoke<number>('start_discovery', { config }),
  pause: (runId: number) => invoke<void>('pause_discovery', { runId }),
  resume: (runId: number) => invoke<void>('resume_discovery', { runId }),
  cancel: (runId: number) => invoke<void>('cancel_discovery', { runId }),
  progress: (runId: number) =>
    invoke<DiscoveryProgressSnapshot>('get_discovery_progress', { runId }),
  /** The one non-terminal run, if any. Startup recovery turns an orphaned run
   *  into `paused`, and this is how the frontend rediscovers it instead of
   *  relying on a run id remembered by a window that has since reloaded. */
  getActiveRun: () =>
    invoke<DiscoveryProgressSnapshot | null>('get_active_discovery_run'),
};

// ---- Research history (P05) ----

/** `research_attempts.status` (Rust `AttemptStatus`). Forward-only; the three
 *  terminal states never change again. */
export type ResearchAttemptStatus = 'submitted' | 'running' | 'completed' | 'failed' | 'skipped';

/** The immutable artifact behind a completed attempt (Rust `StoredArtifact`). */
export interface ResearchArtifactRef {
  id: number;
  kind: string;
  sha256: string;
  byteLen: number;
  relativePath: string;
  createdAt: string;
}

/** One research attempt (Rust `AttemptRow`): what was submitted, against
 *  what, on which engine, and what became of it. Frozen once terminal. */
export interface ResearchAttempt {
  id: number;
  attemptKey: string;
  hypothesisId: number;
  strategyId: number;
  datasetId: number;
  discoveryRunId: number | null;
  candidateIndex: number | null;
  status: ResearchAttemptStatus;
  inputFingerprint: Record<string, unknown>;
  engineFingerprint: Record<string, unknown>;
  /** `{recordId, gatePassed, score, ...}` when completed, `{error}` when
   *  failed, `{reason}` when skipped, `null` while pending. */
  outcome: Record<string, unknown> | null;
  resultArtifact: ResearchArtifactRef | null;
  epoch: number | null;
  submittedAt: string;
  finishedAt: string | null;
}

/** A hypothesis frozen before execution (Rust `HypothesisRow`). */
export interface Hypothesis {
  id: number;
  hypothesisHash: string;
  version: string;
  source: 'manual' | 'discovery' | 'ai' | string;
  mechanism: string;
  applicability: Record<string, unknown>;
  failureModes: string;
  strategyHash: string;
  strategyId: number | null;
  parentStrategyId: number | null;
  variationKind: string | null;
  createdAt: string;
}

/** `get_research_attempt`: the attempt, its hypothesis, and — when it
 *  completed with an artifact — the complete `candidate-result-v1/v2` document,
 *  checksum-verified on read. `resultError` is set instead of `result` when
 *  the file is missing or altered: the row is the evidence, the file is not. */
export interface ResearchAttemptDetail {
  attempt: ResearchAttempt;
  hypothesis: Hypothesis | null;
  result: Record<string, unknown> | null;
  resultError: string | null;
}

export interface ResearchAttemptFilter {
  discoveryRunId?: number;
  strategyId?: number;
  datasetId?: number;
  hypothesisId?: number;
  limit?: number;
}

export const research = {
  listAttempts: (filter?: ResearchAttemptFilter) =>
    invoke<ResearchAttempt[]>('list_research_attempts', { filter: filter ?? null }),
  getAttempt: (id: number) => invoke<ResearchAttemptDetail | null>('get_research_attempt', { id }),
  listHypotheses: (limit?: number) => invoke<Hypothesis[]>('list_hypotheses', { limit: limit ?? null }),
  /** Artifact files no row references (a crash between storing and
   *  committing). Identification only; nothing deletes them. */
  listUnreferencedArtifacts: () => invoke<string[]>('list_unreferenced_artifacts'),
};

// ---- Research campaigns (P12d-2d, research-campaign-declaration-v1) ----

/** A P06 instrument revision (Rust `market::registry::InstrumentRow`). */
export interface MarketInstrument {
  id: number;
  instrumentId: string;
  revision: number;
  contentHash: string;
  version: string;
  market: 'crypto' | 'us-etf' | 'tw-etf';
  venue: string;
  symbol: string;
  base: string;
  quote: string;
  assetType: 'spot-crypto' | 'etf';
  sessionCalendarId: string;
  timezone: string;
  lotSize: number | null;
  priceStep: number | null;
  minNotional: number | null;
  /** Inclusive listing instant (ms); `null` = unknown, which cannot resolve. */
  listedFrom: number | null;
  /** Exclusive delisting instant (ms), or `null` when still listed. */
  delistedAt: number | null;
  suspensions: unknown[];
  sourceCapabilities: unknown;
  createdAt: string;
}

/** A P06 snapshot row (Rust `market::snapshot::SnapshotRow`). */
export interface MarketSnapshot {
  id: number;
  snapshotId: string;
  version: string;
  instrumentRowId: number;
  instrumentId: string;
  interval: string;
  datasetId: number;
  datasetHash: string;
  priceBasis: 'raw' | 'adjusted-split' | 'adjusted-total-return';
  calendarId: string;
  corporateActionVersion: string | null;
  costProfileVersion: string | null;
  kind: 'demo' | 'historical' | 'forward-observed';
  status: 'ok' | 'degraded';
  asOf: number;
  coverage: unknown;
  createdAt: string;
}

/** A snapshot as the authoring form offers it. `qualificationEligible` is
 *  the snapshot's own rule; freezing still runs the full P12d-2a check. */
export interface MarketSnapshotOption {
  snapshot: MarketSnapshot;
  qualificationEligible: boolean;
  dataset: {
    id: number;
    interval: string;
    startTime: number;
    endTime: number;
    candleCount: number;
  };
}

/** `preview_research_campaign`: the ID freezing would give and whether each
 *  declared snapshot resolves now. Nothing is stored. */
export interface CampaignPreview {
  campaignId: string;
  instruments: {
    instrumentId: string;
    resolved: boolean;
    barCount: number | null;
    error: string | null;
  }[];
}

export interface CampaignRunSummary {
  runId: number;
  instrumentId: string;
  status: 'ELIGIBLE' | 'NOT_ELIGIBLE';
  createdAt: string;
}

/** Saved row metadata and history. Raw JSON is always unverified display data. */
interface CampaignSummaryBase {
  campaignId: string;
  version: string;
  createdAt: string;
  rawDocumentJson: string;
  runs: CampaignRunSummary[];
}

export type CampaignSummary = CampaignSummaryBase & (
  | { status: 'valid'; reason: null; document: Record<string, unknown> }
  | { status: 'incompatible' | 'corrupt'; reason: string; document: null }
);

/** A campaign run's stored decision (`research-campaign-admission-v1`).
 *  `ELIGIBLE` is never a confirmation PASS. */
export interface CampaignAdmission {
  campaignId: string;
  instrumentId: string;
  batchId: string;
  status: 'ELIGIBLE' | 'NOT_ELIGIBLE';
  /** The full admission report: reasons, snapshot, ledger, precision, walkForward. */
  report: Record<string, unknown>;
  feePct: number;
  slipPct: number;
}

export const campaigns = {
  listInstruments: () => invoke<MarketInstrument[]>('list_market_instruments'),
  listSnapshots: () => invoke<MarketSnapshotOption[]>('list_market_snapshots'),
  /** Validate a draft without storing it. Rejects when it does not freeze. */
  preview: (declaration: unknown) =>
    invoke<CampaignPreview>('preview_research_campaign', { declaration }),
  /** Freeze and store (freezing saves); resolves to the backend-derived ID. */
  freeze: (declaration: unknown) => invoke<string>('freeze_research_campaign', { declaration }),
  list: () => invoke<CampaignSummary[]>('list_research_campaigns'),
  /** Start one declared instrument's run of a stored campaign. */
  start: (config: unknown, campaignId: string, instrumentId: string) =>
    invoke<number>('start_campaign_discovery', { config, campaignId, instrumentId }),
  /** `null` for a run that is not campaign-bound. */
  admission: (runId: number) => invoke<CampaignAdmission | null>('get_campaign_admission', { runId }),
};

// ---- Versioned command envelope (P03b, research-command-v1) ----

/** `research-command-v1` (docs/research-runtime-contract.md §2). Built by
 *  `services/researchCommand.ts`; the backend rejects any other shape. */
export interface CommandEnvelope {
  protocolVersion: 'research-command-v1';
  workspaceId: string;
  requestId: string;
  command: string;
  payload: unknown;
}

/** Contract §2 error codes, exactly as the backend serializes them. */
export type CommandErrorCode =
  | 'UnsupportedProtocol'
  | 'WorkspaceMismatch'
  | 'Unauthorized'
  | 'NotOwner'
  | 'StaleOwner'
  | 'DuplicateRequest'
  | 'Validation'
  | 'NotFound'
  | 'Busy';

/** What `dispatch_research_command` rejects with: structured, never a bare
 *  string, so a caller can act on `code`. `retryable` means "the SAME
 *  requestId may be sent again and can still make progress": true only while
 *  the request is pending (its first attempt is executing or died before
 *  recording anything). A recorded failure is final for its requestId and is
 *  never marked retryable — start a new request instead. */
export interface CommandError {
  code: CommandErrorCode;
  message: string;
  retryable: boolean;
}

/** `research-event-v1` (contract §3): one persistent ledger row. `eventId`
 *  is the reconnect cursor; `payload` is the inner `eventVersion` contract
 *  (today always `discovery-event-v1`). */
export interface EventEnvelope {
  protocolVersion: 'research-event-v1';
  eventId: number;
  epoch: number;
  entity: { kind: string; id: string };
  eventVersion: string;
  channel: string;
  committedAt: string;
  payload: unknown;
}

export interface EventsPage {
  events: EventEnvelope[];
  /** The highest event id ever issued; equals the cursor when nothing follows. */
  lastEventId: number;
  /** The workspace's state version: bumped by every committed change to a
   *  run/job/result (never by ledger rows, receipts, or heartbeats). A reader
   *  that took a snapshot at version `s` and then reads an EMPTY page whose
   *  `stateVersion > s` has missed something the ledger does not hold (an
   *  append that failed) and must take a fresh snapshot. */
  stateVersion: number;
  /** A durable marker that at least one event could not be appended, or null. */
  ledgerGap: { epoch: number; stateVersion: number } | null;
  /** True once this host's ledger sink has failed an append in this process. */
  ledgerDegraded: boolean;
}

/** `discovery.active` / `discovery.progress`: the snapshot and the state
 *  version it is at least as new as. Keep `stateVersion` beside the cursor
 *  you read events from (see `EventsPage.stateVersion`). */
export interface SnapshotResponse<T> {
  run: T;
  stateVersion: number;
}

/** P04b: which host the desktop is (`runtime::host` in Rust).
 *  `desktop-embedded`: the desktop owns the workspace and runs research in
 *  its own process (closing it stops the work). `desktop-connect`: a
 *  background service owns the workspace; the desktop proxies commands and
 *  forwards the service's events, so closing the desktop changes nothing.
 *  `switching`: a hand-over is in progress (or failed and left nothing
 *  usable — `HostStatus.detail` says why). */
export type HostMode = 'desktop-embedded' | 'desktop-connect' | 'switching';
export const HOST_MODES: readonly HostMode[] = ['desktop-embedded', 'desktop-connect', 'switching'];

/** What a caller needs before its first envelope. `holderKind` names whoever
 *  holds the lease (the desktop itself, or the service it proxies);
 *  `hostMode` is the desktop's own mode. */
export interface WorkspaceInfo {
  workspaceId: string;
  epoch: number;
  holderKind: string;
  instanceId: string;
  hostMode: HostMode;
  commandProtocolVersion: string;
  eventProtocolVersion: string;
}

/** `get_host_status` / the two switches (mirrors Rust `HostStatus`). */
export interface HostStatus {
  hostMode: HostMode;
  dataDir: string;
  serviceExecutable: string;
  serviceExecutablePresent: boolean;
  detail: string | null;
}

export const runtime = {
  info: () => invoke<WorkspaceInfo>('get_workspace_info'),
  /** Rejects with a `CommandError` object (see `isCommandError` in
   *  `services/researchCommand.ts`). */
  dispatch: (envelope: CommandEnvelope) =>
    invoke<unknown>('dispatch_research_command', { envelope }),
  hostStatus: () => invoke<HostStatus>('get_host_status'),
  /** Plan §3.1 background mode: the desktop stops taking new work, lets the
   *  running discovery reach a checkpoint, releases the workspace, starts
   *  the service binary beside it, and connects. Resolves with the new
   *  status; rejects with a `CommandError` and the desktop back in whatever
   *  mode it could reach (usually embedded again). */
  enterBackgroundMode: () => invoke<HostStatus>('enter_background_mode'),
  /** The reverse: the service drains to a checkpoint and exits, the desktop
   *  owns the workspace again. */
  exitBackgroundMode: () => invoke<HostStatus>('exit_background_mode'),
};

// DEV/TEST-ONLY in-memory mock of the Tauri data boundary.
//
// Activated only through the `dataClient` seam (`?mock=1` in Vite dev) so that
// browser E2E (Playwright) can drive the real React UI without a Tauri backend.
// This is NOT a product path: state lives in memory only — no localStorage, no
// real SQLite — and it is never used in a Tauri/production build. It does NOT
// replace real Tauri/Rust/SQLite verification (Rust integration tests +
// `cargo tauri dev` smoke still own that).

import type {
  Candle,
  Dataset,
  DatasetUse,
  DownloadProgress,
  DownloadRequest,
  DownloadResult,
  StrategyDef,
  BacktestResultDetail,
  BacktestSummary,
  TradeRow,
  ValidationRecordRow,
  DiscoveryProgressSnapshot,
  HostMode,
  HostStatus,
  Hypothesis,
  ResearchAttempt,
  ResearchAttemptDetail,
  ResearchAttemptFilter,
  CampaignAdmission,
  CampaignPreview,
  CampaignSummary,
  MarketInstrument,
  MarketSnapshotOption,
  LibraryStrategy,
  PreparedSavedStrategy,
} from './commands';
import {
  DISCOVERY_EVENTS,
  DISCOVERY_EVENT_VERSION,
  TERMINAL_RUN_STATUSES,
  parseDiscoveryDoneEvent,
  parseDiscoveryProgressEvent,
  parseDiscoveryResultEvent,
  parseHostEvent,
  parseResnapshotEvent,
  RUNTIME_HOST_EVENT,
  RUNTIME_RESNAPSHOT_EVENT,
  type DiscoveryDoneEvent,
  type HostEvent,
  type ResnapshotEvent,
  type DiscoveryProgressCounts,
  type DiscoveryProgressEvent,
  type DiscoveryResultEvent,
  type InvalidEventHandler,
  type RunStatus,
} from './events';
import { DISCOVERY_HARD_CANDIDATE_CAP, type DiscoveryBase } from '../services/discoveryConfig';
import { countCandidates } from '../services/discoveryRunConfig';
import { prepareDatasetImport, type ImportCandlesInput } from './dbClient';
import { assertValidBundle } from '../services/validationRecord';
import { strategyHashFromDefinitionJson } from '../core/hashing';
import { canonicalize, sha256BytesHex } from '../core/hashing';
import { INTERVAL_MS } from '../services/candleSpacing';
import { makeSampleCandles } from '../services/sampleData';
import { CAMPAIGN_CONTRACTS } from '../services/campaignAuthoring';
import { DISCOVERY_CONFIG_VERSION_V3, parseDiscoveryConfig } from '../services/discoveryConfig';
import { seedHistory } from './mockHistorySeed';

/** Where the mock keeps the workspace state (see `getUiState`). */
type MockGlobal = typeof globalThis & { __mockUiState?: string };
import { assertMockLegacyNumericSupport, LEGACY_NUMERIC_POLICY, manualNumericPolicy } from '../services/manualStrategyDefinition';

/**
 * `?mock=1&seedHistory=1` pre-fills saved history (P01 Results Explorer).
 *
 * The explorer's job is to re-open results that already exist, and the only
 * product writers of validation records are the backend runner and a future
 * manual assessment — neither reachable from a browser E2E. The seed is built
 * by the real composer chain (see `mockHistorySeed.ts`) and written through
 * the mock's own save paths before the first read resolves.
 */
function mockSeedHistory(): boolean {
  return mockSearchParam('seedHistory') === '1';
}

/**
 * P01 acceptance-review controls (`handoffs/2026-09-17-p01-acceptance-review-v1.md`).
 *
 * - `?mock=1&detailDelay=<ms>` delays every `getBacktestResultDetail` response,
 *   which is the only way to have a refresh land while a trade read is in
 *   flight and prove the late response is dropped (R1, late response).
 * - `?mock=1&replaceBeforeDetail=1` re-saves the requested summary — same id,
 *   same trade COUNT, different content — immediately before the first detail
 *   response, simulating another save landing between the explorer's list read
 *   and its trade read (R1, same-count replacement).
 * - `?mock=1&explorerFailOnce=1` rejects the FIRST `getBacktestResults` call
 *   and serves later ones, so a suite can tell "no automatic retry" from
 *   "retried and recovered" (R2).
 * - `?mock=1&explorerRefreshDelay=<ms>` delays subsequent summary-list reads
 *   while leaving the initial read immediate, exposing detail actions on an
 *   old screen during refresh (R1, reverse request ordering).
 * - `?mock=1&researchDetailDelayId=<id>&researchDetailDelay=<ms>` delays one
 *   research-attempt detail, proving an older artifact read cannot replace a
 *   newer selection when responses arrive in reverse order.
 */
function mockDetailDelayMs(): number {
  const raw = mockSearchParam('detailDelay');
  const ms = raw == null ? 0 : Number(raw);
  return Number.isFinite(ms) && ms > 0 ? Math.min(ms, 10_000) : 0;
}

function mockReplaceBeforeDetail(): boolean {
  return mockSearchParam('replaceBeforeDetail') === '1';
}

function mockExplorerFailOnce(): boolean {
  return mockSearchParam('explorerFailOnce') === '1';
}

function mockExplorerRefreshDelayMs(): number {
  const raw = mockSearchParam('explorerRefreshDelay');
  const ms = raw == null ? 0 : Number(raw);
  return Number.isFinite(ms) && ms > 0 ? Math.min(ms, 10_000) : 0;
}

function mockResearchDetailDelay(): { id: number | null; ms: number } {
  const rawId = mockSearchParam('researchDetailDelayId');
  const rawMs = mockSearchParam('researchDetailDelay');
  const id = rawId == null ? NaN : Number(rawId);
  const ms = rawMs == null ? 0 : Number(rawMs);
  return {
    id: Number.isSafeInteger(id) && id > 0 ? id : null,
    ms: Number.isFinite(ms) && ms > 0 ? Math.min(ms, 10_000) : 0,
  };
}

/** Every method of `target` waits for `ready` first; a failed seed therefore
 *  surfaces on the first read instead of as an empty, plausible workspace. */
function afterReady<T extends Record<string, (...args: never[]) => Promise<unknown>>>(
  target: T,
  ready: Promise<unknown>,
): T {
  const gated: Record<string, (...args: never[]) => Promise<unknown>> = {};
  for (const [name, method] of Object.entries(target)) {
    gated[name] = async (...args: never[]) => {
      await ready;
      return method(...args);
    };
  }
  return gated as T;
}

/**
 * E2E-only candle-load controls, read from `?mock=1&candleDelay=<ms>` and
 * `candleFailId=<dataset-id>`.
 *
 * BUG-RESULT-CONTEXT-001 needs a deterministic in-flight dataset load to prove
 * that result actions are disabled while loading and that a late response is
 * discarded, plus a deterministic rejection to prove a failed load cannot
 * reuse the prior dataset's candles/result. Real SQLite reads are fast and
 * reliable enough that these paths are otherwise untestable. The controls live
 * inside the mock (already `import.meta.env.DEV`-gated and absent from
 * production builds), so no product path can observe them.
 */
function mockCandleDelayMs(): number {
  const search = (typeof globalThis !== 'undefined' && globalThis.location?.search) || '';
  const raw = new URLSearchParams(search).get('candleDelay');
  const ms = raw == null ? 0 : Number(raw);
  return Number.isFinite(ms) && ms > 0 ? Math.min(ms, 10_000) : 0;
}

function mockCandleFailureDatasetId(): number | null {
  const search = (typeof globalThis !== 'undefined' && globalThis.location?.search) || '';
  const raw = new URLSearchParams(search).get('candleFailId');
  const id = raw == null ? NaN : Number(raw);
  return Number.isSafeInteger(id) && id > 0 ? id : null;
}

function mockSearchParam(name: string): string | null {
  const search = (typeof globalThis !== 'undefined' && globalThis.location?.search) || '';
  return new URLSearchParams(search).get(name);
}

/** RUNNER-UI-001b-2 pacing between simulated candidates. */
function mockDiscoveryStepMs(): number {
  const raw = mockSearchParam('discoveryStep');
  const ms = raw == null ? 40 : Number(raw);
  return Number.isFinite(ms) && ms >= 0 ? Math.min(ms, 5_000) : 40;
}

/**
 * `?mock=1&discoveryRun=paused` pre-creates a paused run BEFORE the panel
 * mounts, which is the only way to observe recovered-run adoption: startup
 * recovery turns an orphaned run into `paused`, and no product path can create a
 * run and then reload the window inside one E2E.
 */
function mockPreexistingDiscoveryRun(): 'paused' | null {
  return mockSearchParam('discoveryRun') === 'paused' ? 'paused' : null;
}

/**
 * `?mock=1&discoverySubscribeFail=result` rejects that channel's subscription.
 *
 * The PR #102 review found that a rejected `listen` leaked the subscriptions that
 * had already resolved and surfaced only as an unhandled rejection. Real Tauri
 * subscriptions do not fail on demand, so the failure path needs a deterministic
 * trigger to be regression-tested at all.
 */
function mockDiscoverySubscribeFailure(): string | null {
  return mockSearchParam('discoverySubscribeFail');
}

/**
 * `?mock=1&discoveryEmitBeforeStart=1` runs the whole simulated run to
 * completion BEFORE `start` resolves.
 *
 * This is the production ordering, not an artificial one: `DiscoveryRunner::start`
 * emits its first progress event and spawns the coordinator before returning the
 * run id, so a short run can emit results — even finish — while the WebView is
 * still waiting for the command. The default timer-based pacing hides that,
 * which is how the PR #102 review's second finding survived a green suite.
 */
function mockDiscoveryEmitBeforeStart(): boolean {
  return mockSearchParam('discoveryEmitBeforeStart') === '1';
}

/**
 * P04b: `?mock=1&hostMode=desktop-connect` starts the mock desktop already
 * connected to a (simulated) background service; the default is embedded.
 * `&hostSwitchFail=1` makes the next switch fail the way the backend does —
 * rejecting, and reporting the mode it fell back to.
 */
function mockInitialHostMode(): HostMode {
  return mockSearchParam('hostMode') === 'desktop-connect' ? 'desktop-connect' : 'desktop-embedded';
}

function mockHostSwitchFails(): boolean {
  return mockSearchParam('hostSwitchFail') === '1';
}

/**
 * P04b: `?mock=1&discoveryDropDone=1` withholds the run's Done event and
 * posts `runtime://resnapshot` instead — what the connect-mode bridge does
 * when the service's ledger could not store a row (contract §3). The panel
 * must recover the terminal status by re-reading, not by waiting.
 */
function mockDropsDone(): boolean {
  return mockSearchParam('discoveryDropDone') === '1';
}

export function makeMockClient() {
  const candleDelayMs = mockCandleDelayMs();
  const candleFailureDatasetId = mockCandleFailureDatasetId();
  const datasets: Dataset[] = [];
  const candlesByDs = new Map<number, Candle[]>();
  const strategies: LibraryStrategy[] = [];
  const summaries: BacktestSummary[] = [];
  // There is no trades reader yet, but the E2E seam still mirrors SQLite's
  // replace-on-summary-key persistence instead of silently dropping the rows.
  const tradesBySummaryId = new Map<number, TradeRow[]>();
  const validationRecords: ValidationRecordRow[] = [];
  let nextId = 1;
  let download: (DownloadProgress & { cancelled: boolean }) | null = null;
  // `?downloadEarlier=1`: one that began before the page was loaded and runs until it is cancelled.
  if (mockSearchParam('downloadEarlier') === '1') {
    const earlier = { requests: 7, file: 'BTCUSDT-1h-2023-07.zip', cancelled: false };
    download = earlier;
    const timer = globalThis.setInterval(() => {
      if (!earlier.cancelled) return;
      globalThis.clearInterval(timer);
      download = null;
    }, 50);
  }
  const detailDelayMs = mockDetailDelayMs();
  let replaceBeforeDetail = mockReplaceBeforeDetail();
  let failNextResultsRead = mockExplorerFailOnce();
  const explorerRefreshDelayMs = mockExplorerRefreshDelayMs();
  const researchDetailDelay = mockResearchDetailDelay();
  // E2E-only async preparation race; the mock remains absent from production.
  const requestedStrategyDelay = Number(mockSearchParam('strategyPrepareDelay') ?? 0);
  const strategyPrepareDelayMs = Number.isFinite(requestedStrategyDelay) ? Math.min(5000, Math.max(0, requestedStrategyDelay)) : 0;
  let resultsReadCount = 0;

  // P12d-2d-2: snapshots represent records created earlier by the service CLI.
  // Two BTC snapshots share a dataset, making snapshot identity observable in
  // the authoring form. This mock is DEV-only and is never an identity oracle.
  const btc = 'crypto:binance:BTCUSDT';
  const eth = 'crypto:binance:ETHUSDT';
  const mockFrom = 1_735_689_600_000;
  const mockTo = 1_767_222_000_000;
  const marketInstruments: MarketInstrument[] = [btc, eth].map((instrumentId, index) => ({
    id: index + 3, instrumentId, revision: 1, contentHash: 'a'.repeat(64),
    version: 'market-instrument-v1', market: 'crypto', venue: 'binance',
    symbol: index === 0 ? 'BTCUSDT' : 'ETHUSDT', base: index === 0 ? 'BTC' : 'ETH', quote: 'USDT',
    assetType: 'spot-crypto', sessionCalendarId: 'crypto-24x7', timezone: 'UTC',
    lotSize: null, priceStep: null, minNotional: null,
    listedFrom: 1_502_928_000_000, delistedAt: null, suspensions: [], sourceCapabilities: {}, createdAt: '2026-09-30',
  }));
  const marketSnapshots: MarketSnapshotOption[] = [
    [btc, 3, 11, 'a', 'b'], [btc, 3, 11, 'c', 'b'], [eth, 4, 12, 'd', 'e'],
  ].map(([instrumentId, instrumentRowId, datasetId, snapshotHex, datasetHex], index) => ({
    snapshot: {
      id: index + 7, snapshotId: String(snapshotHex).repeat(64), version: 'market-snapshot-v1',
      instrumentRowId: Number(instrumentRowId), instrumentId: String(instrumentId), interval: '1h',
      datasetId: Number(datasetId), datasetHash: `dataset-content-v2:${String(datasetHex).repeat(64)}`,
      priceBasis: 'raw', calendarId: 'crypto-24x7', corporateActionVersion: null,
      costProfileVersion: 'cost-profile-v1', kind: 'historical', status: 'ok',
      asOf: mockTo, coverage: { blocking: false, matchedCount: 8760 }, createdAt: '2026-09-30',
    },
    qualificationEligible: true,
    dataset: { id: Number(datasetId), interval: '1h', startTime: mockFrom, endTime: mockTo, candleCount: 8760 },
  }));
  const storedCampaigns = new Map<string, CampaignSummary>();
  const mockAdmissions = new Map<number, CampaignAdmission>();

  const db = {
    init: async () => 'mock database ready',
    runMigrations: async () => 'mock: migrations up to date',
    getDatasets: async () => {
      if (mockSearchParam('campaignHideSnapshotsAfterFreeze') !== '1' || storedCampaigns.size === 0) return datasets.slice();
      // A frozen campaign remains startable when its snapshot ages out of the
      // bounded authoring list; the dataset table has a unique content hash.
      return [...datasets, ...marketSnapshots.filter((_, index) => index !== 1).map((item) => ({
        id: item.dataset.id, exchange: 'binance',
        symbol: item.snapshot.instrumentId === btc ? 'BTCUSDT' : 'ETHUSDT',
        interval: item.dataset.interval, start_time: item.dataset.startTime,
        end_time: item.dataset.endTime, candle_count: item.dataset.candleCount,
        source: 'mock service', dataset_hash: item.snapshot.datasetHash,
      }))];
    },
    getCandles: async (datasetId: number, from: number, to: number) => {
      if (candleDelayMs > 0) await new Promise((resolve) => globalThis.setTimeout(resolve, candleDelayMs));
      if (datasetId === candleFailureDatasetId) {
        throw new Error(`mock candle load failed for dataset #${datasetId}`);
      }
      return (candlesByDs.get(datasetId) ?? []).filter((c) => c.timestamp >= from && c.timestamp <= to);
    },
    importCandles: async (dataset: Dataset, rows: Candle[]) => {
      const prepared = await prepareDatasetImport({
        exchange: dataset.exchange,
        symbol: dataset.symbol,
        interval: dataset.interval,
        source: dataset.source,
        candles: rows,
      });
      if (
        dataset.dataset_hash !== prepared.dataset.dataset_hash
        || dataset.start_time !== prepared.dataset.start_time
        || dataset.end_time !== prepared.dataset.end_time
        || dataset.candle_count !== prepared.dataset.candle_count
      ) {
        throw new Error('dataset identity or derived metadata mismatch');
      }
      const existing = datasets.find((row) => row.dataset_hash === dataset.dataset_hash);
      if (existing) {
        const existingRows = candlesByDs.get(existing.id!) ?? [];
        const sameDataset = existing.exchange === dataset.exchange
          && existing.symbol === dataset.symbol
          && existing.interval === dataset.interval
          && existing.start_time === dataset.start_time
          && existing.end_time === dataset.end_time
          && existing.candle_count === dataset.candle_count
          && existing.source === dataset.source;
        const sameRows = JSON.stringify(existingRows) === JSON.stringify(prepared.candles);
        if (!sameDataset || !sameRows) throw new Error('dataset hash conflicts with stored payload');
        return existing.id!;
      }
      const id = nextId++;
      datasets.push({ ...dataset, id });
      candlesByDs.set(id, prepared.candles.map((row) => ({ ...row })));
      return id;
    },
    // PARITY-002: one file per month, `downloadStep` ms each. `downloadGap=1`
    // leaves out the last day; `downloadFail=1` ends the way a refused request does.
    downloadCandles: async ({ instrumentId, interval, from, to }: DownloadRequest): Promise<DownloadResult | null> => {
      if (download !== null) throw new Error('another download is still running');
      const running = { requests: 0, file: '', cancelled: false };
      download = running;
      try {
        const symbol = instrumentId.split(':')[2];
        for (const month = new Date(`${from.slice(0, 7)}-01`); month.toISOString().slice(0, 10) <= to; month.setUTCMonth(month.getUTCMonth() + 1)) {
          if (running.cancelled) return null;
          running.requests += 1;
          running.file = `${symbol}-${interval}-${month.toISOString().slice(0, 7)}.zip`;
          await new Promise((resolve) => globalThis.setTimeout(resolve, Number(mockSearchParam('downloadStep') ?? 0)));
        }
        if (mockSearchParam('downloadFail') === '1') throw new Error(`mock: ${running.file} answered HTTP 451`);
        const stepMs = INTERVAL_MS[interval];
        const startTime = Date.parse(from);
        const count = (Date.parse(to) + INTERVAL_MS['1d'] - startTime) / stepMs;
        const lost = mockSearchParam('downloadGap') === '1' ? INTERVAL_MS['1d'] / stepMs : 0;
        const datasetId = await importDataset({
          exchange: 'binance', symbol, interval, source: 'exchange',
          candles: makeSampleCandles({ count: count - lost, startTime, intervalMs: stepMs }),
        });
        const missing = lost > 0 ? [{ firstMs: Date.parse(to), lastMs: Date.parse(to) + INTERVAL_MS['1d'] - stepMs, bars: lost }] : [];
        return { datasetId, bars: count - lost, missing, refused: [], conflict: false };
      } finally {
        download = null;
      }
    },
    getDownloadProgress: async () => download && { requests: download.requests, file: download.file },
    cancelDownload: async () => { if (download !== null) download.cancelled = true; },
    deleteDataset: async (datasetId: number): Promise<DatasetUse[]> => {
      const uses = [
        { table: 'backtest_summary', rows: summaries.filter((row) => row.dataset_id === datasetId).length },
        { table: 'validation_records', rows: validationRecords.filter((row) => row.dataset_id === datasetId).length },
      ].filter((use) => use.rows > 0);
      const at = datasets.findIndex((row) => row.id === datasetId);
      if (uses.length === 0 && at >= 0) {
        datasets.splice(at, 1);
        candlesByDs.delete(datasetId);
      }
      return uses;
    },
    // On the page, so that an E2E test can carry it over a reload.
    getUiState: async () => (globalThis as MockGlobal).__mockUiState ?? null,
    saveUiState: async (stateJson: string) => { (globalThis as MockGlobal).__mockUiState = stateJson; },
    saveStrategy: async (def: StrategyDef) => {
      const parsed = JSON.parse(def.original_definition_json) as Record<string, unknown>;
      const numericPolicy = manualNumericPolicy(parsed);
      if (numericPolicy === LEGACY_NUMERIC_POLICY) assertMockLegacyNumericSupport(def.original_definition_json);
      const expectedHash = await strategyHashFromDefinitionJson(def.original_definition_json);
      if (def.strategy_hash !== expectedHash || def.type !== parsed.mode) {
        throw new Error('strategy identity mismatch');
      }
      const existing = strategies.find((row) => row.strategy_hash === def.strategy_hash);
      if (numericPolicy !== LEGACY_NUMERIC_POLICY && def.parent_strategy_id != null) {
        const parent = strategies.find((row) => row.id === def.parent_strategy_id);
        if (!parent) throw new Error('manual strategy source row was not found');
        const parentDefinition = JSON.parse(parent.original_definition_json) as Record<string, unknown>;
        if (manualNumericPolicy(parentDefinition) === LEGACY_NUMERIC_POLICY) assertMockLegacyNumericSupport(parent.original_definition_json);
        if (parentDefinition.mode !== parent.type || await strategyHashFromDefinitionJson(parent.original_definition_json) !== parent.strategy_hash) {
          throw new Error('manual strategy source identity mismatch');
        }
        if (parent.strategy_hash === def.strategy_hash) throw new Error('manual strategy cannot be its own parent');
        if (existing && existing.parent_strategy_id !== def.parent_strategy_id) {
          throw new Error('existing manual strategy has a different parent; load the existing strategy');
        }
      }
      if (existing) {
        // SQLite's manual-save UPSERT changes only name/source/updated_at.
        // Definition metadata and validation-owned lifecycle retain their row.
        // It also lists a hidden strategy again.
        existing.name = def.name;
        existing.source = def.source;
        existing.hidden = false;
        return existing.id!;
      }
      const id = nextId++;
      strategies.push({ ...def, id, hidden: false });
      return id;
    },
    prepareSavedStrategy: async (strategyId: number): Promise<PreparedSavedStrategy> => {
      if (strategyPrepareDelayMs > 0) await new Promise((resolve) => globalThis.setTimeout(resolve, strategyPrepareDelayMs));
      const row = strategies.find((strategy) => strategy.id === strategyId);
      if (!row) throw new Error('找不到來源策略');
      const definition = JSON.parse(row.original_definition_json) as Record<string, unknown>;
      const numericPolicy = manualNumericPolicy(definition);
      if (numericPolicy === LEGACY_NUMERIC_POLICY) assertMockLegacyNumericSupport(row.original_definition_json);
      if (definition.mode !== row.type || await strategyHashFromDefinitionJson(row.original_definition_json) !== row.strategy_hash) {
        throw new Error('strategy identity mismatch');
      }
      return {
        sourceStrategyId: strategyId,
        sourceStrategyHash: row.strategy_hash,
        numericPolicy,
        interpretedDefinitionJson: JSON.stringify(definition),
      };
    },
    getStrategies: async () => strategies.slice(),
    setStrategyHidden: async (strategyId: number, hidden: boolean) => {
      const row = strategies.find((strategy) => strategy.id === strategyId);
      if (!row) throw new Error(`strategy ${strategyId} not found`);
      row.hidden = hidden;
    },
    saveBacktestResult: async (summary: BacktestSummary, trades: TradeRow[]) => {
      const existingIndex = summaries.findIndex(
        (row) => row.strategy_id === summary.strategy_id
          && row.dataset_id === summary.dataset_id
          && row.segment === summary.segment,
      );
      const existingId = existingIndex >= 0 ? summaries[existingIndex].id : undefined;
      const id = existingId ?? nextId++;
      // SQLite stamps `created_at` on insert only; the upsert keeps the
      // original stamp, which is what the explorer's newest-first order reads.
      const created_at = existingIndex >= 0 ? summaries[existingIndex].created_at : new Date().toISOString();
      const stored = { ...summary, id, created_at };
      if (existingIndex >= 0) summaries[existingIndex] = stored;
      else summaries.push(stored);
      tradesBySummaryId.set(id, trades.map((trade) => ({ ...trade })));
      return id;
    },
    getBacktestResults: async (strategyId?: number) => {
      if (resultsReadCount++ > 0 && explorerRefreshDelayMs > 0) {
        await new Promise((resolve) => globalThis.setTimeout(resolve, explorerRefreshDelayMs));
      }
      if (failNextResultsRead) {
        failNextResultsRead = false;
        throw new Error('mock: backtest_summary read failed once');
      }
      return summaries.filter((s) => strategyId == null || s.strategy_id === strategyId);
    },
    // P01: the summary and its trades as one detached pair, oldest entry
    // first, `null` for an unknown id — mirroring
    // `repositories::get_backtest_result_detail`.
    getBacktestResultDetail: async (summaryId: number): Promise<BacktestResultDetail | null> => {
      if (detailDelayMs > 0) await new Promise((resolve) => globalThis.setTimeout(resolve, detailDelayMs));
      if (replaceBeforeDetail) {
        replaceBeforeDetail = false;
        const current = summaries.find((s) => s.id === summaryId);
        if (current) {
          const gen2 = (tradesBySummaryId.get(summaryId) ?? []).map((trade) => ({
            ...trade,
            pnl: trade.pnl + 1,
            reason: 'gen2',
          }));
          await db.saveBacktestResult({ ...current, net_return: (current.net_return ?? 0) + 0.5 }, gen2);
        }
      }
      const summary = summaries.find((s) => s.id === summaryId);
      if (!summary) return null;
      return {
        summary: { ...summary },
        trades: (tradesBySummaryId.get(summaryId) ?? [])
          .map((trade) => ({ ...trade }))
          .sort((a, b) => a.entry_time - b.entry_time),
      };
    },
    // PERSIST-001 parity: runs the SAME shared bundle validator the composer
    // targets (the TS mirror of Rust's validate_validation_bundle), so
    // `?mock=1` rejects exactly the bundles native Tauri rejects, then
    // applies every write all-or-nothing.
    saveValidationRecord: async (
      trainSummary: BacktestSummary,
      trainTrades: TradeRow[],
      validationSummary: BacktestSummary,
      validationTrades: TradeRow[],
      record: ValidationRecordRow,
    ) => {
      assertValidBundle({ trainSummary, trainTrades, validationSummary, validationTrades, record });
      await db.saveBacktestResult(trainSummary, trainTrades);
      await db.saveBacktestResult(validationSummary, validationTrades);
      const id = nextId++;
      validationRecords.push({ ...record, id, created_at: new Date().toISOString() });
      return id;
    },
    // Reads return DETACHED copies so callers can never mutate the mock's
    // append-only records in place (PR #65 review).
    listValidationRecords: async (strategyId?: number) =>
      validationRecords
        .filter((r) => strategyId == null || r.strategy_id === strategyId)
        .map((r) => ({ ...r }))
        .reverse(),
    getValidationRecord: async (id: number) => {
      const row = validationRecords.find((r) => r.id === id);
      if (!row) throw new Error(`no validation record ${id}`);
      return { ...row };
    },
  };

  const files = {
    saveReport: async (suggestedFilename: string, contents: string) => {
      if (typeof document === 'undefined' || typeof Blob === 'undefined') {
        return `mock-download:${suggestedFilename}`;
      }
      const blob = new Blob([contents], { type: 'text/plain;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = suggestedFilename;
      a.style.display = 'none';
      document.body.appendChild(a);
      a.click();
      a.remove();
      globalThis.setTimeout(() => URL.revokeObjectURL(url), 0);
      return `browser-download:${suggestedFilename}`;
    },
    // P14: takes `backupStep` ms; `backupFail=1` ends the way a full disk does.
    backupWorkspace: async () => {
      await new Promise((resolve) => globalThis.setTimeout(resolve, Number(mockSearchParam('backupStep') ?? 0)));
      if (mockSearchParam('backupFail') === '1') throw new Error('mock: no space left on device');
      return { path: 'C:\\mock\\Downloads\\AlphaFactorForge-backup-20261224-120000', bytes: 12_340_000, notIncluded: ['notes.txt'] };
    },
  };

  const importDataset = async (input: ImportCandlesInput): Promise<number> => {
    const prepared = await prepareDatasetImport(input);
    return db.importCandles(prepared.dataset, prepared.candles);
  };

  // ---------- RUNNER-UI-001b-2: fake discovery runner ----------
  //
  // Emits REAL `discovery-event-v1` wire payloads (camelCase, omitted optionals,
  // explicit null score on gate failure) through the same subscription functions
  // the production panel uses, so the E2E exercises the actual parsers rather
  // than a convenient shape. It simulates the runner's observable contract only:
  // a monotonic sequence, progress counts, one result per candidate, and a
  // terminal done event whose sequence is the highest of the run.

  const discoveryStepMs = mockDiscoveryStepMs();
  const subscribeFailureChannel = mockDiscoverySubscribeFailure();
  const emitBeforeStart = mockDiscoveryEmitBeforeStart();
  type MockRun = {
    runId: number;
    name: string;
    status: RunStatus;
    total: number;
    completed: number;
    bestStrategyId: number | null;
    errorMessage: string | null;
    nextCandidate: number;
    timer: ReturnType<typeof globalThis.setTimeout> | null;
  };
  const progressHandlers = new Set<(event: DiscoveryProgressEvent) => void>();
  const resultHandlers = new Set<(event: DiscoveryResultEvent) => void>();
  const doneHandlers = new Set<(event: DiscoveryDoneEvent) => void>();
  let sequence = 0;
  let mockRun: MockRun | null = null;

  const counts = (run: MockRun): DiscoveryProgressCounts => ({
    totalCandidates: run.total,
    queuedCandidates: Math.max(0, run.total - run.completed - (run.status === 'running' ? 1 : 0)),
    runningCandidates: run.status === 'running' && run.completed < run.total ? 1 : 0,
    completedCandidates: run.completed,
    failedCandidates: 0,
    skippedCandidates: 0,
  });

  const snapshot = (run: MockRun): DiscoveryProgressSnapshot => ({
    version: 'discovery-progress-v1',
    runId: run.runId,
    name: run.name,
    status: run.status,
    counts: counts(run),
    currentCandidateIndexes: run.status === 'running' && run.completed < run.total ? [run.completed] : [],
    bestStrategyId: run.bestStrategyId,
    errorMessage: run.errorMessage,
    lastEventSequence: sequence,
  });

  /** Payloads are built as plain records so an omitted optional is genuinely
   *  absent, exactly as `skip_serializing_if` produces on the Rust side. */
  function emitProgress(run: MockRun, candidateIndex: number | null): void {
    sequence += 1;
    const payload: Record<string, unknown> = {
      eventVersion: DISCOVERY_EVENT_VERSION,
      sequence,
      runId: run.runId,
      status: run.status,
      counts: counts(run),
    };
    if (candidateIndex != null) {
      payload.candidate = {
        candidateIndex,
        strategyId: 1000 + candidateIndex,
        datasetId: 1,
        jobIds: { train: 2 * candidateIndex + 1, validation: 2 * candidateIndex + 2 },
      };
    }
    if (run.bestStrategyId != null) payload.bestStrategyId = run.bestStrategyId;
    for (const handler of progressHandlers) handler(payload as unknown as DiscoveryProgressEvent);
  }

  // ---------- P05: research history ----------
  //
  // The mock keeps the same rows the runner writes: one hypothesis per run
  // configuration (deduplicated by content), one attempt per candidate,
  // frozen with the enqueue and moved forward with the candidate. A re-run
  // adds attempts and never touches earlier ones.
  const hypotheses: Hypothesis[] = [];
  const attempts: ResearchAttempt[] = [];
  let nextAttemptId = 1;
  function mockHypothesis(): Hypothesis {
    if (hypotheses.length === 0) {
      hypotheses.push({
        id: 1,
        hypothesisHash: 'h'.repeat(64),
        version: 'hypothesis-v1',
        source: 'discovery',
        mechanism: 'preset params-v1 base base-0: entry on priceAboveSlow, exit on priceBelowSlow; the parameter sweep asks whether the mechanism survives neighbouring fastMA',
        applicability: { datasetId: 1, interval: '1h', axes: ['fastMA'] },
        failureModes: 'Not stated: a mechanical parameter sweep of a preset strategy.',
        strategyHash: 'strategy-doc-v1:' + 'b'.repeat(64),
        strategyId: null,
        parentStrategyId: null,
        variationKind: 'param-sweep:fastMA',
        createdAt: new Date().toISOString(),
      });
    }
    return hypotheses[0];
  }
  function enqueueAttempts(run: MockRun): void {
    const hypothesis = mockHypothesis();
    for (let candidateIndex = 0; candidateIndex < run.total; candidateIndex += 1) {
      attempts.push({
        id: nextAttemptId++,
        attemptKey: `run:${run.runId}:candidate:${candidateIndex}`,
        hypothesisId: hypothesis.id,
        strategyId: 1000 + candidateIndex,
        datasetId: 1,
        discoveryRunId: run.runId,
        candidateIndex,
        status: 'submitted',
        inputFingerprint: { datasetHash: 'dataset-content-v2:' + 'd'.repeat(64), strategyHash: `strategy-v2:${String(candidateIndex).padStart(64, '0')}`, candidateIndex },
        engineFingerprint: { package: '0.1.0', gate: 'gate-v1', score: 'score-v1' },
        outcome: null,
        resultArtifact: null,
        epoch: 1,
        submittedAt: new Date().toISOString(),
        finishedAt: null,
      });
    }
  }
  function attemptOf(run: MockRun, candidateIndex: number): ResearchAttempt | undefined {
    return attempts.find((a) => a.discoveryRunId === run.runId && a.candidateIndex === candidateIndex);
  }
  function completeAttempt(run: MockRun, candidateIndex: number, gatePassed: boolean, score: number | null): void {
    const attempt = attemptOf(run, candidateIndex);
    if (attempt == null || attempt.status !== 'submitted') return;
    const sha = String(attempt.id).padStart(64, 'a');
    attempt.status = 'completed';
    attempt.outcome = { recordId: 500 + candidateIndex, gatePassed, score };
    attempt.resultArtifact = { id: attempt.id, kind: 'candidate-result-v1', sha256: sha, byteLen: 1234, relativePath: `${sha.slice(0, 2)}/${sha}.json`, createdAt: new Date().toISOString() };
    attempt.finishedAt = new Date().toISOString();
  }
  function skipAttempts(run: MockRun): void {
    for (const attempt of attempts) {
      if (attempt.discoveryRunId === run.runId && (attempt.status === 'submitted' || attempt.status === 'running')) {
        attempt.status = 'skipped';
        attempt.outcome = { reason: 'run cancelled before this candidate ran' };
        attempt.finishedAt = new Date().toISOString();
      }
    }
  }
  const research = {
    listAttempts: async (filter?: ResearchAttemptFilter): Promise<ResearchAttempt[]> => {
      const limit = Math.max(1, Math.min(filter?.limit ?? 100, 500));
      return attempts
        .filter((a) => (filter?.discoveryRunId == null || a.discoveryRunId === filter.discoveryRunId)
          && (filter?.strategyId == null || a.strategyId === filter.strategyId)
          && (filter?.datasetId == null || a.datasetId === filter.datasetId)
          && (filter?.hypothesisId == null || a.hypothesisId === filter.hypothesisId))
        .slice()
        .sort((x, y) => y.id - x.id)
        .slice(0, limit)
        .map((a) => ({ ...a }));
    },
    getAttempt: async (id: number): Promise<ResearchAttemptDetail | null> => {
      if (id === researchDetailDelay.id && researchDetailDelay.ms > 0) {
        await new Promise((resolve) => globalThis.setTimeout(resolve, researchDetailDelay.ms));
      }
      const attempt = attempts.find((a) => a.id === id);
      if (attempt == null) return null;
      const hypothesis = hypotheses.find((h) => h.id === attempt.hypothesisId) ?? null;
      const result = attempt.resultArtifact == null ? null : {
        version: 'candidate-result-v1',
        attemptKey: attempt.attemptKey,
        train: { summary: { net_return: 0.12 + (attempt.candidateIndex ?? 0) / 100, trade_count: 40 + (attempt.candidateIndex ?? 0) } },
        validation: { summary: { net_return: 0.05, trade_count: 12 } },
        digest: attempt.outcome,
      };
      return { attempt: { ...attempt }, hypothesis, result, resultError: null };
    },
    listHypotheses: async (limit?: number): Promise<Hypothesis[]> => hypotheses.slice(0, limit ?? 100),
    listUnreferencedArtifacts: async (): Promise<string[]> => [],
  };

  function emitResult(run: MockRun, candidateIndex: number): void {
    sequence += 1;
    // Every other candidate fails the Gate, so the E2E sees both a scored row
    // and the explicit-null-score row.
    const gatePassed = candidateIndex % 2 === 0;
    const payload = {
      eventVersion: DISCOVERY_EVENT_VERSION,
      sequence,
      runId: run.runId,
      candidateIndex,
      jobIds: { train: 2 * candidateIndex + 1, validation: 2 * candidateIndex + 2 },
      strategyId: 1000 + candidateIndex,
      strategyHash: `strategy-v2:${String(candidateIndex).padStart(64, '0')}`,
      datasetId: 1,
      validationRecordId: nextId++,
      gatePassed,
      score: gatePassed ? Number((0.5 + candidateIndex / 100).toFixed(4)) : null,
    };
    // The row the event points at. An old version, because no backtest ran here
    // whose metrics a current one could hold.
    validationRecords.push({
      id: payload.validationRecordId, strategy_id: payload.strategyId, dataset_id: payload.datasetId,
      record_version: 'mock-record-v0', gate_passed: gatePassed, score: payload.score, record_json: '{}',
      discovery_run_id: run.runId, created_at: new Date().toISOString(),
    });
    if (gatePassed) run.bestStrategyId = payload.strategyId;
    completeAttempt(run, candidateIndex, gatePassed, payload.score);
    for (const handler of resultHandlers) handler(payload as unknown as DiscoveryResultEvent);
  }

  function emitDone(run: MockRun): void {
    sequence += 1;
    if (mockDropsDone()) {
      // The row never reached the ledger; the bridge reports the gap.
      const payload: ResnapshotEvent = { reason: `mock: the ledger has a gap (state version ${sequence})`, stateVersion: sequence };
      for (const handler of resnapshotHandlers) handler(payload);
      return;
    }
    const payload: Record<string, unknown> = {
      eventVersion: DISCOVERY_EVENT_VERSION,
      sequence,
      runId: run.runId,
      status: run.status,
    };
    if (run.bestStrategyId != null) payload.bestStrategyId = run.bestStrategyId;
    if (run.errorMessage != null) payload.errorMessage = run.errorMessage;
    for (const handler of doneHandlers) handler(payload as unknown as DiscoveryDoneEvent);
  }

  function stopTimer(run: MockRun): void {
    if (run.timer != null) {
      globalThis.clearTimeout(run.timer);
      run.timer = null;
    }
  }

  function step(): void {
    const run = mockRun;
    if (!run || run.status !== 'running') return;
    run.timer = null;
    if (run.nextCandidate >= run.total) {
      run.status = 'completed';
      // The real runner announces completion with Done alone (no progress
      // event carries a terminal status); in drop mode the mock is as
      // silent as the real thing, so only the re-read can reveal the end.
      if (!mockDropsDone()) emitProgress(run, null);
      emitDone(run);
      return;
    }
    const candidateIndex = run.nextCandidate;
    run.nextCandidate += 1;
    emitResult(run, candidateIndex);
    run.completed += 1;
    emitProgress(run, candidateIndex);
    schedule(run);
  }

  function schedule(run: MockRun): void {
    stopTimer(run);
    run.timer = globalThis.setTimeout(step, discoveryStepMs);
  }

  /** Candidate count of the submitted envelope, as the real enumerator counts. */
  function plannedCandidates(config: unknown): number {
    const { bases: [base] } = config as { bases: DiscoveryBase[] };
    return countCandidates(base.strategy, base.axes, DISCOVERY_HARD_CANDIDATE_CAP).valid!;
  }

  const discovery = {
    start: async (config: unknown) => {
      if (mockRun != null && !isTerminalMockStatus(mockRun.status)) {
        throw new Error('mock: a discovery run is already active');
      }
      const runId = nextId++;
      mockRun = {
        runId,
        name: `mock run #${runId}`,
        status: 'running',
        total: plannedCandidates(config),
        completed: 0,
        bestStrategyId: null,
        errorMessage: null,
        nextCandidate: 0,
        timer: null,
      };
      enqueueAttempts(mockRun);
      emitProgress(mockRun, null);
      if (emitBeforeStart) {
        // Everything happens before the caller learns the run id, exactly as the
        // real backend can: emit, finish, and only then return.
        while (mockRun.nextCandidate < mockRun.total) {
          const candidateIndex = mockRun.nextCandidate;
          mockRun.nextCandidate += 1;
          emitResult(mockRun, candidateIndex);
          mockRun.completed += 1;
          emitProgress(mockRun, candidateIndex);
        }
        mockRun.status = 'completed';
        emitProgress(mockRun, null);
        emitDone(mockRun);
        return runId;
      }
      schedule(mockRun);
      return runId;
    },
    pause: async (runId: number) => {
      const run = requireMockRun(runId);
      stopTimer(run);
      run.status = 'paused';
      emitProgress(run, null);
    },
    resume: async (runId: number) => {
      const run = requireMockRun(runId);
      run.status = 'running';
      emitProgress(run, null);
      schedule(run);
    },
    cancel: async (runId: number) => {
      const run = requireMockRun(runId);
      stopTimer(run);
      run.status = 'cancelled';
      skipAttempts(run);
      emitProgress(run, null);
      emitDone(run);
    },
    progress: async (runId: number) => snapshot(requireMockRun(runId)),
    getActiveRun: async () => {
      const active = mockRun != null && !isTerminalMockStatus(mockRun.status) ? snapshot(mockRun) : null;
      if (active != null && startupGap === 'during-snapshot') {
        startupGap = null;
        // The read captured a paused run; it completes before that response
        // reaches the window. Done is absent, and only the gap is announced.
        mockRun!.status = 'completed';
        mockRun!.completed = mockRun!.total;
        announceStartupGap();
      }
      return active;
    },
  };

  function requireMockRun(runId: number): MockRun {
    if (mockRun == null || mockRun.runId !== runId) throw new Error(`mock: no discovery run ${runId}`);
    return mockRun;
  }

  const discoveryEvents = {
    onProgress: async (
      onEvent: (event: DiscoveryProgressEvent) => void,
      onInvalid?: InvalidEventHandler,
    ) => subscribeMock(progressHandlers, parseDiscoveryProgressEvent, DISCOVERY_EVENTS.progress, onEvent, onInvalid),
    onResult: async (
      onEvent: (event: DiscoveryResultEvent) => void,
      onInvalid?: InvalidEventHandler,
    ) => subscribeMock(resultHandlers, parseDiscoveryResultEvent, DISCOVERY_EVENTS.result, onEvent, onInvalid),
    onDone: async (
      onEvent: (event: DiscoveryDoneEvent) => void,
      onInvalid?: InvalidEventHandler,
    ) => subscribeMock(doneHandlers, parseDiscoveryDoneEvent, DISCOVERY_EVENTS.done, onEvent, onInvalid),
  };

  /** The mock parses its own payloads with the PRODUCTION parsers, so the E2E
   *  proves the contract end to end instead of trusting the mock's shape. */
  function subscribeMock<T>(
    handlers: Set<(event: T) => void>,
    parse: (payload: unknown) => T | null,
    channel: string,
    onEvent: (event: T) => void,
    onInvalid?: InvalidEventHandler,
  ): () => void {
    if (subscribeFailureChannel != null && channel.endsWith(subscribeFailureChannel)) {
      throw new Error(`mock: subscription to ${channel} failed`);
    }
    const handler = (payload: T): void => {
      const parsed = parse(payload);
      if (parsed == null) {
        onInvalid?.(channel, payload);
        return;
      }
      onEvent(parsed);
    };
    handlers.add(handler);
    return () => handlers.delete(handler);
  }

  // ---------- P04b: host mode ----------
  //
  // The mock runner is the same in both modes (that is the point of connect
  // mode: the window cannot tell). A switch goes through 'switching' with a
  // short delay and announces itself on the host channel with the real
  // payload shape, parsed by the production parser.
  let hostMode: HostMode = mockInitialHostMode();
  let switchFails = mockHostSwitchFails();
  const hostHandlers = new Set<(event: HostEvent) => void>();
  const resnapshotHandlers = new Set<(event: ResnapshotEvent) => void>();
  // Deterministic startup races: no timer or further event repairs the view.
  let startupGap = mockSearchParam('discoveryStartupGap');
  function announceStartupGap(): void {
    sequence += 1;
    const payload: ResnapshotEvent = { reason: 'mock: startup ledger gap', stateVersion: sequence };
    for (const handler of resnapshotHandlers) handler(payload);
  }
  const hostStatus = (detail: string | null = null): HostStatus => ({
    hostMode,
    dataDir: 'C:\\mock\\workspace',
    serviceExecutable: 'C:\\mock\\alpha-factor-forge-service.exe',
    serviceExecutablePresent: true,
    detail,
  });
  const announceHost = (serviceReachable: boolean, reason: string | null): void => {
    const payload: HostEvent = { hostMode, serviceReachable, reason };
    for (const handler of hostHandlers) handler(payload);
  };
  const switchHost = async (target: HostMode, from: HostMode): Promise<HostStatus> => {
    if (hostMode !== from) {
      throw { code: 'Busy', message: `mock: not in ${from} mode`, retryable: false };
    }
    hostMode = 'switching';
    await new Promise((resolve) => globalThis.setTimeout(resolve, 60));
    if (switchFails) {
      switchFails = false;
      hostMode = from;
      announceHost(true, null);
      throw { code: 'Busy', message: `mock: the switch failed (the desktop is now ${from})`, retryable: false };
    }
    hostMode = target;
    announceHost(true, null);
    return hostStatus();
  };
  const runtime = {
    info: async () => ({
      workspaceId: 'mock-workspace',
      epoch: hostMode === 'desktop-connect' ? 2 : 1,
      holderKind: hostMode === 'desktop-connect' ? 'service' : 'desktop-embedded',
      instanceId: 'mock-instance',
      hostMode,
      commandProtocolVersion: 'research-command-v1',
      eventProtocolVersion: 'research-event-v1',
    }),
    dispatch: async (_envelope: unknown): Promise<unknown> => {
      throw new Error('mock: dispatch_research_command is not simulated');
    },
    hostStatus: async () => hostStatus(),
    enterBackgroundMode: () => switchHost('desktop-connect', 'desktop-embedded'),
    exitBackgroundMode: () => switchHost('desktop-embedded', 'desktop-connect'),
  };
  const runtimeEvents = {
    onHostChanged: async (
      onEvent: (event: HostEvent) => void,
      onInvalid?: InvalidEventHandler,
    ) => subscribeMock(hostHandlers, parseHostEvent, RUNTIME_HOST_EVENT, onEvent, onInvalid),
    onResnapshotNeeded: async (
      onEvent: (event: ResnapshotEvent) => void,
      onInvalid?: InvalidEventHandler,
    ) => {
      if (mockRun != null && startupGap === 'before-listener') {
        startupGap = null;
        mockRun.completed += 1;
        // Intentionally lost: the WebView has not installed this listener yet.
        announceStartupGap();
      }
      return subscribeMock(resnapshotHandlers, parseResnapshotEvent, RUNTIME_RESNAPSHOT_EVENT, onEvent, onInvalid);
    },
  };

  // Mirrors the seven typed campaign methods at the DEV-only dataClient seam.
  // It validates form shape and snapshot bindings, while the real Rust backend
  // remains the authority for canonical identity, persistence and admission.
  type MockBinding = {
    instrumentId: string; snapshotId: string; datasetHash: string; interval: string;
    fromMs: number; toMs: number;
    samplePolicy: { minimumTotalBars: number; minimumTrainBars: number; foldValidationBars: number; foldCount: number; rationale: string };
  };
  type MockDocument = {
    contractVersion: string; contracts: Record<string, string>;
    sampling: { alphaPpm: number; maxRelativeStandardErrorPpm: number; bootstrapSamples: number; maxBootstrapSamples: number };
    instruments: MockBinding[];
  };
  const validateCampaignDocument = (value: unknown): MockDocument => {
    const document = value as MockDocument;
    if (!document || document.contractVersion !== 'research-campaign-declaration-v1'
      || !Array.isArray(document.instruments) || document.instruments.length === 0
      || !document.contracts || !document.sampling) throw new Error('invalid campaign declaration');
    for (const [key, expected] of Object.entries(CAMPAIGN_CONTRACTS)) {
      if (document.contracts[key] !== expected) throw new Error(`campaign contracts.${key} differs`);
    }
    for (const value of Object.values(document.sampling)) {
      if (!Number.isSafeInteger(value) || value <= 0) throw new Error('invalid sampling');
    }
    if (document.sampling.bootstrapSamples > document.sampling.maxBootstrapSamples) throw new Error('invalid sampling budget');
    if (new Set(document.instruments.map((item) => item.instrumentId)).size !== document.instruments.length) throw new Error('duplicate instrument');
    for (const item of document.instruments) {
      if (!item.samplePolicy?.rationale?.trim()) throw new Error('sample policy rationale is missing');
      for (const count of [item.samplePolicy.minimumTotalBars, item.samplePolicy.minimumTrainBars, item.samplePolicy.foldValidationBars, item.samplePolicy.foldCount]) {
        if (!Number.isSafeInteger(count) || count <= 0) throw new Error('invalid sample policy');
      }
    }
    return document;
  };
  const campaignIdOf = async (document: MockDocument): Promise<string> =>
    sha256BytesHex(new TextEncoder().encode(canonicalize(document)));
  const campaignPreview = async (value: unknown): Promise<CampaignPreview> => {
    const document = validateCampaignDocument(value);
    return {
      campaignId: await campaignIdOf(document),
      instruments: document.instruments.map((binding) => {
        const option = marketSnapshots.find((item) => item.snapshot.snapshotId === binding.snapshotId);
        const forcedFailure = mockSearchParam('campaignPreviewFail') === 'eth' && binding.instrumentId === eth;
        const resolved = !forcedFailure && option != null && option.qualificationEligible
          && option.snapshot.instrumentId === binding.instrumentId
          && option.snapshot.datasetHash === binding.datasetHash
          && option.snapshot.interval === binding.interval
          && option.dataset.startTime === binding.fromMs && option.dataset.endTime === binding.toMs;
        return { instrumentId: binding.instrumentId, resolved,
          barCount: resolved ? option!.dataset.candleCount : null,
          error: resolved ? null : 'snapshot binding did not resolve' };
      }),
    };
  };
  const campaigns = {
    listInstruments: async () => marketInstruments.map((item) => ({ ...item })),
    listSnapshots: async () => mockSearchParam('campaignEmptySnapshots') === '1'
      || (mockSearchParam('campaignHideSnapshotsAfterFreeze') === '1' && storedCampaigns.size > 0)
      ? [] : marketSnapshots.map((item) => structuredClone(item)),
    preview: campaignPreview,
    freeze: async (value: unknown) => {
      const document = validateCampaignDocument(value);
      const campaignId = await campaignIdOf(document);
      if (!storedCampaigns.has(campaignId)) {
        storedCampaigns.set(campaignId, {
          campaignId, version: 'research-campaign-declaration-v1', createdAt: new Date().toISOString(),
          status: 'valid', reason: null, rawDocumentJson: JSON.stringify(document),
          document: structuredClone(document) as unknown as Record<string, unknown>, runs: [],
        });
        if (mockSearchParam('campaignMixedRows') === '1') {
          const incompatible = structuredClone(document);
          incompatible.contracts.metrics = 'metrics-unsupported-v9';
          const historicalRun = { runId: 900001, instrumentId: btc, status: 'ELIGIBLE' as const, createdAt: '2026-09-30' };
          storedCampaigns.set('incompatible-campaign', {
            campaignId: 'incompatible-campaign', version: 'research-campaign-declaration-v1', createdAt: '2026-09-30',
            status: 'incompatible', reason: 'campaign declaration: contracts.metrics must be metrics-v1',
            document: null, rawDocumentJson: JSON.stringify(incompatible), runs: [historicalRun],
          });
          storedCampaigns.set('corrupt-campaign', {
            campaignId: 'corrupt-campaign', version: 'research-campaign-declaration-v1', createdAt: '2026-09-30',
            status: 'corrupt', reason: 'invalid JSON', document: null, rawDocumentJson: '{"instruments":42', runs: [],
          });
          mockAdmissions.set(historicalRun.runId, {
            campaignId: 'incompatible-campaign', instrumentId: btc, batchId: 'trial-batch-v1:historical',
            status: 'ELIGIBLE', feePct: 0.05, slipPct: 0.02,
            report: { reasons: [], snapshot: { snapshotId: document.instruments[0].snapshotId, barCount: 8760 } },
          });
        }
      }
      return campaignId;
    },
    list: async () => [...storedCampaigns.values()].reverse().map((row) => structuredClone(row)),
    start: async (config: unknown, campaignId: string, instrumentId: string) => {
      const row = storedCampaigns.get(campaignId);
      if (!row) throw new Error('campaign not found');
      if (row.status !== 'valid') throw new Error(row.reason);
      const binding = (row.document as unknown as MockDocument).instruments.find((item) => item.instrumentId === instrumentId);
      if (!binding) throw new Error('instrument is not declared');
      const option = marketSnapshots.find((item) => item.snapshot.snapshotId === binding.snapshotId);
      if (!option) throw new Error('declared snapshot is missing');
      if ((config as { envelopeVersion?: unknown })?.envelopeVersion !== DISCOVERY_CONFIG_VERSION_V3) {
        throw new Error('campaign run needs discovery-config-v3');
      }
      const parsed = parseDiscoveryConfig(config as { envelopeVersion: typeof DISCOVERY_CONFIG_VERSION_V3 } & Record<string, unknown>, { logicalCores: 4 });
      if (parsed.dataset.id !== option.dataset.id || parsed.dataset.contentHash !== binding.datasetHash
        || parsed.walkForward?.minimumTrainBars !== binding.samplePolicy.minimumTrainBars
        || parsed.walkForward.foldValidationBars !== binding.samplePolicy.foldValidationBars
        || parsed.walkForward.foldCount !== binding.samplePolicy.foldCount) throw new Error('campaign run binding differs');
      const runId = await discovery.start(config);
      const status = instrumentId === eth ? 'NOT_ELIGIBLE' : 'ELIGIBLE';
      const reasons = status === 'ELIGIBLE' ? [] : ['precision_not_eligible'];
      row.runs.push({ runId, instrumentId, status, createdAt: new Date().toISOString() });
      mockAdmissions.set(runId, {
        campaignId, instrumentId, batchId: `trial-batch-v1:mock-${runId}`, status,
        feePct: parsed.benchmarkCosts.feePct, slipPct: parsed.benchmarkCosts.slipPct,
        report: { contractVersion: 'research-campaign-admission-v1', campaignId, instrumentId,
          status, reasons, snapshot: { snapshotId: binding.snapshotId, barCount: option.dataset.candleCount },
          precision: { familyTests: instrumentId === eth ? 32 : 2, requiredSamplesForPrecision: instrumentId === eth ? 15975 : 975 },
        },
      });
      return runId;
    },
    admission: async (runId: number) => mockAdmissions.get(runId) ?? null,
  };

  if (mockPreexistingDiscoveryRun() === 'paused') {
    const runId = nextId++;
    mockRun = {
      runId,
      name: `recovered run #${runId}`,
      status: 'paused',
      total: 4,
      completed: 1,
      bestStrategyId: null,
      errorMessage: null,
      nextCandidate: 1,
      timer: null,
    };
    sequence = 3;
  }

  if (!mockSeedHistory()) {
    return { db, files, importDataset, isTauri: () => true, discovery, discoveryEvents, runtime, runtimeEvents, research, campaigns };
  }
  const seeded = seedHistory(db);
  // Awaited by every gated method; this handler only marks the rejection as
  // observed so the browser does not also log it as unhandled.
  seeded.catch(() => undefined);
  const importAfterSeed = async (input: ImportCandlesInput): Promise<number> => {
    await seeded;
    return importDataset(input);
  };
  return {
    db: afterReady(db, seeded),
    files,
    importDataset: importAfterSeed,
    isTauri: () => true,
    discovery,
    discoveryEvents,
    runtime,
    runtimeEvents,
    research,
    campaigns,
  };
}

function isTerminalMockStatus(status: RunStatus): boolean {
  return TERMINAL_RUN_STATUSES.includes(status);
}

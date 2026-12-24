// Slice 2 — single-strategy (params mode) backtest panel.
//
// Vertical slice: pick/import a dataset (SQLite) -> edit params-mode strategy ->
// run via the Slice 1 service (core/* under the hood) -> show metrics -> save
// the result (strategy_def + backtest_summary + trades). No chart / sweep / replay /
// live / library yet — those are later slices. All persistence goes through
// tauri-client; all maths through core/* + src/services.

import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { db, isTauri, importDataset } from '../tauri-client/dataClient';
import type { Dataset, LibraryStrategy } from '../tauri-client/commands';
import type { ImportCandlesInput } from '../tauri-client/dbClient';
import { newStrategy, type ParamsStrategy } from '../services/strategy';
import { isKnownInterval, runParamsBacktest } from '../services/backtestRunner';
import { runBuyHold } from '../services/buyHoldCurve';
import { SWEEP_MAX_COMBOS } from '../services/paramSweep';
import type { CompletedSweep } from '../services/sweepArtifact';
import { DEFAULT_MIN_TRADES } from '../services/sweepStability';
import {
  RUN_START_EQUITY,
  createRunArtifact,
  datasetCandleKey,
  describeRunContext,
  sameRunContext,
  type CompletedRun,
  type RunContext,
} from '../services/runArtifact';
import { toCoreCandles } from '../services/candleAdapter';
import { findPriceJumps } from '../core/market-data/priceJump';
import { firstMarketDataIssue } from '../core/market-data/quality';
import { datasetName, describeDatasetUses } from '../services/datasetText';
import { makeSampleCandles } from '../services/sampleData';
import { sessionRun, type SessionRun } from '../services/sessionLog';
import { buildStrategyDef } from '../services/strategyRecord';
import { strategyFromPrepared } from '../services/strategyLibrary';
import { validateStrategyParams } from '../services/strategyValidation';
import { metricsToBacktestSummary } from '../services/metricsMapper';
import { tradesToRows } from '../services/tradesMapper';
import { useRemembered } from './RememberedState';
import { SweepSection } from './SweepSection';
import { DiscoveryPanel } from './DiscoveryPanel';
import { CampaignPanel } from './CampaignPanel';
import { ResultsExplorer, type RecordRequest } from './ResultsExplorer';
import { ResearchHistory } from './ResearchHistory';
import { ChartSection } from './ChartSection';
import { DatasetSection } from './DatasetSection';
import { ResultsSection } from './ResultsSection';
import { RunBar } from './RunBar';
import { SessionLog } from './SessionLog';
import { DEFAULT_STRATEGY_ID, StrategySection, validateCodeExpressions } from './StrategySection';
import { makeStyles } from './panelStyles';
import { useTheme } from '../theme/ThemeProvider';
import type { NumKey } from './panelTypes';
import type { Candle as CoreCandle } from '../core/backtest';

// Slice 5c — short explanations shown by the "?" HelpTip markers. Kept as one
// map so the copy is easy to review/edit without hunting through the JSX.
const HELP: Record<string, string> = {
  dataset: '選擇或匯入 K 線資料集：載入內建樣本，貼上或開啟 JSON／CSV 匯入，或選既有資料集（SQLite）。沒有時區的日期視為 UTC，週期由 K 線間隔判斷。缺漏，以及像分割的價格跳動，會標示在資料下方；訓練或驗證期間有這種跳動的資料不能用來探索。有回測摘要、驗證紀錄或探索依賴的資料集不能刪除。回測與掃描都以此資料為輸入。',
  strategy: '定義進出場邏輯。參數＝挑現成訊號；積木＝用運算元組規則；程式碼＝手動撰寫安全運算式（AI 不會使用此模式）。',
  exec: '回測的成交假設：手續費、滑價、部位大小、停損／停利、方向（做多／做空／雙向），以及成交價。「次根開盤」在訊號出現後的下一根 K 線開盤成交，是新策略的預設；「當根收盤」用產生訊號的那個收盤價成交，實際上買不到，結果偏樂觀。',
  holdout: '把最後 N% 的 K 線留作樣本外（out-of-sample）。回測會同時列出全期／樣本內／樣本外，用來檢查是否過度擬合。',
  metrics: '策略在此資料集上的表現：淨報酬、CAGR、最大回撤、Sharpe／Sortino／Calmar、勝率、交易數、獲利因子等。',
  equity: '上圖是資金從回測起點算起的累積報酬，和同期、同手續費與滑價的「買進持有」比較。下圖是離前一個資金高點的跌幅。滑鼠移到圖上，或點選後按 ← →，可以讀每一根的數值。開啟 Holdout 時會畫出樣本外的起點；曲線是全期連續的一次回測，樣本外欄位則從分界點重新起算，所以兩者的報酬不會相同。',
  monthly: '全期回測每個月的報酬，月份以 UTC 劃分；顏色越深代表漲跌幅越大。頭尾兩個月通常不是完整月份。「全年」是當年已回測月份的複利報酬。若獲利集中在一兩個月，整體績效就很依賴那段行情。',
  risk: '列出不該太快相信這次結果的理由。各項規則按每一列的「?」查看。沒有綠燈，也沒有總分：「沒有發現」不代表可靠。模擬顯示，優勢已經消失的策略，約有一半不會觸發樣本外的警訊。',
  sweep: `自動改變 1–2 個參數掃過設定範圍，用熱力圖找較佳組合（上限 ${SWEEP_MAX_COMBOS} 組）。注意：歷史最佳常過度擬合，務必再用樣本外驗證。開啟 Holdout 時，掃描只使用樣本內資料（末段樣本外不參與最佳化）。`,
  run: '以目前策略與執行模型，在選定資料集上跑一次回測；結果顯示於「回測績效」。',
  save: '把策略、回測摘要與交易明細寫入資料庫（strategy_def + backtest_summary + trades，segment=full）。',
  runSweep: `對每個參數組合各回測一次並畫成熱力圖（上限 ${SWEEP_MAX_COMBOS} 組）；掃描期間畫面顯示「掃描中…」。`,
  applyBest: '把最佳組合的參數套回策略表單（也可直接點熱力圖任一格套用該格的組合）。',
  stability: '單一格特別好、鄰格卻很差，多半是運氣。這裡把每個組合當成「它和相鄰組合中最差的結果」來看，並挑出最差結果最好的那一個（◆）。鄰格是相差一個間距的組合，所以間距越小，鄰格自然越像，不代表更可靠。範圍邊緣的組合不列入，因為外側沒有測過。',
  sessionLog: '這次開啟程式後，每次「執行回測」都會記在這裡，關閉程式就清空。試過越多種設定，最好的那個越可能只是運氣，所以上面會計數；同一種設定重跑不重複計算，掃描過的組合另外計算。「還原」把那一次的策略設定放回表單，不會改變資料集與 Holdout。勾選兩次可以並排比較。',
  chart: '滑鼠移到 K 棒上看該根的時間與數值；按住 Ctrl（Mac 用 ⌘）轉滾輪可縮放，放大後可拖曳平移；獨立圖表視窗不必按 Ctrl。鍵盤：用 Tab 選到圖表後，← / → 移動一根（加 Shift 為十根），Home / End 到頭尾，＋ / － 縮放。時間皆為 UTC。',
  replay: '回放模式：用滑桿或 ◀ / ▶ 一根一根前進，或按 ⏵ 自動播放（速度 1×–4×）；圖表只畫到目前這根，並顯示此根的進出場訊號與持倉（持倉依上次回測），之後的 K 線與買賣點會被隱藏，像重播當時看到的行情。',
};

/** Stable "no candles" identity: the derived candle list must keep one reference
 *  across renders, or every consumer's candle-keyed effect re-fires each time. */
const NO_CANDLES: CoreCandle[] = [];

/** UX-FEEDBACK-001 — a status message clears itself after this long. An error
 *  never does: it stays until it is dismissed or replaced. */
const STATUS_MESSAGE_MS = 8000;

// Layout of one pinned message: the text takes the row, the close control sits
// at its end. The close control opts out of the skin's button shadow and takes
// the banner's own colour.
const MESSAGE_ROW: React.CSSProperties = { display: 'flex', alignItems: 'flex-start', gap: 8 };
const MESSAGE_TEXT: React.CSSProperties = { flex: 1, minWidth: 0, overflowWrap: 'anywhere' };
const MESSAGE_CLOSE: React.CSSProperties = {
  flex: '0 0 auto',
  border: 'none',
  background: 'transparent',
  boxShadow: 'none',
  color: 'inherit',
  cursor: 'pointer',
  font: 'inherit',
  lineHeight: 1,
  padding: '0 2px',
};

export function BacktestPanel(): React.ReactElement {
  const theme = useTheme();
  const S = makeStyles(theme);
  const [datasets, setDatasets] = useState<Dataset[]>([]);
  const [selId, setSelId] = useRemembered('datasetId');
  const [strat, setStrat] = useRemembered('strategy');
  const [stratName, setStratName] = useRemembered('strategyName');
  const [savedStrategies, setSavedStrategies] = useState<LibraryStrategy[]>([]);
  const [savedStrategyId, setSavedStrategyId] = useState<number | null>(null);
  const [loadingStrategies, setLoadingStrategies] = useState(false);
  const [sourceStrategyId, setSourceStrategyId] = useRemembered('sourceStrategyId');
  const [preparingStrategyGen, setPreparingStrategyGen] = useState<number | null>(null);
  const strategyLoadOwnerRef = useRef(0);
  const savedStrategyIdRef = useRef(savedStrategyId);
  savedStrategyIdRef.current = savedStrategyId;
  const savedStrategiesRef = useRef(savedStrategies);
  savedStrategiesRef.current = savedStrategies;
  // BUG-RESULT-CONTEXT-001 — a finished backtest is kept as an immutable
  // artifact bound to the inputs that produced it, never as a bare result.
  const [completed, setCompleted] = useState<CompletedRun | null>(null);
  // FEAT-ROBUSTNESS-001 — the session's tries: finished runs, and swept combinations by dataset.
  const [sessionRuns, setSessionRuns] = useState<SessionRun[]>([]);
  const [sweptCombos, setSweptCombos] = useState<Record<string, number>>({});
  // BUG-SWEEP-CONTEXT-001 — a finished sweep is kept as an immutable artifact
  // bound to the inputs it optimised over, never as a bare grid.
  const [completedSweep, setCompletedSweep] = useState<CompletedSweep | null>(null);
  const [sweepMinTrades, setSweepMinTrades] = useState(DEFAULT_MIN_TRADES);
  const completedRef = useRef(completed);
  completedRef.current = completed;
  const [recordRequest, setRecordRequest] = useState<RecordRequest | null>(null);
  const [saving, setSaving] = useState(false);
  const [busyData, setBusyData] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string } | null>(null);
  // Every emission has its own identity, including repeated identical text.
  // Keep the callback stable for children and preserve their string/null API.
  const setMsg = useCallback((text: string | null) => {
    setNotice(text == null ? null : { text });
  }, []);
  const msg = notice?.text ?? null;
  // UX-FEEDBACK-001 / PR #173 R3: dismissing, replacing or re-emitting
  // cleans up the prior timer. A queued expiry only clears its own emission.
  useEffect(() => {
    if (notice == null) return;
    const timer = setTimeout(() => setNotice((current) => (current === notice ? null : current)), STATUS_MESSAGE_MS);
    return () => clearTimeout(timer);
  }, [notice]);
  // Candle readiness is stored WITH the dataset identity it was loaded for, so
  // another dataset can never adopt a leftover array (repro B in the audit).
  const [loadedCandles, setLoadedCandles] = useState<{ key: string; rows: CoreCandle[] } | null>(null);
  const [holdout, setHoldout] = useRemembered('holdout');
  const [holdoutPct, setHoldoutPct] = useRemembered('holdoutPct'); // last N% of bars = out-of-sample
  // Which strategy params the last sweep-apply set — highlighted in the form +
  // chart quick row so the user sees what the heatmap selection changed. A param
  // drops out of the set the moment it is hand-edited (no longer "from sweep").
  // Owned here (the strategy form + chart quick row read it); SweepSection sets
  // it via onApplyCombo and clears it via onClearApplied.
  const [appliedKeys, setAppliedKeys] = useState<NumKey[]>([]);
  // Bumped to tell SweepSection to drop its shown result (e.g. on strategy load).
  const [sweepResetSignal, setSweepResetSignal] = useState(0);

  // BUG-RESULT-CONTEXT-001 — one monotonically increasing generation token for
  // dataset loads and backtest runs. Async work captures the token it started
  // with; the "owner" refs say which token may still write. A newer job of the
  // same kind, or a result-affecting edit, moves the owner and the older job's
  // write is dropped. Refs (not state) because a callback that already ran must
  // read the CURRENT owner, not the value captured in its render closure.
  const generationRef = useRef(0);
  const loadOwnerRef = useRef(0);
  const runOwnerRef = useRef(0);
  const [loadingGen, setLoadingGen] = useState<number | null>(null);
  const [runningGen, setRunningGen] = useState<number | null>(null);
  const loadingCandles = loadingGen != null;
  const running = runningGen != null;

  const nextGeneration = useCallback(() => {
    generationRef.current += 1;
    return generationRef.current;
  }, []);

  /** A result-affecting input changed. Any in-flight RUN is now computing for
   *  inputs the user has already replaced, so it loses the right to write.
   *  Candle loads are untouched: candles depend on the dataset, not on the
   *  strategy or holdout. Every such handler must call this BEFORE it accepts
   *  the new value, so no code path can edit around the guard. */
  const invalidateRun = useCallback(() => {
    runOwnerRef.current = nextGeneration();
  }, [nextGeneration]);

  /** The one strategy-mutation entry point: mode, signals, rules, code, periods,
   *  exec/risk fields, library load, and Sweep apply all route through it. */
  const changeStrategy = useCallback((update: React.SetStateAction<ParamsStrategy>) => {
    strategyLoadOwnerRef.current = nextGeneration();
    setPreparingStrategyGen(null);
    invalidateRun();
    setStrat(update);
  }, [invalidateRun, nextGeneration]);

  const selectSavedStrategy = (id: number | null) => {
    strategyLoadOwnerRef.current = nextGeneration();
    setPreparingStrategyGen(null);
    savedStrategyIdRef.current = id;
    setSavedStrategyId(id);
  };

  const changeStrategyName = (name: string) => {
    strategyLoadOwnerRef.current = nextGeneration();
    setPreparingStrategyGen(null);
    setStratName(name);
  };

  useEffect(() => () => { strategyLoadOwnerRef.current = ++generationRef.current; }, []);

  const refresh = useCallback(async () => {
    const ds = await db.getDatasets();
    setDatasets(ds);
    // A remembered dataset may be gone.
    setSelId((prev) => (ds.some((row) => row.id === prev) ? prev : ds[0]?.id ?? null));
    return ds;
  }, []);

  const refreshStrategies = useCallback(async () => {
    setLoadingStrategies(true);
    try {
      const rows = await db.getStrategies();
      setSavedStrategies(rows);
      const known = (current: number | null) => (rows.some((row) => row.id === current) ? current : null);
      setSavedStrategyId((current) => (current === DEFAULT_STRATEGY_ID ? current : known(current)));
      setSourceStrategyId(known);
      return rows;
    } finally {
      setLoadingStrategies(false);
    }
  }, []);

  useEffect(() => {
    if (isTauri()) {
      Promise.all([refresh(), refreshStrategies()]).catch((e) => setErr(String(e)));
    }
  }, [refresh, refreshStrategies]);

  const loadedCandlesRef = useRef(loadedCandles);
  loadedCandlesRef.current = loadedCandles;

  /** Select a dataset. The completed run is dropped in the same synchronous
   *  update as the selection, and candle readiness stops applying the moment
   *  the selected identity changes (the key check below), so there is no render
   *  in which the previous dataset's candles/result are usable under the new
   *  one. Claiming the LOAD slot is left to the effect, which is the only place
   *  that starts one — claiming it here would orphan the load it triggers. */
  const selectDataset = useCallback((id: number | null) => {
    runOwnerRef.current = nextGeneration();
    setSelId(id);
    setCompleted(null);
  }, [nextGeneration]);

  // Load candles for the selected dataset. Readiness is keyed by dataset
  // identity, so a response may only be written while it still owns the load
  // slot; every pass claims that slot, which is what orphans a request whose
  // dataset is no longer selected. Datasets are immutable once imported, so an
  // identity that is already loaded is never re-fetched.
  useEffect(() => {
    const ds = datasets.find((d) => d.id === selId) ?? null;
    if (!isTauri() || !ds || ds.id == null) return;
    const key = datasetCandleKey(ds.id, ds.dataset_hash);
    const gen = nextGeneration();
    loadOwnerRef.current = gen;
    if (loadedCandlesRef.current?.key === key) {
      setLoadingGen(null); // nothing is in flight FOR THIS dataset any more
      return;
    }
    // A different dataset is coming: any in-flight run is for the previous one.
    runOwnerRef.current = gen;
    setLoadingGen(gen);
    db.getCandles(ds.id, ds.start_time, ds.end_time)
      .then((cs) => {
        if (loadOwnerRef.current !== gen) return; // superseded: a newer selection owns the slot
        // DATA-QUALITY-001 mount point 2 — a dataset stored before the market-data
        // contract existed fails closed HERE. Leaving setLoadedCandles uncalled is
        // the whole mechanism: `candles` stays NO_CANDLES, `liveContext` stays null,
        // and the existing guards keep Run/Save/Export disabled. No second
        // disabling mechanism is introduced.
        const issue = firstMarketDataIssue(cs);
        if (issue) {
          setErr(
            `資料集「${ds.symbol} ${ds.interval}」第 ${issue.index + 1} 根 K 線不符合市場資料規則` +
              `（時間 ${issue.timestamp}，規則 ${issue.rule}）。` +
              '這筆資料在品質規則建立前就已存入，請重新匯入此資料集後再回測。',
          );
          return;
        }
        setLoadedCandles({ key, rows: toCoreCandles(cs) });
      })
      .catch((e) => {
        if (loadOwnerRef.current !== gen) return;
        // A rejected load leaves this dataset unready, so Run/Save/Export stay disabled.
        setErr(String(e));
      })
      .finally(() => setLoadingGen((cur) => (cur === gen ? null : cur)));
  }, [selId, datasets, nextGeneration]);

  const selected = datasets.find((d) => d.id === selId) ?? null;
  const datasetKey = selected && selected.id != null ? datasetCandleKey(selected.id, selected.dataset_hash) : null;
  // Candles are only visible once they are proven to belong to the SELECTED
  // dataset — a non-empty array is never enough on its own.
  const candles = datasetKey != null && loadedCandles?.key === datasetKey ? loadedCandles.rows : NO_CANDLES;

  // The inputs a run started right now would use. Null until a dataset's candles
  // are actually loaded, which is what makes "loading" and "load failed" fail
  // closed for every result action.
  const liveContext: RunContext | null = useMemo(() => {
    if (!selected || selected.id == null || candles.length === 0) return null;
    return describeRunContext({
      dataset: {
        id: selected.id,
        hash: selected.dataset_hash,
        symbol: selected.symbol,
        interval: selected.interval,
        startTime: selected.start_time,
        endTime: selected.end_time,
        barCount: candles.length,
      },
      strategy: strat,
      holdout,
      holdoutPct,
    });
  }, [selected, candles, strat, holdout, holdoutPct]);
  const liveContextRef = useRef(liveContext);
  liveContextRef.current = liveContext;

  // The completed run ONLY while it still describes the live inputs. Everything
  // that renders, saves, or exports a result reads this — never `completed` —
  // so an edit invalidates those actions in the same render that accepts it.
  const artifact = completed != null && sameRunContext(completed.context, liveContext) ? completed : null;
  const staleResult = completed != null && artifact == null;

  /** Why Run is off, for the bar: the cause can be far away on the page. */
  function runBlocked(): string | null {
    if (selected === null) return '還沒有資料：請先載入或選擇資料集';
    if (!isKnownInterval(selected.interval)) return `不支援週期「${selected.interval}」，無法計算年化指標：請重新匯入這份資料`;
    if (loadingCandles || preparingStrategyGen != null) return '載入中…';
    if (liveContext === null) return '這份資料集沒有可用的 K 線';
    const valid = validateStrategyParams(strat).ok
      && (strat.mode !== 'code' || validateCodeExpressions(strat.entryCode, strat.exitCode).valid);
    return valid ? null : '策略設定有誤：請看「策略」區塊的說明';
  }

  // Set a numeric strategy param + drop it from the sweep applied-highlight (it's
  // now a hand edit). Passed to ChartSection (quick row) and StrategySection.
  const setNum = (key: NumKey, value: number) => {
    changeStrategy((s) => ({ ...s, [key]: value }));
    setAppliedKeys((ks) => (ks.includes(key) ? ks.filter((k) => k !== key) : ks));
  };

  async function loadSample() {
    setBusyData(true);
    setErr(null);
    setMsg(null);
    try {
      const candles = makeSampleCandles({ count: 600 });
      const id = await importDataset({ exchange: 'sample', symbol: 'SAMPLE', interval: '1h', source: 'sample', candles });
      await refresh();
      selectDataset(id);
      setMsg('已載入樣本資料（SAMPLE · 1h · 600 根；僅供測試管線）');
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusyData(false);
    }
  }

  async function importCandles(input: ImportCandlesInput): Promise<boolean> {
    setBusyData(true);
    setErr(null);
    setMsg(null);
    try {
      const id = await importDataset(input);
      await refresh();
      selectDataset(id);
      setMsg(`已匯入 ${input.candles.length} 根 K 線（${input.symbol} · ${input.interval}）`);
      return true;
    } catch (e) {
      setErr(String(e));
      return false;
    } finally {
      setBusyData(false);
    }
  }

  async function deleteDataset(dataset: Dataset) {
    if (dataset.id == null) return;
    const name = datasetName(dataset);
    setBusyData(true);
    setErr(null);
    setMsg(null);
    try {
      const uses = await db.deleteDataset(dataset.id);
      if (uses.length > 0) {
        setErr(`沒有刪除「${name}」，因為還有資料依賴它：${describeDatasetUses(uses)}`);
        return;
      }
      const rest = await refresh();
      selectDataset(rest[0]?.id ?? null);
      setMsg(`已刪除「${name}」`);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusyData(false);
    }
  }

  async function run() {
    // The run executes the context, so nothing downstream can disagree about
    // which strategy / dataset / range produced the result.
    const context = liveContext;
    const source = structuredClone(savedStrategies.find((row) => row.id === sourceStrategyId) ?? null);
    if (!context) {
      setErr(selected == null ? '請先選擇資料集' : '此資料集沒有 K 線');
      return;
    }
    // Without it the result would be saved as a strategy with no parent.
    if (source === null && sourceStrategyId !== null) {
      setErr('還沒讀到這份草稿的來源策略，請按策略庫的「重新整理」後再執行');
      return;
    }
    const gen = nextGeneration();
    runOwnerRef.current = gen;
    setRunningGen(gen);
    setErr(null);
    setMsg(null);
    setCompleted(null);
    try {
      const { strategy, dataset, range } = context;
      const interval = dataset.interval;
      const result = runParamsBacktest({ candles, strat: strategy, interval, startEquity: RUN_START_EQUITY });
      const buyHold = runBuyHold({
        candles, interval, startEquity: RUN_START_EQUITY,
        costs: { feePct: strategy.feePct, slipPct: strategy.slipPct },
      });
      const holdoutResult = range.holdout
        // Same candles (so indicators keep full history); from/to restrict which
        // bars are traded -> proper in-sample vs out-of-sample split.
        ? {
            inSample: runParamsBacktest({ candles, strat: strategy, interval, from: range.from, to: range.holdout.splitIndex - 1 }),
            outSample: runParamsBacktest({ candles, strat: strategy, interval, from: range.holdout.splitIndex, to: range.to }),
          }
        : null;
      // Durable identity comes from the same helper Save persists with, so an
      // artifact can never carry an identity that disagrees with its stored row.
      const strategyHash = (await buildStrategyDef(strategy, stratName, source)).strategy_hash;
      // Both halves of the guard: still the newest run, and the inputs it was
      // started for are still the live ones.
      if (runOwnerRef.current !== gen || !sameRunContext(context, liveContextRef.current)) return;
      const done = createRunArtifact({
        context, strategyHash, sourceStrategy: source, result, holdoutResult,
        baseline: { startEquity: RUN_START_EQUITY, buyHold: buyHold.equity },
        priceJumps: findPriceJumps(candles),
      });
      const finishedAt = Date.now();
      setCompleted(done);
      setSessionRuns((runs) => [...runs, sessionRun(done, { no: runs.length + 1, finishedAt, strategyName: stratName })]);
    } catch (e) {
      if (runOwnerRef.current !== gen) return;
      setErr(String(e));
    } finally {
      setRunningGen((cur) => (cur === gen ? null : cur));
    }
  }

  async function save() {
    if (!artifact) return;
    setSaving(true);
    setErr(null);
    try {
      const { dataset, strategy } = artifact.context;
      // The strategy NAME is the only live editor value Save reads: it is a
      // display label that changes neither the result nor the strategy-v2
      // identity, which the equality check below proves before any write.
      const def = await buildStrategyDef(strategy, stratName, artifact.sourceStrategy);
      if (def.strategy_hash !== artifact.strategyHash) {
        throw new Error('策略識別碼與此回測結果不符，請重新執行回測後再儲存');
      }
      const strategyId = await db.saveStrategy(def);
      const summary = metricsToBacktestSummary(artifact.result.metrics, {
        strategyId,
        datasetId: dataset.id,
        segment: 'full',
        startTime: dataset.startTime,
        endTime: dataset.endTime,
      });
      await db.saveBacktestResult(summary, tradesToRows(artifact.result.trades));
      const rows = await refreshStrategies();
      setSavedStrategyId(strategyId);
      const saved = rows.find((row) => row.id === strategyId && row.strategy_hash === artifact.strategyHash);
      if (saved && completedRef.current === artifact && sameRunContext(artifact.context, liveContextRef.current)) {
        // The new version is now the source of subsequent same-hash saves.
        // A late save must not replace a newer editor/result's provenance.
        setSourceStrategyId(saved.id!);
        setCompleted(createRunArtifact({ ...artifact, sourceStrategy: saved }));
      }
      setMsg(`已存檔：strategy #${strategyId}（type=${def.type}）· dataset #${dataset.id} · ${artifact.result.trades.length} trades`);
    } catch (e) {
      setErr(String(e));
    } finally {
      setSaving(false);
    }
  }

  async function loadSavedStrategy() {
    if (savedStrategyId === DEFAULT_STRATEGY_ID) {
      adoptStrategy(newStrategy(), '', null);
      setCompleted(null);
      setMsg('已載入預設策略；請重新執行回測。');
      return;
    }
    const def = savedStrategies.find((row) => row.id === savedStrategyId);
    if (!def || def.id == null) return;
    const source = structuredClone(def);
    const generation = nextGeneration();
    strategyLoadOwnerRef.current = generation;
    setPreparingStrategyGen(generation);
    const stillSelected = () => strategyLoadOwnerRef.current === generation
      && savedStrategyIdRef.current === source.id
      && savedStrategiesRef.current.some((row) => row.id === source.id && row.strategy_hash === source.strategy_hash);
    setErr(null);
    try {
      const prepared = await db.prepareSavedStrategy(source.id!);
      if (!stillSelected()) return;
      const loaded = strategyFromPrepared(source, prepared);
      adoptStrategy(loaded, source.name, source.id!);
      setCompleted(null);
      setMsg(`已載入策略：${source.name}（${source.type}）；請重新執行回測。`);
    } catch (e) {
      if (stillSelected()) setErr(`無法載入「${source.name}」：${String(e)}`);
    } finally {
      setPreparingStrategyGen((current) => current === generation ? null : current);
    }
  }

  /** Hide a saved strategy from the library list, or list it again. The draft
   *  and its link to the saved strategy stay as they are. */
  async function hideStrategy(strategy: LibraryStrategy, hidden: boolean) {
    setErr(null);
    setMsg(null);
    try {
      await db.setStrategyHidden(strategy.id!, hidden);
      if (hidden) selectSavedStrategy(null);
      await refreshStrategies();
      setMsg(hidden
        ? `已隱藏「${strategy.name}」；它的回測結果與研究紀錄都保留。勾選「顯示已隱藏的策略」可以找回。`
        : `「${strategy.name}」已回到策略庫清單。`);
    } catch (e) {
      setErr(String(e));
    }
  }

  /** Replace the draft, and with it everything that described the old one. */
  function adoptStrategy(strategy: ParamsStrategy, name: string, sourceId: number | null) {
    changeStrategy(strategy);
    setSourceStrategyId(sourceId);
    setStratName(name);
    setSweepResetSignal((n) => n + 1); // clear the (now-stale) sweep heatmap in SweepSection
    setAppliedKeys([]);
  }

  /** Put a logged run's strategy back in the editor. */
  function restoreRun(run: SessionRun) {
    adoptStrategy(structuredClone(run.strategy), run.strategyName, run.sourceStrategy?.id ?? null);
    setMsg(`已還原第 ${run.no} 次的策略設定；請重新執行回測。`);
  }

  // Candles proven to belong to the SELECTED dataset. This used to fetch and
  // adopt any non-empty array, which let a sweep run on the previous dataset's
  // candles; the section is only mounted once these are loaded, so the sweep now
  // reads exactly what the panel reads. Passed to SweepSection (REF-001).
  const ensureCandles = async (): Promise<CoreCandle[]> => candles;

  return (
    <div>
      {/* UX-FEEDBACK-001: the page is several screens tall and every section
          below reports through these two messages, so they stay pinned to the
          top of the scrolling workspace instead of scrolling away with it. The
          wrapper is opaque so text scrolling underneath cannot show through on
          the translucent skins. */}
      {(err || msg) && (
        <div data-testid="status-messages" style={{ position: 'sticky', top: 0, zIndex: 30, background: theme.color.bg }}>
          {err && (
            <div role="alert" data-testid="status-error" style={{ ...S.banner('error'), ...MESSAGE_ROW }}>
              <span style={MESSAGE_TEXT}>{err}</span>
              <button type="button" data-testid="status-error-close" aria-label="關閉錯誤訊息" title="關閉" style={MESSAGE_CLOSE} onClick={() => setErr(null)}>✕</button>
            </div>
          )}
          {msg && (
            <div role="status" data-testid="status-message" style={{ ...S.banner('ok'), ...MESSAGE_ROW }}>
              <span style={MESSAGE_TEXT}>{msg}</span>
              <button type="button" data-testid="status-message-close" aria-label="關閉訊息" title="關閉" style={MESSAGE_CLOSE} onClick={() => setMsg(null)}>✕</button>
            </div>
          )}
        </div>
      )}

      <ChartSection
        candles={candles}
        strat={strat}
        result={artifact?.result ?? null}
        splitIndex={liveContext?.range.holdout?.splitIndex ?? null}
        selected={selected}
        loadingCandles={loadingCandles}
        appliedKeys={appliedKeys}
        onChangeParam={setNum}
        onError={setErr}
        onMessage={setMsg}
        helpChartText={HELP.chart}
        helpReplayText={HELP.replay}
      />

      <div className="backtest-layout" data-testid="backtest-layout" style={S.panel}>
        {/* left column: data + strategy */}
        <div style={{ display: 'grid', gap: 12, minWidth: 0 }}>
          <DatasetSection
            datasets={datasets}
            selId={selId}
            busyData={busyData}
            candles={candles}
            tauriAvailable={isTauri()}
            helpText={HELP.dataset}
            onSelectDataset={selectDataset}
            onLoadSample={loadSample}
            onRefresh={() => refresh().catch((e) => setErr(String(e)))}
            onDownloaded={refresh}
            onDelete={deleteDataset}
            onImport={importCandles}
            onImportError={setErr}
          />

          <StrategySection
            strat={strat}
            onStratChange={changeStrategy}
            stratName={stratName}
            onStratNameChange={changeStrategyName}
            savedStrategies={savedStrategies}
            savedStrategyId={savedStrategyId}
            loadingStrategies={loadingStrategies || preparingStrategyGen != null}
            onSelectSaved={selectSavedStrategy}
            onLoadStrategy={loadSavedStrategy}
            onHideStrategy={hideStrategy}
            onRefreshStrategies={() => refreshStrategies().catch((e) => setErr(String(e)))}
            appliedKeys={appliedKeys}
            onChangeParam={setNum}
            holdout={holdout}
            onHoldoutToggle={(checked) => {
              invalidateRun(); // the split is part of the run context
              setHoldout(checked);
            }}
            holdoutPct={holdoutPct}
            onHoldoutPctChange={(n) => {
              invalidateRun(); // a stale split no longer matches the new %
              setHoldoutPct(n);
            }}
            help={{ strategy: HELP.strategy, exec: HELP.exec, holdout: HELP.holdout }}
          />
        </div>

        {/* right column: results (metrics table + export + save + metrics pop-out) */}
        <ResultsSection
          artifact={artifact}
          stale={staleResult}
          sweep={completedSweep && { completed: completedSweep, minTrades: sweepMinTrades }}
          stratName={stratName}
          saving={saving}
          saveAsNewVersion={artifact?.sourceStrategy != null && artifact.strategyHash !== artifact.sourceStrategy.strategy_hash}
          onSave={save}
          onError={setErr}
          onMessage={setMsg}
          help={{ metrics: HELP.metrics, save: HELP.save, equity: HELP.equity, monthly: HELP.monthly, risk: HELP.risk }}
        />
      </div>

      {candles.length > 0 && (
        <SweepSection
          // BUG-SWEEP-CONTEXT-001: the sweep reads the same live description the
          // run does, so its grid can be bound to (and compared against) exactly
          // the inputs a backtest would use — no per-field prop drift.
          liveContext={liveContext}
          ensureCandles={ensureCandles}
          onApplyCombo={(patch, keys, message) => {
            // Apply Best / any heatmap cell is a strategy edit like the rest
            // (audit repro C): it must invalidate the previous completed run.
            changeStrategy((s) => ({ ...s, ...patch }));
            setAppliedKeys(keys);
            setMsg(message);
          }}
          onClearApplied={() => setAppliedKeys([])}
          completedSweep={completedSweep}
          onCompletedSweep={setCompletedSweep}
          minTrades={sweepMinTrades}
          onMinTrades={setSweepMinTrades}
          onSwept={(combos) => {
            if (datasetKey != null) setSweptCombos((all) => ({ ...all, [datasetKey]: (all[datasetKey] ?? 0) + combos }));
          }}
          resetSignal={sweepResetSignal}
          help={{ sweep: HELP.sweep, runSweep: HELP.runSweep, applyBest: HELP.applyBest, stability: HELP.stability }}
        />
      )}

      <SessionLog
        runs={sessionRuns}
        datasetKey={datasetKey}
        sweptCombos={(datasetKey != null && sweptCombos[datasetKey]) || 0}
        helpText={HELP.sessionLog}
        onRestore={restoreRun}
      />

      {/* RUNNER-UI-001b-2: the backend discovery runner reads the same live
          description the interactive run and the sweep do. Mounted
          unconditionally, unlike the sweep, because it must be able to adopt a
          run that startup recovery left paused even before a dataset is chosen. */}
      <DiscoveryPanel liveContext={liveContext} onMessage={setMsg} onOpenRecord={(recordId) => setRecordRequest({ recordId })} />
      <CampaignPanel strategy={strat} />

      {/* P01: re-open saved validation records / summaries / trades. Reads on
          demand only, so a run finishing in the panel above never swaps out
          what the user is looking at here. */}
      <ResultsExplorer request={recordRequest} />
      <ResearchHistory />

      <RunBar
        setting={[
          selected ? datasetName(selected) : null,
          stratName.trim() || '未命名的策略',
          holdout ? `末 ${holdoutPct}% 為樣本外` : null,
        ].filter((part) => part !== null).join(' ／ ')}
        blocked={runBlocked()}
        running={running}
        metrics={artifact?.result.metrics ?? null}
        stale={staleResult}
        helpText={HELP.run}
        onRun={run}
      />
    </div>
  );
}

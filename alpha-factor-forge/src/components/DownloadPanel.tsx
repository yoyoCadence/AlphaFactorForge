// PARITY-002 — download BTC or ETH candles from Binance through the backend.
// It can take minutes, so the rest of the page stays usable meanwhile, and the
// page does not switch to the new data by itself.
import React, { useEffect, useRef, useState } from 'react';
import {
  describeDownload, DOWNLOAD_INTERVALS, DOWNLOAD_PAIRS, FIRST_DAY, lastYear, rangeProblem, utcDay,
} from '../services/candleDownload';
import type { DownloadProgress } from '../tauri-client/commands';
import { db } from '../tauri-client/dataClient';
import { useTheme } from '../theme/ThemeProvider';
import { makeStyles } from './panelStyles';

const POLL_MS = 500;

export interface DownloadPanelProps {
  available: boolean;
  /** The dataset now in use. */
  selId: number | null;
  /** The list of datasets has a new one. */
  onDownloaded: () => Promise<unknown>;
  onSelect: (id: number) => void;
}

interface Answer { kind: 'ok' | 'warn' | 'error'; text: string; datasetId: number | null }

export function DownloadPanel({ available, selId, onDownloaded, onSelect }: DownloadPanelProps): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const [pair, setPair] = useState<string>(DOWNLOAD_PAIRS[0]);
  const [interval, setInterval_] = useState<string>('1h');
  const [range, setRange] = useState(() => lastYear(Date.now()));
  const [running, setRunning] = useState<'no' | 'yes' | 'cancelling'>('no');
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const today = utcDay(Date.now());
  const problem = rangeProblem(range.from, range.to, today);
  const busy = running !== 'no';
  const panel = useRef<HTMLDetailsElement>(null);
  const start = useRef<HTMLButtonElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  /** Started before this page loaded, so its answer does not come here. */
  const earlier = useRef(false);
  const refocus = useRef(false);

  useEffect(() => {
    if (!available) return;
    db.getDownloadProgress().then((now) => {
      if (now === null) return;
      earlier.current = true;
      setRunning((current) => (current === 'no' ? 'yes' : current));
      setProgress(now);
      if (panel.current) panel.current.open = true;
    }, () => undefined);
  }, [available]);

  useEffect(() => {
    if (!busy) {
      // The cancel button is gone, and the keyboard would start from the top.
      if (refocus.current && document.activeElement === document.body) start.current?.focus();
      refocus.current = false;
      return;
    }
    const timer = globalThis.setInterval(() => {
      // A missed reading does not matter: the next one follows.
      db.getDownloadProgress().then((now) => {
        if (now !== null) setProgress(now);
        else if (earlier.current) {
          earlier.current = false;
          void onDownloaded().catch(() => undefined).then(() => {
            setAnswer({ kind: 'ok', text: '先前的下載已經結束，有下載到的資料會在資料集清單裡', datasetId: null });
            ended();
          });
        }
      }, () => undefined);
    }, POLL_MS);
    return () => globalThis.clearInterval(timer);
  }, [busy]);

  function ended() {
    refocus.current ||= stop.current !== null && document.activeElement === stop.current;
    setRunning('no');
  }

  async function download() {
    setRunning('yes');
    setProgress(null);
    setAnswer(null);
    const name = `${pair} · ${interval}`;
    try {
      const result = await db.downloadCandles({ instrumentId: `crypto:binance:${pair}`, interval, ...range });
      if (result === null) {
        setAnswer({ kind: 'warn', text: '已取消。拿到的檔案會留著，下次不必重新下載', datasetId: null });
        return;
      }
      if (result.datasetId !== null) await onDownloaded();
      const { kind, text } = describeDownload(result);
      setAnswer({ kind, text: `${name}：${text}`, datasetId: result.datasetId });
    } catch (error) {
      setAnswer({ kind: 'error', text: `下載失敗：${error instanceof Error ? error.message : String(error)}`, datasetId: null });
    } finally {
      ended();
    }
  }

  async function cancel() {
    refocus.current = true;
    setRunning('cancelling');
    try {
      await db.cancelDownload();
    } catch {
      setRunning('yes'); // so it can be tried again
    }
  }

  const field = (label: string, control: React.ReactElement) => (
    <label style={{ display: 'flex', flexDirection: 'column', gap: 3, flex: '1 1 110px', minWidth: 0 }}>
      <span style={S.label}>{label}</span>
      {control}
    </label>
  );
  const choice = (value: string, options: readonly string[], onChange: (value: string) => void) => (
    <select value={value} disabled={busy} onChange={(e) => onChange(e.target.value)} style={{ ...S.input, fontSize: 11 }}>
      {options.map((option) => <option key={option}>{option}</option>)}
    </select>
  );
  const day = (key: 'from' | 'to') => (
    <input
      type="date"
      min={FIRST_DAY}
      max={today}
      value={range[key]}
      disabled={busy}
      onChange={(e) => {
        const { value } = e.target;
        setRange((current) => ({ ...current, [key]: value }));
      }}
      style={{ ...S.input, fontSize: 11 }}
    />
  );

  return (
    <details ref={panel} data-testid="download-panel" style={{ marginBottom: 8, fontSize: 11 }}>
      <summary style={{ cursor: 'pointer' }}>從 Binance 下載</summary>
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, margin: '6px 0' }}>
        {field('商品', choice(pair, DOWNLOAD_PAIRS, setPair))}
        {field('週期', choice(interval, DOWNLOAD_INTERVALS, setInterval_))}
        {field('開始日期（UTC）', day('from'))}
        {field('結束日期（UTC，含當天）', day('to'))}
      </div>
      {problem !== null && <div role="alert" style={{ color: t.color.danger, marginBottom: 6 }}>{problem}</div>}
      <div style={{ color: t.color.muted, marginBottom: 6 }}>下載的資料會附上來源紀錄，之後不能刪除。</div>
      <button ref={start} type="button" style={S.btnGhost} onClick={download} disabled={busy || problem !== null || !available} aria-busy={busy}>
        {busy ? '下載中…' : '下載'}
      </button>
      {busy && (
        <button ref={stop} type="button" style={{ ...S.btnGhost, marginLeft: 6 }} onClick={cancel} disabled={running === 'cancelling'}>
          {running === 'cancelling' ? '取消中…' : '取消下載'}
        </button>
      )}
      {busy && progress && (
        <div data-testid="download-progress" style={{ color: t.color.muted, marginTop: 4, overflowWrap: 'anywhere' }}>
          已送出 {progress.requests} 次請求，目前：{progress.file}
        </div>
      )}
      <div role="status" data-testid="download-answer">
        {answer && (
          <div style={{ color: { ok: t.color.ok, warn: t.color.warn, error: t.color.danger }[answer.kind], marginTop: 4 }}>{answer.text}</div>
        )}
      </div>
      {answer?.datasetId != null && answer.datasetId !== selId && (
        <button type="button" style={{ ...S.btnGhost, marginTop: 4 }} onClick={() => onSelect(answer.datasetId!)}>改用這份資料</button>
      )}
    </details>
  );
}

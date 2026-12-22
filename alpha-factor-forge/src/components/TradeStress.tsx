// FEAT-ROBUSTNESS-001 S3 — the backtest's own trades, reordered and redrawn a
// thousand times: how much of the result depended on luck.
import React, { useEffect, useState } from 'react';
import type { BacktestResult } from '../core/backtest';
import { fmtPct } from '../services/resultsExplorer';
import { tradePaths, type StressBand, type StressResult } from '../services/tradeStress';
import { runInWorker } from '../services/workerJob';
import { useTheme } from '../theme/ThemeProvider';
import { makeStyles } from './panelStyles';

export interface StressOutcome {
  /** Null below two trades; absent while it is computed. */
  stress?: StressResult | null;
  error?: string;
}

/** The stress test of a finished backtest, computed in the background. */
export function useTradeStress(result: BacktestResult | null, startEquity: number): StressOutcome {
  // Remembered with the result it belongs to, so it can never describe another.
  const [done, setDone] = useState<{ of: BacktestResult; outcome: StressOutcome } | null>(null);

  useEffect(() => {
    if (!result || result.trades.length < 2) return;
    let current = true;
    const finish = (outcome: StressOutcome) => { if (current) setDone({ of: result, outcome }); };
    const job = runInWorker({ type: 'stress', jobId: 'stress', payload: tradePaths(result, startEquity) }, 'stressResult');
    job.promise.then((value) => finish({ stress: value }), (e) => finish({ error: e instanceof Error ? e.message : String(e) }));
    return () => {
      current = false;
      job.cancel();
    };
  }, [result, startEquity]);

  if (result && result.trades.length < 2) return { stress: null };
  return done !== null && done.of === result ? done.outcome : {};
}

export function TradeStress({ outcome: { stress, error }, actual, open, onOpenChange }: {
  outcome: StressOutcome;
  /** The backtest's own numbers, to compare with. */
  actual: { netReturn: number; maxDrawdown: number };
  /** Held by the caller, like the trade list's: this unmounts on every run. */
  open: boolean;
  onOpenChange: (open: boolean) => void;
}): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  return (
    <details data-testid="trade-stress" style={{ marginTop: 12, fontSize: 12 }} open={open} onToggle={(e) => onOpenChange(e.currentTarget.open)}>
      <summary style={{ ...S.label, cursor: 'pointer' }}>壓力測試：換一種運氣會怎樣？</summary>
      {stress === null && <p style={{ color: t.color.muted }}>至少要有 2 筆交易才能測試。</p>}
      {error && <p role="alert" style={{ color: t.color.danger }}>壓力測試失敗：{error}</p>}
      {!error && stress === undefined && <p role="status" style={{ color: t.color.muted }}>計算中…</p>}
      {open && stress && <StressTable stress={stress} actual={actual} />}
    </details>
  );
}

export function StressTable({ stress, actual }: { stress: StressResult; actual: { netReturn: number; maxDrawdown: number } }): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const { reordered, redrawn, trades, runs } = stress;
  const cell: React.CSSProperties = { padding: '3px 8px', textAlign: 'right', whiteSpace: 'nowrap' };
  const text: React.CSSProperties = { ...cell, textAlign: 'left' };
  const rows: [string, string, number, StressBand][] = [
    ['同樣的交易，換順序', '最大回撤', actual.maxDrawdown, reordered.drawdown],
    ['從這些交易重抽', '最大回撤', actual.maxDrawdown, redrawn.drawdown],
    ['從這些交易重抽', '淨報酬', actual.netReturn, redrawn.netReturn],
  ];
  const share = (value: number) => `${Math.round(value * 100)}%`;
  return (
    <>
      <div style={{ overflowX: 'auto', marginTop: 6 }}>
        <table style={{ borderCollapse: 'collapse', fontFamily: t.font.mono, fontSize: 11 }}>
          <thead>
            <tr>
              {['做法', '指標', '這次回測', '較好的 5%', '中間', '較差的 5%'].map((label, i) => (
                <th key={label} style={{ ...S.tableHead, ...(i < 2 ? text : cell) }}>{label}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map(([method, metric, value, band]) => (
              <tr key={method + metric} style={S.tableRow}>
                <td style={text}>{method}</td>
                <td style={text}>{metric}</td>
                <td style={cell}>{fmtPct(value)}</td>
                <td style={cell}>{fmtPct(band.better)}</td>
                <td style={cell}>{fmtPct(band.middle)}</td>
                <td style={{ ...cell, fontWeight: 600 }}>{fmtPct(band.worse)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p data-testid="trade-stress-summary" style={{ margin: '6px 0' }}>
        用這 {trades} 筆交易各模擬 {runs.toLocaleString('en-US')} 次：換順序後，{share(reordered.deeper)} 的回撤比這次更深；重抽後，{share(redrawn.losing)} 是虧損。
      </p>
      <p style={{ margin: 0, color: t.color.muted }}>
        「較差的 5%」是指每 20 次約有 1 次比它更差。這裡假設每筆交易互不相關。實際上虧損常接連發生，所以真正的風險通常更高；交易越少，重抽越只是重複同幾筆。換順序不會改變淨報酬，所以沒有列出。
      </p>
    </>
  );
}

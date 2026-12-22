// FEAT-ROBUSTNESS-001 — the runs of this session: how many tries, what each one
// changed, a way back to its settings, and two of them side by side.
import React, { useState } from 'react';
import type { ParamsStrategy } from '../services/strategy';
import { changedSettings, strategiesTried, togglePick, type SessionRun } from '../services/sessionLog';
import { useTheme } from '../theme/ThemeProvider';
import { HelpTip } from './HelpTip';
import { METRIC_ROWS } from './MetricsTable';
import { makeStyles } from './panelStyles';
import { DIRECTION_LABEL, EXEC_FIELDS, FILL_LABEL, IND_FIELDS, MODE_LABEL, SIG_LABEL } from './StrategySection';

const NUMBER_LABEL = Object.fromEntries([...IND_FIELDS, ...EXEC_FIELDS].map(({ key, label }) => [key, label]));

/** For example 「快線 MA 9→12、進場規則不同」. */
export function describeChanges(before: ParamsStrategy, after: ParamsStrategy): string {
  const change = <K extends keyof ParamsStrategy>(key: K, name: string, text: (value: ParamsStrategy[K]) => string) =>
    `${name} ${text(before[key])}→${text(after[key])}`;
  return changedSettings(before, after).map((key) => {
    switch (key) {
      case 'mode': return change(key, '模式', (mode) => MODE_LABEL[mode]);
      case 'entrySig': return change(key, '進場', (signal) => SIG_LABEL[signal]);
      case 'exitSig': return change(key, '出場', (signal) => SIG_LABEL[signal]);
      case 'direction': return change(key, '方向', (direction) => DIRECTION_LABEL[direction]);
      case 'fillMode': return change(key, '成交價', (fill) => FILL_LABEL[fill]);
      case 'entryRules': return '進場規則不同';
      case 'exitRules': return '出場規則不同';
      case 'entryCode': return '進場程式碼不同';
      case 'exitCode': return '出場程式碼不同';
      case 'codeLogic': return '程式碼的邏輯規則不同';
      default: return change(key, NUMBER_LABEL[key], String);
    }
  }).join('、');
}

const COLUMNS = ['比較', '#', '時間（本機）', '資料集', '策略', '和上一次的差別', '淨報酬', '樣本外報酬', 'Sharpe', '最大回撤', '交易數', '設定'];
const TEXT_COLUMNS = ['比較', '時間（本機）', '資料集', '策略', '和上一次的差別', '設定'];
const metric = (label: string) => METRIC_ROWS.find((row) => row.label === label)!.fmt;

export function SessionLog({ runs, datasetKey, sweptCombos, helpText, onRestore }: {
  /** Oldest first. */
  runs: readonly SessionRun[];
  /** The selected dataset, whose tries are counted. */
  datasetKey: string | null;
  /** Parameter combinations the finished sweeps tested on it. */
  sweptCombos: number;
  helpText: string;
  onRestore: (run: SessionRun) => void;
}): React.ReactElement | null {
  const t = useTheme();
  const S = makeStyles(t);
  const [picked, setPicked] = useState<number[]>([]);
  if (runs.length === 0 && sweptCombos === 0) return null;
  const cell: React.CSSProperties = { padding: '3px 8px', whiteSpace: 'nowrap', textAlign: 'right' };
  const text: React.CSSProperties = { ...cell, textAlign: 'left' };
  const pair = runs.filter((run) => picked.includes(run.no));
  return (
    <section data-testid="session-log" aria-label="本次實驗紀錄" style={{ ...S.card, marginTop: 12 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <h2 style={{ ...S.h2, margin: 0 }}>本次實驗紀錄</h2>
        <HelpTip id="session-log" label="本次實驗紀錄" text={helpText} />
        <span data-testid="session-tries" style={{ fontSize: 12 }}>
          目前的資料集已試 <strong>{datasetKey == null ? 0 : strategiesTried(runs, datasetKey)}</strong> 種策略設定，另掃描 <strong>{sweptCombos}</strong> 組參數
        </span>
      </div>
      {runs.length > 0 && (
        <div style={{ overflow: 'auto', maxHeight: 280, marginTop: 8 }}>
          <table style={{ width: '100%', borderCollapse: 'collapse', fontFamily: t.font.mono, fontSize: 11 }}>
            <thead>
              <tr>
                {COLUMNS.map((label) => (
                  <th key={label} style={{ ...S.tableHead, ...(TEXT_COLUMNS.includes(label) ? text : cell), position: 'sticky', top: 0, background: t.chart.bg }}>{label}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {runs.map((run, i) => {
                const before = runs[i - 1];
                return (
                  <tr key={run.no} data-testid={`session-run-${run.no}`} style={S.tableRow}>
                    <td style={text}><input type="checkbox" aria-label={`比較第 ${run.no} 次`} checked={picked.includes(run.no)} onChange={() => setPicked((now) => togglePick(now, run.no))} /></td>
                    <td style={cell}>{run.no}</td>
                    <td style={text}>{new Date(run.finishedAt).toLocaleTimeString('en-GB')}</td>
                    <td style={text}>{run.datasetName}</td>
                    <td style={text}>{run.strategyName || '（未命名）'}</td>
                    <td style={{ ...text, whiteSpace: 'normal', minWidth: 180 }}>{before ? describeChanges(before.strategy, run.strategy) || '設定相同' : '—'}</td>
                    <td style={{ ...cell, fontWeight: 600 }}>{metric('淨報酬')(run.full)}</td>
                    <td style={cell}>{run.outSample ? metric('淨報酬')(run.outSample) : '—'}</td>
                    <td style={cell}>{metric('Sharpe')(run.full)}</td>
                    <td style={cell}>{metric('最大回撤')(run.full)}</td>
                    <td style={cell}>{metric('交易數')(run.full)}</td>
                    <td style={text}><button type="button" aria-label={`還原第 ${run.no} 次的設定`} style={{ ...S.btnGhost, padding: '2px 8px' }} onClick={() => onRestore(run)}>還原</button></td>
                  </tr>
                );
              }).reverse()}
            </tbody>
          </table>
        </div>
      )}
      {pair.length === 2 && <Comparison a={pair[0]} b={pair[1]} />}
    </section>
  );
}

function Comparison({ a, b }: { a: SessionRun; b: SessionRun }): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const cell: React.CSSProperties = { padding: '3px 12px', textAlign: 'right' };
  const outSample = a.outSample != null && b.outSample != null;
  const columns = [
    { label: '全期', a: a.full, b: b.full },
    ...(outSample ? [{ label: '樣本外', a: a.outSample!, b: b.outSample! }] : []),
  ];
  return (
    <div data-testid="session-compare" style={{ marginTop: 10, fontSize: 12 }}>
      <div>第 {a.no} 次 → 第 {b.no} 次：{describeChanges(a.strategy, b.strategy) || '設定相同'}</div>
      {a.datasetKey !== b.datasetKey && (
        <div data-testid="session-compare-warning" style={{ marginTop: 4 }}><span style={{ color: t.color.warn }}>⚠</span> 兩次用的資料集不同，數字不能直接比較</div>
      )}
      <div style={{ overflowX: 'auto' }}>
        <table style={{ borderCollapse: 'collapse', fontFamily: t.font.mono, fontSize: 11, marginTop: 6 }}>
          <thead>
            <tr>
              <th style={{ ...S.tableHead, ...cell, textAlign: 'left' }}>指標</th>
              {columns.flatMap(({ label }) => [a, b].map((run) => <th key={`${label}${run.no}`} style={{ ...S.tableHead, ...cell }}>第 {run.no} 次{outSample ? ` ${label}` : ''}</th>))}
            </tr>
          </thead>
          <tbody>
            {METRIC_ROWS.map(({ label, fmt }) => (
              <tr key={label} style={S.tableRow}>
                <td style={{ ...cell, textAlign: 'left' }}>{label}</td>
                {columns.flatMap((column) => [column.a, column.b].map((metrics, i) => <td key={`${column.label}${i}`} style={cell}>{fmt(metrics)}</td>))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

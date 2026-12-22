// FEAT-RESULT-VIZ-001 — what lies behind a run's headline numbers: the return
// of each month, and every trade.

import React, { useState } from 'react';
import type { ClosedTrade } from '../core/metrics';
import { heatColor, heatTextColor } from '../charts/chartPaint';
import { signedPercent } from '../charts/equityCurve';
import { fmtNum, fmtPct, fmtTime } from '../services/resultsExplorer';
import type { MonthlyGridRow } from '../services/monthlyGrid';
import { useTheme } from '../theme/ThemeProvider';
import { makeStyles } from './panelStyles';
import { tradePriceDigits } from './ResultsExplorer';

/** Rows added per step: a minute-bar run can hold tens of thousands of trades. */
export const TRADES_STEP = 200;

/** Gains and losses each shade from the skin's neutral surface toward its own
 *  up or down colour. The signed number is always printed, so colour only helps
 *  the eye and is never the only cue. */
export function MonthlyReturns({ rows }: { rows: MonthlyGridRow[] }): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const strongest = Math.max(...rows.flatMap((row) => row.months.map((value) => Math.abs(value ?? 0))));
  const head: React.CSSProperties = { ...S.tableHead, padding: '3px 2px', textAlign: 'center' };
  const cell: React.CSSProperties = { padding: '5px 2px', textAlign: 'center', whiteSpace: 'nowrap' };
  return (
    <div style={{ overflowX: 'auto' }}>
      <table data-testid="monthly-returns" style={{ width: '100%', minWidth: 620, borderCollapse: 'separate', borderSpacing: 2, tableLayout: 'fixed', fontFamily: t.font.mono, fontSize: 10.5 }}>
        <thead>
          <tr>
            <th style={head}>年</th>
            {Array.from({ length: 12 }, (_, i) => <th key={i} style={head}>{i + 1}月</th>)}
            <th style={head}>全年</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.year}>
              <th scope="row" style={head}>{row.year}</th>
              {row.months.map((value, i) => {
                if (value === null) return <td key={i} />;
                const ramp = { ...t.chart, accent: value >= 0 ? t.chart.up : t.chart.down };
                const strength = strongest > 0 ? Math.abs(value) / strongest : 0;
                return (
                  <td key={i} title={`${row.year} 年 ${i + 1} 月 ${signedPercent(value)}`} style={{ ...cell, background: heatColor(ramp, strength), color: heatTextColor(ramp, strength) }}>
                    {monthText(value)}
                  </td>
                );
              })}
              <td style={{ ...cell, fontWeight: 700 }}>{monthText(row.total)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** One decimal without the % sign, so twelve months fit one row. */
function monthText(value: number): string {
  const text = (value * 100).toFixed(1);
  return Number(text) === 0 ? '0.0' : value > 0 ? `+${text}` : text;
}

export function RunTrades({ trades, open, onOpenChange }: {
  trades: readonly ClosedTrade[];
  /** Held by the caller: this unmounts on every run, and would close again. */
  open: boolean;
  onOpenChange: (open: boolean) => void;
}): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const [shown, setShown] = useState(TRADES_STEP);
  const cell: React.CSSProperties = { padding: '3px 8px', whiteSpace: 'nowrap', textAlign: 'right' };
  const rest = trades.length - shown;
  return (
    <details data-testid="run-trades" style={{ marginTop: 12 }} open={open} onToggle={(e) => onOpenChange(e.currentTarget.open)}>
      <summary style={{ ...S.label, cursor: 'pointer' }}>交易明細（{trades.length} 筆）</summary>
      {trades.length === 0 ? (
        <p style={{ color: t.color.muted, fontSize: 12 }}>這次回測沒有任何交易。</p>
      ) : (
        <div style={{ overflow: 'auto', maxHeight: 320, marginTop: 6 }}>
          <table style={{ width: '100%', borderCollapse: 'collapse', fontFamily: t.font.mono, fontSize: 11 }}>
            <thead>
              <tr>
                {['#', '方向', '進場（UTC）', '出場（UTC）', '進場價', '出場價', '損益', '損益%', '持有 K 棒'].map((label) => (
                  <th key={label} style={{ ...S.tableHead, padding: '3px 8px', whiteSpace: 'nowrap', position: 'sticky', top: 0, background: t.chart.bg }}>{label}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {trades.slice(0, shown).map((trade, i) => {
                const digits = tradePriceDigits({ entry_price: trade.entryPrice, exit_price: trade.exitPrice });
                return (
                  <tr key={i} style={S.tableRow}>
                    <td style={cell}>{i + 1}</td>
                    <td style={cell}>{trade.side}</td>
                    <td style={cell}>{fmtTime(trade.entryTime)}</td>
                    <td style={cell}>{fmtTime(trade.exitTime)}</td>
                    <td style={cell}>{fmtNum(trade.entryPrice, digits)}</td>
                    <td style={cell}>{fmtNum(trade.exitPrice, digits)}</td>
                    <td style={cell}>{fmtNum(trade.pnl, 2)}</td>
                    <td style={{ ...cell, fontWeight: 600 }}>{fmtPct(trade.pnlPct)}</td>
                    <td style={cell}>{trade.bars}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {rest > 0 && (
            <button data-testid="run-trades-more" style={{ ...S.btnGhost, margin: '8px 0' }} onClick={() => setShown((n) => n + TRADES_STEP)}>
              再顯示 {Math.min(rest, TRADES_STEP)} 筆（還有 {rest} 筆）
            </button>
          )}
        </div>
      )}
    </details>
  );
}

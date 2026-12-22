// UX-LAYOUT-001 — the page is several screens tall, so Run, what it will run
// on, and the last result stay at the bottom of the window.
import React from 'react';
import type { Metrics } from '../core/metrics';
import { useTheme } from '../theme/ThemeProvider';
import { HelpTip } from './HelpTip';
import { METRIC_ROWS } from './MetricsTable';
import { makeStyles } from './panelStyles';

const SHOWN = ['淨報酬', '最大回撤', '交易數'].map((label) => METRIC_ROWS.find((row) => row.label === label)!);

/** The section with the full results, where 「看結果」 goes. */
export const RESULTS_ID = 'backtest-results';

export function RunBar({ setting, blocked, running, metrics, stale, helpText, onRun }: {
  /** The data and strategy a run uses now. */
  setting: string;
  /** Why it cannot run, or null. */
  blocked: string | null;
  running: boolean;
  /** Of the run that still matches the settings. */
  metrics: Metrics | null;
  /** There was a run, but the settings changed since. */
  stale: boolean;
  helpText: string;
  onRun: () => void;
}): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  return (
    <div
      className="run-bar"
      data-testid="run-bar"
      style={{ background: t.color.bg, borderTop: `${t.shape.borderWidth}px solid ${t.color.line}`, fontSize: 12 }}
    >
      <button data-testid="run-backtest" style={{ ...S.btn, flex: 'none', minWidth: 150 }} onClick={onRun} disabled={running || blocked !== null} aria-busy={running}>
        {running ? '回測中…' : '▶ 執行回測'}
      </button>
      <HelpTip id="run" label="執行回測" text={helpText} opens="up" />
      <span className="run-bar-setting" data-testid="run-bar-setting" title={blocked ?? setting} style={{ color: blocked === null ? t.color.muted : t.color.warn }}>
        {blocked ?? setting}
      </span>
      {metrics && (
        <span data-testid="run-bar-result" style={{ display: 'flex', gap: 12, whiteSpace: 'nowrap' }}>
          {SHOWN.map(({ label, fmt }) => (
            <span key={label}><span style={{ color: t.color.muted }}>{label}</span> <b>{fmt(metrics)}</b></span>
          ))}
        </span>
      )}
      {stale && <span data-testid="run-bar-stale" style={{ color: t.color.warn, whiteSpace: 'nowrap' }}>設定已變更，請重新執行</span>}
      {metrics && (
        <button type="button" style={{ ...S.btnGhost, flex: 'none' }} onClick={() => document.getElementById(RESULTS_ID)?.scrollIntoView()}>
          看結果
        </button>
      )}
    </div>
  );
}

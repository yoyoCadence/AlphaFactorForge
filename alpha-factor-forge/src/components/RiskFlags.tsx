// FEAT-ROBUSTNESS-001 F2 — the reasons to distrust a backtest, one line each.
// The rules are in services/overfitRisk.ts.

import React from 'react';
import type { RiskFlag, RiskLevel } from '../services/overfitRisk';
import { useTheme } from '../theme/ThemeProvider';
import { HelpTip } from './HelpTip';
import { makeStyles } from './panelStyles';

export function RiskFlags({ flags, help }: { flags: readonly RiskFlag[]; help: string }): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  // Grey for "nothing found" too: only the word may tell it from "cannot tell".
  const mark: Record<RiskLevel, { sign: string; word: string; color: string }> = {
    red: { sign: '■', word: '紅燈', color: t.color.danger },
    yellow: { sign: '▲', word: '黃燈', color: t.color.warn },
    none: { sign: '–', word: '沒有發現', color: t.color.muted },
    unknown: { sign: '○', word: '無法判斷', color: t.color.muted },
  };
  return (
    <div style={{ marginBottom: 12 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginBottom: 4 }}>
        <h3 style={{ ...S.label, margin: 0 }}>過度擬合警訊</h3>
        <HelpTip id="risk" label="過度擬合警訊" text={help} />
      </div>
      <ul data-testid="risk-flags" style={{ listStyle: 'none', margin: 0, padding: 0, display: 'grid', gap: 3, fontSize: 12 }}>
        {flags.map(({ id, name, rule, level, finding }) => {
          const { sign, word, color } = mark[level];
          const raised = level === 'red' || level === 'yellow';
          return (
            <li key={id} data-testid={`risk-${id}`} data-level={level} style={{ display: 'flex', alignItems: 'baseline', gap: 6, flexWrap: 'wrap' }}>
              <span aria-hidden="true" style={{ color, width: 12, textAlign: 'center' }}>{sign}</span>
              <span style={{ width: 56, color: raised ? t.color.ink : t.color.muted, fontWeight: raised ? 700 : 400 }}>{word}</span>
              <span style={{ width: 62, color: t.color.ink }}>{name}</span>
              <span style={{ alignSelf: 'center' }}><HelpTip id={`risk-${id}`} label={name} text={rule} /></span>
              <span style={{ color: t.color.muted }}>{finding}</span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

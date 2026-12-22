// FEAT-RESULT-VIZ-001 — the six numbers to read first. Formats and sample
// columns come from MetricsTable, so a tile can never disagree with the table.

import React from 'react';
import { useTheme } from '../theme/ThemeProvider';
import { METRIC_ROWS, metricColumns, type MetricsTableData } from './MetricsTable';

/** Return, the risk taken for it, and how many trades it rests on. */
export const KPI_LABELS = ['淨報酬', '最大回撤', 'Sharpe', 'Profit Factor', '勝率', '交易數'] as const;

export function KpiTiles({ data, buyHoldReturn }: {
  data: MetricsTableData;
  /** Formatted return of buy-and-hold over the same bars. */
  buyHoldReturn: string;
}): React.ReactElement {
  const t = useTheme();
  const [full, ...samples] = metricColumns(data);
  // Outlined, not filled: on the skins' tinted surface this small grey text
  // drops below 4.5:1 in four of them.
  return (
    <dl data-testid="kpi-tiles" style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(118px, 1fr))', gap: 8, margin: 0 }}>
      {KPI_LABELS.map((label) => {
        const { fmt } = METRIC_ROWS.find((row) => row.label === label)!;
        const notes = [
          ...samples.map((sample) => [sample.label, fmt(sample.metrics)]),
          ...(label === '淨報酬' ? [['買進持有', buyHoldReturn]] : []),
        ];
        return (
          <div key={label} data-testid={`kpi-${label}`} style={{ padding: '8px 10px', border: `1px solid ${t.color.line}`, borderRadius: t.shape.radiusSm }}>
            <dt style={{ fontSize: 11, color: t.color.muted }}>{label}</dt>
            <dd style={{ margin: '2px 0 0', fontSize: 20, fontWeight: 600, color: t.color.ink }}>{fmt(full.metrics)}</dd>
            {notes.map(([name, value]) => (
              <dd key={name} style={{ margin: '2px 0 0', display: 'flex', justifyContent: 'space-between', gap: 6, fontSize: 11, color: t.color.muted }}>
                <span>{name}</span>
                <span style={{ fontVariantNumeric: 'tabular-nums' }}>{value}</span>
              </dd>
            ))}
          </div>
        );
      })}
    </dl>
  );
}

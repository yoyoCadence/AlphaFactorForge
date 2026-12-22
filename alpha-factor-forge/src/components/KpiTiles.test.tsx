import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { computeMetrics, type Metrics } from '../core/metrics';
import { KPI_LABELS, KpiTiles } from './KpiTiles';
import { METRIC_ROWS } from './MetricsTable';

const base = computeMetrics({ trades: [], equity: [{ time: 0, equity: 1 }], totalBars: 1, barsPerYear: 365 });
const metrics = (over: Partial<Metrics>): Metrics => ({ ...base, ...over });
const text = (html: string) => html.replace(/<[^>]+>/g, '|').replace(/\|+/g, '|');

it('names only metrics the table has', () => {
  const known = METRIC_ROWS.map((row) => row.label);
  for (const label of KPI_LABELS) expect(known).toContain(label);
});

it('shows a full-period run with buy-and-hold under the return only', () => {
  const out = text(renderToStaticMarkup(
    <KpiTiles buyHoldReturn="16.02%" data={{ full: metrics({ netReturn: 0.1448, maxDrawdown: 0.0835, sharpe: 5.55, profitFactor: Infinity, winRate: 0.4545, tradeCount: 11 }) }} />,
  ));
  expect(out).toBe('|淨報酬|14.48%|買進持有|16.02%|最大回撤|8.35%|Sharpe|5.55|Profit Factor|∞|勝率|45.45%|交易數|11|');
});

it('adds both holdout samples to every tile', () => {
  const out = text(renderToStaticMarkup(
    <KpiTiles buyHoldReturn="0.00%" data={{ full: metrics({ tradeCount: 11 }), inSample: metrics({ tradeCount: 8 }), outSample: metrics({ tradeCount: 3 }) }} />,
  ));
  expect(out).toContain('|交易數|11|樣本內|8|樣本外|3|');
  expect(out.match(/樣本外/g)).toHaveLength(KPI_LABELS.length);
});

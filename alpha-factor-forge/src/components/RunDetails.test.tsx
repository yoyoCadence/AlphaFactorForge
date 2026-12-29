import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ClosedTrade } from '../core/metrics';
import { monthlyGrid } from '../services/monthlyGrid';
import { MonthlyReturns, RunTrades, TRADES_STEP } from './RunDetails';

const cells = (html: string) => [...html.matchAll(/<td title="[^"]*" style="[^"]*background:([^;]+);[^"]*">([^<]*)<\/td>/g)].map((m) => [m[2], m[1]]);

describe('MonthlyReturns', () => {
  it('signs every month, and shades gains and losses apart', () => {
    const html = renderToStaticMarkup(<MonthlyReturns rows={monthlyGrid({ '2024-01': 0.1, '2024-02': -0.1, '2024-03': 0.05, '2024-04': -0.0004, '2024-05': 0 })} />);
    const found = cells(html);
    expect(found.map(([text]) => text)).toEqual(['+10.0', '-10.0', '+5.0', '0.0', '0.0']);
    const [gain, loss, half, , flat] = found.map(([, background]) => background);
    expect(new Set([gain, loss, half, flat]).size).toBe(4);
  });

  it('draws a run that never moved', () => {
    expect(cells(renderToStaticMarkup(<MonthlyReturns rows={monthlyGrid({ '2024-01': 0, '2024-02': 0 })} />))).toHaveLength(2);
  });
});

describe('RunTrades', () => {
  const trade: ClosedTrade = {
    entryTime: Date.UTC(2024, 0, 2, 3), exitTime: Date.UTC(2024, 0, 2, 9), side: 'SHORT',
    entryPrice: 0.00001234, exitPrice: 0.00001111, pnl: 12.345, pnlPct: 0.0987, bars: 6, reason: 'stop-loss',
  };

  it('shows a trade in UTC with a price precise enough to read', () => {
    const html = renderToStaticMarkup(<RunTrades open onOpenChange={() => {}} trades={[trade]} />);
    for (const text of ['1 筆', 'SHORT', '2024-01-02 03:00', '2024-01-02 09:00', '0.00001234', '0.00001111', '9.87%', '停損']) expect(html).toContain(text);
  });

  it('says when there is no trade, and caps a long list', () => {
    expect(renderToStaticMarkup(<RunTrades open onOpenChange={() => {}} trades={[]} />)).toContain('沒有任何交易');
    const html = renderToStaticMarkup(<RunTrades open onOpenChange={() => {}} trades={new Array<ClosedTrade>(TRADES_STEP + 5).fill(trade)} />);
    expect(html.match(/SHORT/g)).toHaveLength(TRADES_STEP);
    expect(html).toContain('再顯示 5 筆（還有 5 筆）');
  });
});

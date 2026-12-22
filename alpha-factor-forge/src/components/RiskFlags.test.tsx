import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import type { RiskFlag, RiskLevel } from '../services/overfitRisk';
import { RiskFlags } from './RiskFlags';

it('says every level in words, and never in green', () => {
  const levels: RiskLevel[] = ['red', 'yellow', 'none', 'unknown'];
  const flags = levels.map((level, i): RiskFlag => ({ id: 'trades', name: `規則${i}`, rule: '', level, finding: `發現${i}` }));
  const html = renderToStaticMarkup(<RiskFlags flags={flags} help="" />);
  const rows = [...html.matchAll(/<li[^>]*>(.*?)<\/li>/g)].map(([, row]) => row);
  expect(rows.map((row) => row.replace(/<button.*?<\/button>/g, '').replace(/<[^>]+>/g, ' ').trim().split(/\s+/))).toEqual([
    ['■', '紅燈', '規則0', '發現0'],
    ['▲', '黃燈', '規則1', '發現1'],
    ['–', '沒有發現', '規則2', '發現2'],
    ['○', '無法判斷', '規則3', '發現3'],
  ]);
  const markColor = rows.map((row) => row.match(/color:([^;"]+)/)![1]);
  expect(markColor[2]).toBe(markColor[3]);
  expect(new Set(markColor).size).toBe(3);
});

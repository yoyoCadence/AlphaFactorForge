import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { StressResult } from '../services/tradeStress';
import { StressTable } from './TradeStress';

const stress: StressResult = {
  trades: 12,
  runs: 1000,
  reordered: { drawdown: { better: 0.11, middle: 0.12, worse: 0.13 }, deeper: 0.444 },
  redrawn: {
    netReturn: { better: 0.33, middle: 0.22, worse: -0.21 },
    drawdown: { better: 0.14, middle: 0.15, worse: 0.16 },
    losing: 0.176,
  },
};

describe('StressTable', () => {
  const html = renderToStaticMarkup(<StressTable stress={stress} actual={{ netReturn: 0.5, maxDrawdown: 0.1 }} />);
  it('puts each number under its own heading', () => {
    const rows = [...html.matchAll(/<tr[^>]*>(.*?)<\/tr>/g)].map(([, row]) => [...row.matchAll(/<t[hd][^>]*>(.*?)<\/t[hd]>/g)].map(([, cell]) => cell));
    expect(rows).toEqual([
      ['做法', '指標', '這次回測', '較好的 5%', '中間', '較差的 5%'],
      ['同樣的交易，換順序', '最大回撤', '10.00%', '11.00%', '12.00%', '13.00%'],
      ['從這些交易重抽', '最大回撤', '10.00%', '14.00%', '15.00%', '16.00%'],
      ['從這些交易重抽', '淨報酬', '50.00%', '33.00%', '22.00%', '-21.00%'],
    ]);
  });

  it('says how often luck went the other way', () => {
    expect(html.replace(/<[^>]+>/g, '')).toContain('用這 12 筆交易各模擬 1,000 次：換順序後，44% 的回撤比這次更深；重抽後，18% 是虧損。');
  });
});

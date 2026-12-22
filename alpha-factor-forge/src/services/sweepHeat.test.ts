import { describe, expect, it } from 'vitest';
import { SWEEP_METRIC_IDS, SWEEP_UNBOUNDED, type SweepCell } from './paramSweep';
import { shadedValue, strongestFromNeutral, sweepNeutral } from './sweepHeat';

const row = (...values: (number | null)[]): SweepCell[] =>
  values.map((metric, x) => ({ x, y: null, metric, trades: metric === null ? 0 : 5 }));

describe('sweepNeutral', () => {
  it('is break-even where the metric has one', () => {
    expect(Object.fromEntries(SWEEP_METRIC_IDS.map((id) => [id, sweepNeutral(id)]))).toEqual({
      net: 0, sharpe: 0, pf: 1, winRate: null, calmar: 0, dd: null,
    });
  });
});

describe('shadedValue', () => {
  it('treats a combo that never traded as break-even, and keeps invalid cells empty', () => {
    expect(shadedValue({ metric: 0, trades: 0 }, 1)).toBe(1);
    expect(shadedValue({ metric: 0, trades: 3 }, 1)).toBe(0);
    expect(shadedValue({ metric: null, trades: 0 }, 1)).toBeNull();
  });
});

describe('strongestFromNeutral', () => {
  it('measures both sides from break-even', () => {
    expect(strongestFromNeutral([row(0.1, -0.3), row(null, 0)], 0)).toBe(0.3);
    expect(strongestFromNeutral([row(0.4, 1.5)], 1)).toBeCloseTo(0.6, 12);
  });
  it('ignores infinite ratios and combos that never traded', () => {
    expect(strongestFromNeutral([row(2, SWEEP_UNBOUNDED, -1)], 0)).toBe(2);
    expect(strongestFromNeutral([[...row(1.2), { x: 9, y: null, metric: 0, trades: 0 }]], 1)).toBeCloseTo(0.2, 12);
  });
  it('is zero when nothing differs from break-even', () => {
    expect(strongestFromNeutral([row(0, null)], 0)).toBe(0);
  });
});

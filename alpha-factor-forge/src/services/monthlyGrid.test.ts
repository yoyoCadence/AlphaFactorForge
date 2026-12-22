import { describe, expect, it } from 'vitest';
import { monthlyReturns } from '../core/metrics';
import { monthlyGrid } from './monthlyGrid';

describe('monthlyGrid', () => {
  it('places each month, leaves gaps empty and compounds the year', () => {
    const grid = monthlyGrid({ '2024-12': 0.1, '2023-11': 0.5, '2024-02': -0.5 });
    expect(grid.map((row) => row.year)).toEqual(['2023', '2024']);
    expect(grid[0].months).toEqual([...new Array(10).fill(null), 0.5, null]);
    expect(grid[0].total).toBeCloseTo(0.5, 12);
    expect(grid[1].months[1]).toBe(-0.5);
    expect(grid[1].months[11]).toBe(0.1);
    expect(grid[1].months.filter((v) => v === null)).toHaveLength(10);
    expect(grid[1].total).toBeCloseTo(-0.45, 12); // 0.5 * 1.1, not -0.4
  });

  it('compounds a whole run to its net return', () => {
    const equity = Array.from({ length: 500 }, (_, i) => ({
      time: Date.UTC(2023, 4, 7) + i * 86_400_000,
      equity: 1000 + 300 * Math.sin(i / 40) + i,
    }));
    const grid = monthlyGrid(monthlyReturns(equity, 1000));
    expect(grid.map((row) => row.year)).toEqual(['2023', '2024']);
    const whole = grid.reduce((growth, row) => growth * (1 + row.total), 1) - 1;
    expect(whole).toBeCloseTo(equity[499].equity / 1000 - 1, 12);
  });

  it('has no rows for no months, and refuses a key that is not a month', () => {
    expect(monthlyGrid({})).toEqual([]);
    for (const key of ['2024-13', '2024-00', '2024-1', 'x']) expect(() => monthlyGrid({ [key]: 0 })).toThrow(/not a YYYY-MM/);
  });
});

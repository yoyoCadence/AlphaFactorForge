import { describe, expect, it } from 'vitest';
import type { SweepCell, SweepResult } from './paramSweep';
import { neighbourhoodFloor, stabilityView } from './sweepStability';

/** A sweep whose cells hold these values, each with 20 trades unless `few` names it. */
function sweep(values: (number | null)[][], few: [number, number][] = []): SweepResult {
  const oneRow = values.length === 1;
  const grid = values.map((row, r) => row.map((metric, c): SweepCell => ({
    x: c, y: oneRow ? null : r, metric, trades: few.some(([fr, fc]) => fr === r && fc === c) ? 9 : 20,
  })));
  return { xs: values[0].map((_, c) => c), ys: values.map((_, r) => (oneRow ? null : r)), grid, metric: 'net', xKey: 'fastMA', yKey: oneRow ? null : 'slowMA', best: null, lo: 0, hi: 0 };
}

describe('neighbourhoodFloor', () => {
  it('is the worst of a cell and its neighbours', () => {
    expect(neighbourhoodFloor(sweep([[3, 9, 1, 5]]).grid, 0, 1, 10)).toEqual({ worst: 1 });
    // A cell can be its own worst, and corners count as neighbours.
    expect(neighbourhoodFloor(sweep([[3, -1, 1]]).grid, 0, 1, 10)).toEqual({ worst: -1 });
    expect(neighbourhoodFloor(sweep([[5, 5, 5], [5, 5, 5], [5, 5, -2]]).grid, 1, 1, 10)).toEqual({ worst: -2 });
  });
  it('is unknown at every edge of the swept range', () => {
    const { grid } = sweep([[5, 5, 5], [5, 5, 5], [5, 5, 5]]);
    const known = grid.flatMap((row, r) => row.map((_, c) => 'worst' in neighbourhoodFloor(grid, r, c, 10)));
    expect(known).toEqual([false, false, false, false, true, false, false, false, false]);
    expect(neighbourhoodFloor(sweep([[1, 2, 3]]).grid, 0, 0, 10)).toEqual({ gap: 'edge' });
    expect(neighbourhoodFloor(sweep([[1, 2, 3]]).grid, 0, 2, 10)).toEqual({ gap: 'edge' });
  });
  it('is unknown throughout a two-parameter sweep that tried one value of the second', () => {
    const { grid } = sweep([[1, 2, 3]]);
    const single = grid.map((row) => row.map((cell) => ({ ...cell, y: 20 })));
    expect(neighbourhoodFloor(grid, 0, 1, 10)).toEqual({ worst: 1 });
    expect(neighbourhoodFloor(single, 0, 1, 10)).toEqual({ gap: 'edge' });
  });
  it('is unknown when a combination failed or traded too little', () => {
    expect(neighbourhoodFloor(sweep([[1, 2, null]]).grid, 0, 1, 10)).toEqual({ gap: 'failed' });
    const few = sweep([[1, 2, 3]], [[0, 2]]);
    expect(neighbourhoodFloor(few.grid, 0, 1, 10)).toEqual({ gap: 'trades' });
    expect(neighbourhoodFloor(few.grid, 0, 1, 9)).toEqual({ worst: 1 });
  });
});

describe('stabilityView', () => {
  it('prefers a plateau to a higher peak', () => {
    const view = stabilityView(sweep([[0, 1, 90, 1, 6, 7, 6, 0]]), 10);
    expect(view.best).toEqual({ x: 5, y: null, metric: 6, trades: 20 });
    expect(view.grid[0].map((cell) => cell.metric)).toEqual([null, 0, 1, 1, 1, 6, 0, null]);
    expect([view.lo, view.hi]).toEqual([0, 6]);
  });
  it('breaks a tie by the combination\'s own value', () => {
    expect(stabilityView(sweep([[9, 4, 2, 5, 8, 9]]), 10).best).toMatchObject({ x: 4, metric: 5 });
    expect(stabilityView(sweep([[9, 3, 2, 4, 9]]), 10).best).toMatchObject({ x: 3, metric: 2 });
  });
  it('finds nothing when no neighbourhood is complete', () => {
    for (const values of [[[1, 2]], [[1, 2, 3], [1, 2, 3]], [[1], [2], [3]]]) {
      expect(stabilityView(sweep(values), 10)).toMatchObject({ best: null, lo: 0, hi: 0 });
    }
    expect(stabilityView(sweep([[1, 2, 3]], [[0, 1]]), 10).best).toBeNull();
  });
  it('leaves the original sweep as it was', () => {
    const original = sweep([[1, 2, 3]]);
    const copy = structuredClone(original);
    stabilityView(original, 10);
    expect(original).toEqual(copy);
  });
});

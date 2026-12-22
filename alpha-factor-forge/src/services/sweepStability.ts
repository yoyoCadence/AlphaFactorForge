// FEAT-ROBUSTNESS-001 — looks for a plateau in a sweep instead of a peak. Pure.
//
// The best combination of a sweep is often one lucky cell. A combination is only
// as good here as the worst of itself and the combinations one step away, so a
// peak among losing neighbours scores badly and the middle of a plateau well.

import type { SweepBest, SweepCell, SweepResult } from './paramSweep';

/** Fewer trades than this say little about a combination; the user can change it. */
export const DEFAULT_MIN_TRADES = 10;

/** Why a neighbourhood has no worst value. */
export type NeighbourhoodGap = 'edge' | 'failed' | 'trades';

export const GAP_LABEL: Record<NeighbourhoodGap, string> = {
  edge: '在掃描範圍的邊緣，外側沒有測過',
  failed: '有鄰格無法回測',
  trades: '有鄰格的交易太少',
};

/** The worst value of a cell and its neighbours, or why it is unknown. */
export function neighbourhoodFloor(
  grid: SweepResult['grid'],
  row: number,
  col: number,
  minTrades: number,
): { worst: number } | { gap: NeighbourhoodGap } {
  // A sweep of one parameter has no neighbours above or below. One that varies a
  // second parameter over a single value also has one row, but there it is an edge.
  const rows = grid[row][col].y === null ? [row] : [row - 1, row, row + 1];
  const cells: (SweepCell | undefined)[] = rows.flatMap((r) => [col - 1, col, col + 1].map((c) => grid[r]?.[c]));
  // What lies outside the swept range was never tested. Judging an edge by fewer
  // neighbours would also favour it, because fewer cells can be bad.
  if (cells.includes(undefined)) return { gap: 'edge' };
  let worst = Infinity;
  let gap: NeighbourhoodGap | null = null;
  for (const cell of cells as SweepCell[]) {
    if (cell.metric === null) return { gap: 'failed' };
    if (cell.trades < minTrades) gap = 'trades';
    worst = Math.min(worst, cell.metric);
  }
  return gap ? { gap } : { worst };
}

/** The same sweep seen by its neighbourhoods: every value is the worst nearby,
 *  empty where that is unknown, and `best` is the most stable combination. */
export function stabilityView(result: SweepResult, minTrades: number): SweepResult {
  let best: SweepBest | null = null;
  let bestOwn = -Infinity;
  let lo = Infinity;
  let hi = -Infinity;
  const grid = result.grid.map((cells, row) => cells.map((cell, col): SweepCell => {
    const floor = neighbourhoodFloor(result.grid, row, col, minTrades);
    if ('gap' in floor) return { ...cell, metric: null };
    const { worst } = floor;
    lo = Math.min(lo, worst);
    hi = Math.max(hi, worst);
    // Neighbours often share their worst cell; the better one of them wins.
    if (best === null || worst > best.metric || (worst === best.metric && cell.metric! > bestOwn)) {
      best = { x: cell.x, y: cell.y, metric: worst, trades: cell.trades };
      bestOwn = cell.metric!;
    }
    return { ...cell, metric: worst };
  }));
  return { ...result, grid, best, lo: best ? lo : 0, hi: best ? hi : 0 };
}

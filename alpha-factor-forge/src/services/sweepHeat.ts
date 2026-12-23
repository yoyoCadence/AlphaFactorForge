// FEAT-CHART-AXES-001 — how a sweep metric is shaded on the heatmap. Pure.

import { SWEEP_UNBOUNDED, type SweepCell, type SweepMetricId, type SweepResult } from './paramSweep';

/** Break-even of each metric that has one: a strategy loses money below it. Win
 *  rate has none (it depends on the size of wins), and drawdown is never good. */
const NEUTRAL: Partial<Record<SweepMetricId, number>> = { net: 0, sharpe: 0, calmar: 0, pf: 1 };

/** The value to shade away from in both directions, or null to shade from the
 *  worst cell to the best. */
export function sweepNeutral(metric: SweepMetricId): number | null {
  return NEUTRAL[metric] ?? null;
}

/** The value to shade a cell by. A combo that never traded lost nothing, yet its
 *  profit factor is stored as 0, which would read as the worst loss. */
export function shadedValue(cell: Pick<SweepCell, 'metric' | 'trades'>, neutral: number): number | null {
  return cell.metric !== null && cell.trades === 0 ? neutral : cell.metric;
}

/** The furthest any cell lies from break-even. The stand-in for an infinite
 *  ratio does not count, or one such cell would bleach all the others. */
export function strongestFromNeutral(grid: SweepResult['grid'], neutral: number): number {
  let strongest = 0;
  for (const cell of grid.flat()) {
    const value = shadedValue(cell, neutral);
    if (value !== null && value !== SWEEP_UNBOUNDED) strongest = Math.max(strongest, Math.abs(value - neutral));
  }
  return strongest;
}

// FEAT-RESULT-VIZ-001 — pure data and geometry for the equity chart. No React,
// DOM or canvas, so every number the chart shows is unit tested here.

import type { EquityPoint } from '../core/metrics';
import type { Theme } from '../theme/theme';

/**
 * The skin's text inks, not its accent: in several skins the accent is within a
 * few units of the grey it would be compared with, and in two it is the drawdown
 * red. The test holds every skin to a readable difference.
 */
export function equityColours(t: Theme): { strategy: string; buyHold: string; drawdown: string } {
  return { strategy: t.color.ink, buyHold: t.color.muted, drawdown: t.chart.down };
}

export interface EquityCurve {
  times: number[];
  /** Return since the start of the run, as a fraction (0.12 = +12%). */
  strategy: number[];
  /** Same scale and same bars as `strategy`. */
  buyHold: number[];
  /** Fall from the highest equity so far, as a fraction <= 0. */
  drawdown: number[];
}

/**
 * Both curves start from the same money. Drawdown counts the starting equity as
 * the first peak, exactly as `computeMetrics` does, so its lowest value is the
 * metrics table's 最大回撤.
 */
export function buildEquityCurve(
  equity: readonly EquityPoint[],
  buyHold: readonly EquityPoint[],
  startEquity: number,
): EquityCurve {
  if (!(startEquity > 0)) throw new RangeError('startEquity must be positive');
  if (equity.length !== buyHold.length || equity.some((point, i) => point.time !== buyHold[i].time)) {
    throw new RangeError('buy-and-hold must cover exactly the bars of the run');
  }
  let peak = startEquity;
  return {
    times: equity.map((point) => point.time),
    strategy: equity.map((point) => point.equity / startEquity - 1),
    buyHold: buyHold.map((point) => point.equity / startEquity - 1),
    drawdown: equity.map((point) => {
      peak = Math.max(peak, point.equity);
      return point.equity === peak ? 0 : -(peak - point.equity) / peak;
    }),
  };
}

/**
 * Indexes to draw when there are more bars than pixels: the first and last bar,
 * plus the lowest and highest of each of `buckets` equal groups. A one-bar spike
 * or crash therefore stays visible, which plain every-nth sampling would lose.
 */
export function drawIndexes(values: readonly number[], buckets: number): number[] {
  const n = values.length;
  const groups = Math.max(1, Math.floor(buckets));
  if (n <= groups * 2) return values.map((_, i) => i);
  const picked = new Set([0, n - 1]);
  for (let g = 0; g < groups; g++) {
    const from = Math.floor((g * n) / groups);
    const to = Math.floor(((g + 1) * n) / groups);
    let low = from;
    let high = from;
    for (let i = from + 1; i < to; i++) {
      if (values[i] < values[low]) low = i;
      if (values[i] > values[high]) high = i;
    }
    picked.add(low).add(high);
  }
  return [...picked].sort((a, b) => a - b);
}

/** Round tick values covering [min, max], about `count` of them, always with 0
 *  when the range includes it. */
export function niceTicks(min: number, max: number, count: number): number[] {
  const span = max - min;
  if (!(span > 0) || !Number.isFinite(span)) return [min];
  const raw = span / Math.max(1, count);
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = power * ([1, 2, 5, 10].find((m) => m * power >= raw) ?? 10);
  const ticks: number[] = [];
  // Whole multiples of the step, so repeated addition cannot drift.
  for (let k = Math.ceil(min / step); k * step <= max; k++) ticks.push(k === 0 ? 0 : k * step);
  return ticks;
}

/** Percent text for an axis whose ticks are `step` apart: only the decimals the
 *  step needs, so neighbouring ticks never read the same. */
export function axisPercent(value: number, step: number): string {
  const decimals = step > 0 ? Math.min(6, Math.max(0, -Math.floor(Math.log10(step * 100) + 1e-9))) : 0;
  return `${(value * 100).toFixed(decimals)}%`;
}

/** Signed percent for a readout. */
export function signedPercent(value: number): string {
  const text = (value * 100).toFixed(2);
  if (Number(text) === 0) return '0.00%';
  return `${value > 0 ? '+' : ''}${text}%`;
}

/** `M x,y L x,y …` through the given points. */
export function linePath(indexes: readonly number[], x: (i: number) => number, y: (i: number) => number): string {
  return indexes.map((i, k) => `${k === 0 ? 'M' : 'L'}${x(i).toFixed(2)},${y(i).toFixed(2)}`).join('');
}

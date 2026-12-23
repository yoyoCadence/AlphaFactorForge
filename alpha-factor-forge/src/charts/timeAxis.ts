// FEAT-CHART-AXES-001 — which bars get a time label, and what it says. Pure, UTC.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** Width of one character of the 9px axis face; see `priceGutterWidth`. */
export const AXIS_CHAR_WIDTH = 5.4;

type Unit = 'time' | 'day' | 'month' | 'year';

/** Least pixels one step should span: its longest label plus some air. */
const STEP_WIDTH: Record<Unit, number> = { time: 72, day: 66, month: 52, year: 40 };
/** Least space between two labels, where missing candles pull them together. */
const LABEL_GAP = 6;

/** `key` numbers the periods: a tick goes on the first bar of each new one. */
interface Step {
  ms: number;
  unit: Unit;
  key: (t: number) => number;
}

const fixed = (ms: number, unit: Unit, shift = 0): Step => ({ ms, unit, key: (t) => Math.floor((t + shift) / ms) });
const monthNumber = (t: number): number => {
  const date = new Date(t);
  return date.getUTCFullYear() * 12 + date.getUTCMonth();
};

const STEPS: Step[] = [
  ...[1, 5, 15, 30].map((n) => fixed(n * MINUTE, 'time')),
  ...[1, 2, 3, 4, 6, 8, 12].map((n) => fixed(n * HOUR, 'time')),
  ...[1, 2, 3].map((n) => fixed(n * DAY, 'day')),
  // Weeks start on Monday; 1970-01-01 was a Thursday.
  ...[7, 14].map((n) => fixed(n * DAY, 'day', 3 * DAY)),
  ...[1, 3, 6].map((n): Step => ({ ms: n * 30.4 * DAY, unit: 'month', key: (t) => Math.floor(monthNumber(t) / n) })),
  ...[1, 2, 5, 10].map((n): Step => ({ ms: n * 365 * DAY, unit: 'year', key: (t) => Math.floor(monthNumber(t) / (12 * n)) })),
];

/** The bar interval: the shortest gap between neighbours, so missing candles do
 *  not lengthen it. A single bar counts as daily. */
export function barInterval(times: readonly number[]): number {
  let shortest = Infinity;
  for (let i = 1; i < times.length; i++) {
    const gap = times[i] - times[i - 1];
    if (gap > 0 && gap < shortest) shortest = gap;
  }
  return Number.isFinite(shortest) ? shortest : DAY;
}

export interface TimeTick {
  index: number;
  label: string;
}

/**
 * Labelled bars of the visible window. The step depends on the zoom level only,
 * so panning moves labels with their bars instead of renumbering them. The first
 * label, and any that starts a new day or year, says so; the others are short.
 */
export function timeTicks(
  times: readonly number[],
  window: { start: number; end: number },
  barMs: number,
  plotW: number,
): TimeTick[] {
  const n = window.end - window.start + 1;
  if (n <= 0 || !(plotW > 0)) return [];
  const barW = plotW / n;
  // A 4-hour chart must not step by 6 hours: its labels would be 4 and 8 apart.
  const usable = STEPS.filter((s) => s.unit !== 'time' || s.ms % barMs === 0);
  const step = usable.find((s) => (s.ms / barMs) * barW >= STEP_WIDTH[s.unit]) ?? usable[usable.length - 1];

  const ticks: TimeTick[] = [];
  let free = 0;
  let lastTime: number | null = null;
  for (let i = Math.max(1, window.start); i <= window.end; i++) {
    if (step.key(times[i]) === step.key(times[i - 1])) continue;
    const x = (i - window.start + 0.5) * barW;
    const label = tickLabel(times[i], lastTime, step.unit);
    const half = (label.length * AXIS_CHAR_WIDTH) / 2;
    if (x - half < free || x + half > plotW) continue;
    ticks.push({ index: i, label });
    free = x + half + LABEL_GAP;
    lastTime = times[i];
  }
  return ticks;
}

function tickLabel(t: number, previous: number | null, unit: Unit): string {
  const iso = new Date(t).toISOString();
  const before = previous === null ? '' : new Date(previous).toISOString();
  if (unit === 'year') return iso.slice(0, 4);
  if (unit === 'month') return iso.slice(0, 7);
  if (unit === 'day') return iso.slice(0, 4) === before.slice(0, 4) ? iso.slice(5, 10) : iso.slice(0, 10);
  const time = iso.slice(11, 16);
  return iso.slice(0, 10) === before.slice(0, 10) ? time : `${iso.slice(5, 10)} ${time}`;
}

/** One bar's full time, without a clock time for bars that open at midnight. */
export function barTimeText(t: number, barMs: number): string {
  const iso = new Date(t).toISOString();
  return barMs >= DAY && t % DAY === 0 ? iso.slice(0, 10) : iso.slice(0, 16).replace('T', ' ');
}

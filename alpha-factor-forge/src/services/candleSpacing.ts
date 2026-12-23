// FEAT-DATA-ENTRY-001 — what a dataset's own timestamps say about its interval
// and its holes. Pure.
//
// The interval label drives annualised metrics (CAGR, Sharpe), and nothing used
// to compare it with the data: daily bars labelled 1h were annualised as hours.

const MINUTE = 60_000;

/** The intervals metrics can be annualised for (BARS_PER_YEAR), in milliseconds. */
export const INTERVAL_MS: Readonly<Record<string, number>> = {
  '1m': MINUTE,
  '3m': 3 * MINUTE,
  '5m': 5 * MINUTE,
  '15m': 15 * MINUTE,
  '1h': 60 * MINUTE,
  '4h': 240 * MINUTE,
  '1d': 1440 * MINUTE,
};

export interface CandleSpacing {
  /** The most common distance between neighbouring bars, or null below two bars. */
  stepMs: number | null;
  /** Its name, or null when metrics cannot be annualised for it. */
  interval: string | null;
  /** Places where bars are missing, and how many are missing in all. */
  gaps: number;
  missing: number;
  /** Distances that are not a whole number of steps. */
  uneven: number;
}

/** Inspect timestamps in ascending order. */
export function inspectSpacing(times: readonly number[]): CandleSpacing {
  const counts = new Map<number, number>();
  for (let i = 1; i < times.length; i++) {
    const distance = times[i] - times[i - 1];
    counts.set(distance, (counts.get(distance) ?? 0) + 1);
  }
  let stepMs: number | null = null;
  for (const [distance, count] of counts) {
    const most = stepMs === null ? 0 : counts.get(stepMs)!;
    if (count > most || (count === most && distance < stepMs!)) stepMs = distance;
  }
  const spacing: CandleSpacing = { stepMs, interval: null, gaps: 0, missing: 0, uneven: 0 };
  if (stepMs === null) return spacing;
  spacing.interval = Object.keys(INTERVAL_MS).find((name) => INTERVAL_MS[name] === stepMs) ?? null;
  for (const [distance, count] of counts) {
    if (distance % stepMs !== 0) spacing.uneven += count;
    if (distance > stepMs) {
      spacing.gaps += count;
      spacing.missing += count * (Math.ceil(distance / stepMs) - 1);
    }
  }
  return spacing;
}

/** What a reader of results from these bars should know, most serious first.
 *  Empty when the bars are complete and match the interval they are filed under. */
export function spacingWarnings(spacing: CandleSpacing, label: string): string[] {
  const { stepMs, interval, gaps, missing, uneven } = spacing;
  if (stepMs === null) return [];
  const warnings: string[] = [];
  if (interval !== label) {
    warnings.push(`標示的週期是 ${label}，但 K 線間隔是 ${interval ?? describeStep(stepMs)}：CAGR、Sharpe 等年化指標不可信`);
  }
  if (gaps > 0) warnings.push(`缺 ${missing.toLocaleString('en-US')} 根（${gaps.toLocaleString('en-US')} 處）`);
  if (uneven > 0) warnings.push(`${uneven.toLocaleString('en-US')} 處間隔不是週期的整數倍`);
  return warnings;
}

/** A distance in words, for one that has no interval name. */
export function describeStep(stepMs: number): string {
  for (const [unit, name] of [[1440 * MINUTE, '天'], [60 * MINUTE, '小時'], [MINUTE, '分鐘'], [1000, '秒']] as const) {
    if (stepMs % unit === 0) return `${stepMs / unit} ${name}`;
  }
  return `${stepMs} 毫秒`;
}

/** The interval to import the bars under. Throws when the timestamps contradict
 *  what the data claims, or have a spacing that cannot be annualised. */
export function resolveInterval(spacing: CandleSpacing, claimed: string | null): string {
  if (spacing.stepMs === null) throw new Error('至少需要 2 根 K 線才能判斷週期');
  if (spacing.interval === null) {
    throw new Error(`K 線間隔是 ${describeStep(spacing.stepMs)}，目前只支援 ${Object.keys(INTERVAL_MS).join('、')}`);
  }
  if (claimed !== null && claimed.toLowerCase() !== spacing.interval) {
    throw new Error(`資料標示的週期是 ${claimed}，但 K 線間隔是 ${spacing.interval}，請先確認資料`);
  }
  return spacing.interval;
}

import { describe, expect, it } from 'vitest';
import { BARS_PER_YEAR } from './backtestRunner';
import { describeStep, inspectSpacing, INTERVAL_MS, resolveInterval, spacingWarnings } from './candleSpacing';

const HOUR = 3_600_000;
const T0 = Date.UTC(2024, 0, 1);
const at = (...hours: number[]) => hours.map((hour) => T0 + hour * HOUR);

it('knows exactly the intervals metrics are annualised for', () => {
  expect(Object.keys(INTERVAL_MS)).toEqual(Object.keys(BARS_PER_YEAR));
  for (const [name, ms] of Object.entries(INTERVAL_MS)) expect(ms * BARS_PER_YEAR[name], name).toBe(365 * 24 * HOUR);
});

describe('inspectSpacing', () => {
  it('finds the interval and no holes in complete data', () => {
    expect(inspectSpacing(at(0, 1, 2, 3))).toEqual({ stepMs: HOUR, interval: '1h', gaps: 0, missing: 0, uneven: 0 });
  });
  it('counts the holes and the bars missing from them', () => {
    expect(inspectSpacing(at(0, 1, 2, 5, 6, 8, 9))).toMatchObject({ interval: '1h', gaps: 2, missing: 3, uneven: 0 });
  });
  it('counts distances that do not fit the interval', () => {
    expect(inspectSpacing(at(0, 1, 2, 3.5, 4.5, 4.75))).toMatchObject({ interval: '1h', gaps: 1, missing: 1, uneven: 2 });
  });
  it('prefers the shorter of two equally common distances', () => {
    expect(inspectSpacing(at(0, 4, 5)).interval).toBe('1h');
    expect(inspectSpacing(at(0, 1, 5)).interval).toBe('1h');
  });
  it('has no opinion below two bars', () => {
    expect(inspectSpacing(at(0)).stepMs).toBeNull();
    expect(inspectSpacing([]).stepMs).toBeNull();
  });
});

describe('resolveInterval', () => {
  const daily = inspectSpacing(at(0, 24, 48));
  it('takes the interval from the timestamps', () => {
    expect(resolveInterval(daily, null)).toBe('1d');
    expect(resolveInterval(daily, '1D')).toBe('1d');
  });
  it('refuses a label the timestamps contradict', () => {
    expect(() => resolveInterval(daily, '1h')).toThrow('標示的週期是 1h，但 K 線間隔是 1d');
  });
  it('refuses a spacing that would be annualised as daily bars', () => {
    expect(() => resolveInterval(inspectSpacing(at(0, 0.5, 1)), '30m')).toThrow('K 線間隔是 30 分鐘');
  });
  it('needs two bars', () => {
    expect(() => resolveInterval(inspectSpacing(at(0)), '1h')).toThrow('至少需要 2 根');
  });
});

describe('spacingWarnings', () => {
  it('is silent about complete bars under their own interval', () => {
    expect(spacingWarnings(inspectSpacing(at(0, 1, 2)), '1h')).toEqual([]);
    expect(spacingWarnings(inspectSpacing(at(0)), '1h')).toEqual([]);
  });
  it('puts a wrong interval first, then holes and uneven distances', () => {
    expect(spacingWarnings(inspectSpacing(at(0, 1, 2, 3, 5.5)), '1d')).toEqual([
      '標示的週期是 1d，但 K 線間隔是 1h：CAGR、Sharpe 等年化指標不可信',
      '缺 2 根（1 處）',
      '1 處間隔不是週期的整數倍',
    ]);
  });
  it('covers an interval metrics cannot be annualised for', () => {
    expect(spacingWarnings(inspectSpacing(at(0, 0.5, 1)), '30m')).toEqual([expect.stringContaining('K 線間隔是 30 分鐘')]);
  });
});

it('describes a distance in its largest whole unit', () => {
  expect([7 * 24 * HOUR, 2 * HOUR, HOUR / 2, 15_000, 1].map(describeStep)).toEqual(['7 天', '2 小時', '30 分鐘', '15 秒', '1 毫秒']);
});

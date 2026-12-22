import { describe, expect, it } from 'vitest';
import { barsPerYear, BARS_PER_YEAR } from './backtestRunner';
import { describeDownload, DOWNLOAD_INTERVALS, lastYear, rangeProblem } from './candleDownload';

const HOUR = 3_600_000;
const T0 = Date.UTC(2024, 6, 16);
const complete = { datasetId: 3, bars: 8760, missing: [], refused: [], conflict: false };

describe('the range', () => {
  it('starts as the last year in UTC', () => {
    expect(lastYear(Date.UTC(2026, 11, 22, 23, 59))).toEqual({ from: '2025-12-22', to: '2026-12-22' });
    expect(lastYear(Date.UTC(2024, 1, 29))).toEqual({ from: '2023-03-01', to: '2024-02-29' });
  });

  it.each([
    ['2024-01-01', '2024-01-01', null],
    ['2017-08-18', '2026-12-22', null],
    ['2017-08-17', '2024-01-01', '最早只能從 2017-08-18 開始'],
    ['2024-01-02', '2024-01-01', '開始日期不能晚於結束日期'],
    ['2024-01-01', '2026-12-23', '不能晚於今天'],
    ['', '2024-01-01', '請填寫'],
    ['2024-01-01', '', '請填寫'],
  ])('%s to %s', (from, to, problem) => {
    const found = rangeProblem(from, to, '2026-12-22');
    if (problem === null) expect(found).toBeNull();
    else expect(found).toContain(problem);
  });

  it('offers only intervals that metrics are annualised for', () => {
    for (const interval of DOWNLOAD_INTERVALS) expect(barsPerYear(interval)).toBe(BARS_PER_YEAR[interval]);
  });
});

describe('the answer', () => {
  it('is good only when nothing is missing or refused', () => {
    expect(describeDownload(complete)).toEqual({ kind: 'ok', text: '已下載 8,760 根，沒有缺漏' });
    expect(describeDownload({ ...complete, refused: ['monthly:2024-07'] })).toEqual({
      kind: 'warn', text: '已下載 8,760 根；1 個檔案沒有通過檢查，沒有使用',
    });
  });

  it('names the first missing ranges', () => {
    const at = (i: number, bars: number) => ({ firstMs: T0 + i * HOUR, lastMs: T0 + (i + bars - 1) * HOUR, bars });
    expect(describeDownload({ ...complete, missing: [at(0, 24)] }).text)
      .toBe('已下載 8,760 根；缺 24 根（1 處）：2024-07-16 00:00 → 2024-07-16 23:00');
    expect(describeDownload({ ...complete, missing: [at(0, 1), at(2, 1), at(4, 1), at(6, 2)] })).toEqual({
      kind: 'warn',
      text: '已下載 8,760 根；缺 5 根（4 處）：2024-07-16 00:00、2024-07-16 02:00、2024-07-16 04:00 等',
    });
  });

  it('says why nothing was imported', () => {
    const nothing = { ...complete, datasetId: null, bars: 0 };
    expect(describeDownload(nothing)).toEqual({ kind: 'error', text: '沒有匯入：Binance 沒有這段期間的 K 線' });
    expect(describeDownload({ ...nothing, refused: ['a', 'b'] }).text).toBe('沒有匯入：2 個檔案沒有通過檢查，沒有使用');
    expect(describeDownload({ ...nothing, conflict: true })).toEqual({
      kind: 'error', text: '沒有匯入：Binance 的兩份檔案對同一根 K 線給了不同的數值',
    });
  });
});

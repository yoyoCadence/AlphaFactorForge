import { describe, expect, it } from 'vitest';
import { AXIS_CHAR_WIDTH, barInterval, barTimeText, timeTicks } from './timeAxis';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const START = Date.UTC(2024, 10, 28, 6);

const bars = (count: number, step: number, from = START) => Array.from({ length: count }, (_, i) => from + i * step);
const whole = (times: number[]) => ({ start: 0, end: times.length - 1 });
const labels = (times: number[], plotW: number, window = whole(times)) =>
  timeTicks(times, window, barInterval(times), plotW).map((tick) => tick.label);

describe('timeTicks', () => {
  it('labels hourly bars at round hours, and dates the first label and each new day', () => {
    expect(labels(bars(48, HOUR), 600)).toEqual(['11-28 12:00', '18:00', '11-29 00:00', '06:00', '12:00', '18:00', '11-30 00:00']);
  });

  it('labels daily bars by date, with the year on the first label and on a new year', () => {
    expect(labels(bars(60, DAY, Date.UTC(2024, 11, 2)), 620)).toEqual([
      '2024-12-09', '12-16', '12-23', '12-30', '2025-01-06', '01-13', '01-20', '01-27',
    ]);
  });

  it('labels long ranges by month and by year', () => {
    // February is short, and March must keep its label all the same.
    expect(labels(bars(365, DAY, Date.UTC(2023, 0, 1)), 700)).toEqual(
      Array.from({ length: 11 }, (_, i) => `2023-${String(i + 2).padStart(2, '0')}`),
    );
    expect(labels(bars(3650, DAY, Date.UTC(2015, 0, 1)), 700).slice(0, 3)).toEqual(['2016', '2017', '2018']);
  });

  it('only steps by whole bars, so 4-hour bars never get uneven labels', () => {
    const times = bars(60, 4 * HOUR, Date.UTC(2024, 0, 1));
    const gaps = timeTicks(times, whole(times), 4 * HOUR, 3000).map((tick) => tick.index).map((v, i, all) => (i ? v - all[i - 1] : 0)).slice(1);
    expect(new Set(gaps).size).toBe(1);
  });

  it('keeps the same labelled bars while panning', () => {
    const times = bars(1000, HOUR);
    const at = (start: number) => timeTicks(times, { start, end: start + 119 }, HOUR, 900).map((tick) => tick.index);
    const both = (index: number) => index >= 320 && index < 410;
    expect(at(300).filter(both)).toEqual(at(309).filter(both));
    expect(at(300).filter(both).length).toBeGreaterThan(3);
  });

  it('never overlaps or cuts off a label, at any interval, zoom, width or gap', () => {
    for (const step of [MINUTE, 3 * MINUTE, 5 * MINUTE, 15 * MINUTE, HOUR, 4 * HOUR, 8 * HOUR, DAY, 7 * DAY]) {
      const steady = bars(700, step);
      // Every 50th bar is followed by a hole of 3 to 9 bars.
      const holes = steady.map((t, i) => t + Math.floor(i / 50) * (3 + (Math.floor(i / 50) % 7)) * step);
      for (const times of [steady, holes]) {
        for (const count of [10, 37, 120, 500]) {
          for (const plotW of [260, 640, 1500]) {
            const start = 133;
            const ticks = timeTicks(times, { start, end: start + count - 1 }, barInterval(times), plotW);
            const where = `${step / MINUTE}m ${count} bars ${plotW}px`;
            expect(ticks.length, where).toBeGreaterThan(0);
            let free = 0;
            for (const tick of ticks) {
              const x = ((tick.index - start + 0.5) * plotW) / count;
              const half = (tick.label.length * AXIS_CHAR_WIDTH) / 2;
              expect(x - half, where).toBeGreaterThanOrEqual(free);
              free = x + half;
            }
            expect(free, where).toBeLessThanOrEqual(plotW);
          }
        }
      }
    }
  });

  it('has nothing to label without bars or room', () => {
    expect(timeTicks([], { start: 0, end: -1 }, DAY, 500)).toEqual([]);
    expect(timeTicks(bars(10, DAY), { start: 0, end: 9 }, DAY, 0)).toEqual([]);
  });
});

describe('barInterval', () => {
  it('ignores missing candles', () => {
    expect(barInterval([0, HOUR, 9 * HOUR, 10 * HOUR])).toBe(HOUR);
  });
  it('treats a single bar as daily', () => {
    expect(barInterval([START])).toBe(DAY);
  });
});

describe('barTimeText', () => {
  it('gives the clock time unless daily bars open at midnight', () => {
    expect(barTimeText(START, HOUR)).toBe('2024-11-28 06:00');
    expect(barTimeText(Date.UTC(2024, 0, 2), HOUR)).toBe('2024-01-02 00:00');
    expect(barTimeText(Date.UTC(2024, 0, 2), DAY)).toBe('2024-01-02');
    expect(barTimeText(START, DAY)).toBe('2024-11-28 06:00');
  });
});

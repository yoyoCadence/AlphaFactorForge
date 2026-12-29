import { expect, it } from 'vitest';
import { priceJumpWarnings } from './priceJumpWarnings';

it('names the first step and counts the others', () => {
  const quick = { time: Date.UTC(2023, 6, 21), from: 74.2, to: 0.074200000000001 };
  expect(priceJumpWarnings([])).toEqual([]);
  expect(priceJumpWarnings([quick])).toEqual([expect.stringMatching(/^2023-07-21 00:00 UTC 價格從 74\.2 跳到 0\.0742。這像是分割或換幣/)]);
  expect(priceJumpWarnings([quick, quick])).toEqual([expect.stringContaining('跳到 0.0742，另有 1 處。')]);
});

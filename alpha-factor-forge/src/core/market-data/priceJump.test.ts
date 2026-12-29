import { describe, expect, it } from 'vitest';
import fixture from '../../../fixtures/rs-core/price-jump-v1.json';
import { findPriceJumps, JUMP_FACTOR, LONGEST_PAUSE_MS } from './priceJump';

describe('findPriceJumps', () => {
  it('uses the shared limits', () => {
    expect(fixture.constants).toEqual({ jumpFactor: JUMP_FACTOR, longestPauseMs: LONGEST_PAUSE_MS });
  });

  it.each(fixture.cases)('$name', ({ bars, jumps }) => {
    const candles = (bars as number[][]).map(([t, o, c]) => ({ t, o, c }));
    expect(findPriceJumps(candles)).toEqual(
      jumps.map((i) => ({ time: candles[i].t, from: candles[i - 1].c, to: candles[i].o })),
    );
  });
});

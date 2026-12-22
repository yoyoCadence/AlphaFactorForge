import { describe, expect, it } from 'vitest';
import { defaultStrategy, withMode, type ParamsStrategy } from '../services/strategy';
import { describeChanges } from './SessionLog';

describe('describeChanges', () => {
  const before = defaultStrategy();
  it('reads like the strategy form', () => {
    expect(describeChanges(before, before)).toBe('');
    expect(describeChanges(before, { ...before, fastMA: 12, feePct: 0.1, entrySig: 'macdCrossUp', fillMode: 'nextOpen', direction: 'both' }))
      .toBe('快線 MA 9→12、進場 MA 金叉→MACD 金叉、手續費 % 0.05→0.1、成交價 當根收盤→次根開盤、方向 做多→雙向');
    expect(describeChanges(before, withMode(before, 'blocks'))).toBe('模式 參數→積木');
  });

  it('has a name for every setting', () => {
    const all = withMode(before, 'code');
    for (const key of Object.keys(all) as (keyof ParamsStrategy)[]) {
      const other = { ...all, [key]: typeof all[key] === 'number' ? 1234 : key === 'mode' ? 'params' : key === 'direction' ? 'short' : key === 'fillMode' ? 'nextOpen' : key.endsWith('Sig') ? 'rsiOversold' : null };
      expect(describeChanges(all, other as ParamsStrategy), key).toMatch(/^(?!.*undefined).+/);
    }
  });
});

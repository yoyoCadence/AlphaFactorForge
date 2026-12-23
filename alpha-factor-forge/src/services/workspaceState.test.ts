import { describe, expect, it } from 'vitest';
import { defaultStrategy } from './strategy';
import { defaultWorkspaceState, readWorkspaceState, type WorkspaceState } from './workspaceState';

/** Every part differs from its default. */
const changed: WorkspaceState = {
  datasetId: 7,
  strategy: { ...defaultStrategy(), mode: 'code', codeLogic: 'kleene-nan-v1', entryCode: 'rsi < 30', feePct: 0.0036944444444444438 },
  strategyName: '突破 "A"',
  sourceStrategyId: 3,
  holdout: true,
  holdoutPct: 25,
  overlays: { ma: false, ema: true, bb: true, rsi: false, vol: false, trades: false, volUpDown: true },
  metricsOpen: true,
  tradesOpen: true,
  stressOpen: true,
  sweepOpen: true,
  discoveryOpen: true,
  campaignOpen: true,
  resultsOpen: true,
  historyOpen: true,
};
const readWith = (part: Record<string, unknown>) => readWorkspaceState(JSON.stringify({ ...changed, ...part }));

describe('readWorkspaceState', () => {
  it('returns every part as it was saved', () => {
    const defaults = defaultWorkspaceState();
    for (const key of Object.keys(defaults) as (keyof WorkspaceState)[]) expect(changed[key], key).not.toEqual(defaults[key]);
    expect(readWorkspaceState(JSON.stringify(changed))).toEqual(changed);
  });

  it('starts with the defaults when nothing usable is stored', () => {
    for (const text of [null, '', '{', 'null', '3', '"text"', '[]', '{}']) expect(readWorkspaceState(text), String(text)).toEqual(defaultWorkspaceState());
  });

  it('fills a new draft at the next open and leaves a stored draft as it was', () => {
    expect(defaultWorkspaceState().strategy).toEqual({ ...defaultStrategy(), fillMode: 'nextOpen' });
    expect(readWith({ strategy: defaultStrategy() }).strategy.fillMode).toBe('close');
  });

  it('drops only the part that is damaged', () => {
    const defaults = defaultWorkspaceState();
    expect(readWith({ holdout: 'yes' })).toEqual({ ...changed, holdout: defaults.holdout });
    expect(readWith({ holdoutPct: null })).toEqual({ ...changed, holdoutPct: defaults.holdoutPct });
    expect(readWith({ overlays: { ma: false, rsi: 1 } })).toEqual({ ...changed, overlays: { ...defaults.overlays, ma: false } });
    expect(readWith({ overlays: null })).toEqual({ ...changed, overlays: defaults.overlays });
    for (const datasetId of [0, -1, 1.5, '7', 1e300]) expect(readWith({ datasetId }).datasetId).toBeNull();
    expect(readWith({ strategyName: 5 })).toEqual({ ...changed, strategyName: '' });
    expect(readWith({ added: 'by a later version' })).toEqual(changed);
  });

  it('keeps the holdout inside the range that the form allows', () => {
    expect(readWith({ holdoutPct: 0 }).holdoutPct).toBe(5);
    expect(readWith({ holdoutPct: 100 }).holdoutPct).toBe(90);
  });

  it('drops the name and the source together with an unusable draft', () => {
    const { strategy, strategyName, sourceStrategyId } = defaultWorkspaceState();
    for (const broken of [undefined, null, {}, { ...changed.strategy, slowMA: null }, { ...changed.strategy, mode: 'params' }]) {
      expect(readWith({ strategy: broken })).toEqual({ ...changed, strategy, strategyName, sourceStrategyId });
    }
  });
});

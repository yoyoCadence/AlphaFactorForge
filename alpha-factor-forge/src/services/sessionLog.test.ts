import { describe, expect, it } from 'vitest';
import type { BacktestResult } from '../core/backtest';
import { createRunArtifact, datasetCandleKey, describeRunContext } from './runArtifact';
import { changedSettings, sessionRun, strategiesTried, togglePick, type SessionRun } from './sessionLog';
import { defaultStrategy, withMode } from './strategy';
import type { StrategyDef } from '../tauri-client/commands';

const DATASET = { id: 7, hash: 'h7', symbol: 'BTCUSDT', interval: '1h', startTime: 0, endTime: 600, barCount: 600 };
const SOURCE = { id: 4, name: 'saved' } as StrategyDef;
const result = (netReturn: number) => ({ trades: [], equity: [], metrics: { netReturn } } as unknown as BacktestResult);

function run(holdout: boolean) {
  return createRunArtifact({
    context: describeRunContext({ dataset: DATASET, strategy: defaultStrategy(), holdout, holdoutPct: 30 }),
    strategyHash: 'strategy-v2:aa',
    sourceStrategy: holdout ? SOURCE : null,
    result: result(0.5),
    holdoutResult: holdout ? { inSample: result(0.4), outSample: result(-0.1) } : null,
    baseline: { startEquity: 1, buyHold: [] },
    priceJumps: [],
  });
}

describe('sessionRun', () => {
  it('keeps the inputs and the numbers of a finished run, but not its trades or curve', () => {
    const done = run(true);
    const entry = sessionRun(done, { no: 3, finishedAt: 99, strategyName: 'mine' });
    expect(entry).toEqual({
      no: 3,
      finishedAt: 99,
      strategyName: 'mine',
      datasetKey: datasetCandleKey(7, 'h7'),
      datasetName: 'BTCUSDT · 1h · 600 根',
      strategyHash: 'strategy-v2:aa',
      strategy: defaultStrategy(),
      sourceStrategy: SOURCE,
      full: { netReturn: 0.5 },
      outSample: { netReturn: -0.1 },
    });
    expect(sessionRun(run(false), { no: 1, finishedAt: 0, strategyName: '' }).outSample).toBeNull();
  });
});

describe('strategiesTried', () => {
  it('counts different strategies on one dataset, not runs', () => {
    const tried = (datasetKey: string, strategyHash: string) => ({ datasetKey, strategyHash } as SessionRun);
    const runs = [tried('a', '1'), tried('a', '2'), tried('b', '3'), tried('a', '1')];
    expect(strategiesTried(runs, 'a')).toBe(2);
    expect(strategiesTried(runs, 'b')).toBe(1);
    expect(strategiesTried(runs, 'c')).toBe(0);
  });
});

describe('changedSettings', () => {
  it('names what differs, also inside a rule list and for a setting only one of them has', () => {
    const before = defaultStrategy();
    expect(changedSettings(before, defaultStrategy())).toEqual([]);
    expect(changedSettings(before, { ...before, slowMA: 50, fastMA: 12 })).toEqual(['fastMA', 'slowMA']);
    const rules = structuredClone(before);
    rules.entryRules[0].r = '70';
    expect(changedSettings(before, rules)).toEqual(['entryRules']);
    const code = withMode(before, 'code');
    expect(changedSettings(before, code)).toEqual(['mode', 'codeLogic']);
    expect(changedSettings(code, before)).toEqual(['mode', 'codeLogic']);
  });
});

describe('togglePick', () => {
  it('holds two at most and drops the older one', () => {
    expect(togglePick([], 1)).toEqual([1]);
    expect(togglePick([1], 4)).toEqual([1, 4]);
    expect(togglePick([1, 4], 2)).toEqual([4, 2]);
    expect(togglePick([4, 2], 4)).toEqual([2]);
  });
});

import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SnapshotView } from './ResultsExplorer';
import { composeValidationBundle, SEED_CANDLE_SEED } from '../tauri-client/mockHistorySeed';
import { toCoreCandles } from '../services/candleAdapter';
import { parseValidationRecordJson } from '../services/resultsExplorer';
import { makeSampleCandles } from '../services/sampleData';
import { defaultStrategy, type ParamsStrategy } from '../services/strategy';

const show = (strat: ParamsStrategy, change: (json: string) => string = (json) => json): string => {
  const { record } = composeValidationBundle({
    strat,
    candles: toCoreCandles(makeSampleCandles({ seed: SEED_CANDLE_SEED })),
    interval: '1h',
    strategyId: 1,
    strategyHash: `strategy-v2:${'a'.repeat(64)}`,
    datasetId: 1,
    datasetHash: `dataset-content-v2:${'b'.repeat(64)}`,
  });
  const json = change(record.record_json);
  const parsed = parseValidationRecordJson({ record_version: JSON.parse(json).version, record_json: json });
  if (parsed.kind !== 'readable') throw new Error(parsed.kind);
  expect(parsed.missing).toEqual([]);
  return renderToStaticMarkup(<SnapshotView parsed={parsed} cell={{}} />);
};

const NO_TRADES = '候選沒有交易，因此沒有 Random Entry 比較';
const OLD_GATE = '做空、雙向或小部位策略的 Random Entry 結果不可靠';

describe('a saved assessment', () => {
  it('says why a candidate without trades has no random benchmark', () => {
    // RSI is never below 0.
    const html = show({ ...defaultStrategy(), entrySig: 'rsiOversold', rsiBuy: 0 });
    expect(html).toContain(NO_TRADES);
    expect(html).not.toContain('候選百分位');
    expect(html).toContain('未通過 Gate，依契約沒有 Score');
    expect(html).not.toContain(OLD_GATE);
  });

  it('warns about the random benchmark of gate-v1 only', () => {
    const current = show(defaultStrategy());
    expect(current).toContain('候選百分位');
    expect(current).not.toContain(NO_TRADES);
    expect(current).not.toContain(OLD_GATE);
    const old = show(defaultStrategy(), (json) => json
      .replace('validation-record-v3', 'validation-record-v2')
      .replace(/gate-v2/g, 'gate-v1')
      .replace('bench-record-v2', 'bench-record-v1'));
    expect(old).toContain(OLD_GATE);
  });
});

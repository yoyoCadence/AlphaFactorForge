// P01 Results Explorer — pure presentation rules over persisted rows.
//
// The record parser is exercised against records produced by the REAL
// composer chain (through the dev mock's seed), not against a hand-typed
// shape, so a change to `validation-record-v2` that the explorer cannot read
// fails here first.

import { describe, expect, it } from 'vitest';
import type { BacktestSummary, Dataset, ValidationRecordRow } from '../tauri-client/commands';
import { makeMockClient } from '../tauri-client/mockClient';
import { seedHistory, SEED_LENIENT_GATE, SEED_STRATEGIES } from '../tauri-client/mockHistorySeed';
import { DEFAULT_GATE_CONFIG } from './gate';
import { JUDGE_V2 } from './judgeVersions';
import { SCORE_FORMULA_VERSION } from './score';
import {
  describeDataset,
  describeStrategy,
  filterRecords,
  fmtPct,
  fmtGateValue,
  fmtStamp,
  exitReasonText,
  fmtTime,
  hideTestSegments,
  latestSummariesFor,
  parseValidationRecordJson,
  rankValidationRecords,
  sameSummaryRow,
  shortHash,
  summaryCells,
  summaryAnnualizationSample,
  SUMMARY_COLUMNS,
} from './resultsExplorer';

const row = (over: Partial<ValidationRecordRow>): ValidationRecordRow => ({
  id: 1,
  strategy_id: 1,
  dataset_id: 1,
  record_version: 'validation-record-v2',
  gate_passed: false,
  score: null,
  record_json: '{}',
  created_at: '2026-01-01T00:00:00Z',
  ...over,
});

describe('saved summary annualization evidence', () => {
  const dataset: Dataset = { id: 7, exchange: 'test', symbol: 'TEST', interval: '1d', start_time: 0, end_time: 728 * 86_400_000, candle_count: 365, source: 'test', dataset_hash: 'test' };
  const full: BacktestSummary = { strategy_id: 1, dataset_id: 7, segment: 'full', start_time: dataset.start_time, end_time: dataset.end_time };

  it('uses the complete bound dataset count even when its timestamps have gaps', () => {
    expect(summaryAnnualizationSample(full, dataset)).toEqual({ totalBars: 365, barsPerYear: 365 });
  });

  it('refuses to infer a count for an unbound or partial full summary', () => {
    expect(summaryAnnualizationSample(full, undefined)).toBeNull();
    expect(summaryAnnualizationSample(full, { ...dataset, id: 8 })).toBeNull();
    expect(summaryAnnualizationSample({ ...full, start_time: 1 }, dataset)).toBeNull();
  });

  it('uses only the validation summary own persisted benchmark range', () => {
    const benchmark_result_json = JSON.stringify({ version: 'bench-record-v1', interval: '1h', validationRange: { from: 420, to: 599 } });
    expect(summaryAnnualizationSample({ ...full, segment: 'validation', benchmark_result_json }, dataset)).toEqual({ totalBars: 180, barsPerYear: 8760 });
    expect(summaryAnnualizationSample({ ...full, segment: 'train' }, dataset)).toBeNull();
  });

  it('leaves the basis of an interval that is no longer accepted unknown', () => {
    const benchmark_result_json = JSON.stringify({ version: 'bench-record-v1', interval: '2h', validationRange: { from: 420, to: 599 } });
    expect(summaryAnnualizationSample(full, { ...dataset, interval: '2h' })).toBeNull();
    expect(summaryAnnualizationSample({ ...full, segment: 'validation', benchmark_result_json }, dataset)).toBeNull();
  });

  it('does not invent evidence for unreadable, legacy or invalid ranges', () => {
    for (const benchmark_result_json of ['not-json', '{}', JSON.stringify({ version: 'future', interval: '1h', validationRange: { from: 0, to: 10 } }), JSON.stringify({ version: 'bench-record-v1', interval: '1h', validationRange: { from: 2, to: 1 } }), JSON.stringify({ version: 'bench-record-v1', interval: '1h', validationRange: { from: 0.5, to: 10 } })]) {
      expect(summaryAnnualizationSample({ ...full, segment: 'validation', benchmark_result_json }, dataset)).toBeNull();
    }
  });
});

describe('rankValidationRecords', () => {
  it('puts gate-passed rows first by score, then failed rows newest first', () => {
    const rows = [
      row({ id: 1, gate_passed: false, created_at: '2026-01-01T00:00:00Z' }),
      row({ id: 2, gate_passed: true, score: 0.4 }),
      row({ id: 3, gate_passed: false, created_at: '2026-01-03T00:00:00Z' }),
      row({ id: 4, gate_passed: true, score: 0.9 }),
      row({ id: 5, gate_passed: true, score: 0.4, created_at: '2026-01-02T00:00:00Z' }),
    ];
    expect(rankValidationRecords(rows).map((r) => r.id)).toEqual([4, 5, 2, 3, 1]);
  });

  it('is stable for identical rows and does not mutate its input', () => {
    const rows = [row({ id: 1 }), row({ id: 2 })];
    const ranked = rankValidationRecords(rows);
    expect(ranked.map((r) => r.id)).toEqual([2, 1]);
    expect(rows.map((r) => r.id)).toEqual([1, 2]);
  });
});

describe('filters and visibility', () => {
  it('filters by strategy, dataset, and gate', () => {
    const rows = [
      row({ id: 1, strategy_id: 1, dataset_id: 1, gate_passed: true, score: 0.1 }),
      row({ id: 2, strategy_id: 2, dataset_id: 1 }),
      row({ id: 3, strategy_id: 1, dataset_id: 2 }),
    ];
    expect(filterRecords(rows, { strategyId: 1, datasetId: null, gatePassedOnly: false }).map((r) => r.id)).toEqual([1, 3]);
    expect(filterRecords(rows, { strategyId: null, datasetId: 1, gatePassedOnly: true }).map((r) => r.id)).toEqual([1]);
  });

  it('hides test-segment summaries whatever wrote them', () => {
    const base: BacktestSummary = { strategy_id: 1, dataset_id: 1, segment: 'full', start_time: 1, end_time: 2 };
    const visible = hideTestSegments([
      base,
      { ...base, segment: 'test' },
      { ...base, segment: 'validation' },
      { ...base, segment: 'train' },
    ]);
    expect(visible.map((s) => s.segment)).toEqual(['full', 'validation', 'train']);
    expect(latestSummariesFor([base, { ...base, segment: 'test' }], 1, 1)).toEqual({ full: base });
  });
});

describe('formatting', () => {
  it('shows persisted nulls as dashes instead of inventing numbers', () => {
    const cells = summaryCells({
      strategy_id: 1,
      dataset_id: 1,
      segment: 'full',
      start_time: 0,
      end_time: 1,
      net_return: 0.1234,
      sortino: null,
      trade_count: 3,
    });
    const byLabel = Object.fromEntries(cells.map((c) => [c.label, c.value]));
    expect(byLabel['淨報酬']).toBe('12.34%');
    expect(byLabel['Sortino']).toBe('—');
    expect(byLabel['CAGR']).toBe('—');
    expect(byLabel['交易數']).toBe('3');
    expect(fmtPct(Number.NaN)).toBe('—');
    expect(fmtTime(Date.UTC(2024, 0, 2, 3, 4))).toBe('2024-01-02 03:04');
    // A row from before the reason was kept, and one this version does not know.
    expect(['stop-loss', 'eod', null, 'liquidation', 'toString'].map(exitReasonText)).toEqual(['停損', '區段結束', '—', 'liquidation', 'toString']);
    expect(shortHash('strategy-v2:0123456789abcdef0123456789abcdef')).toBe('01234567…cdef');
    expect(shortHash(null)).toBe('—');
  });

  it('labels missing parents honestly', () => {
    expect(describeStrategy([], 7)).toBe('策略 #7（已不存在）');
    expect(describeDataset([], 7)).toBe('資料集 #7（已不存在）');
  });
});

describe('parseValidationRecordJson', () => {
  it('reports legacy versions and unreadable JSON without guessing', () => {
    expect(parseValidationRecordJson({ record_version: 'validation-record-v1', record_json: '{}' }))
      .toEqual({ kind: 'legacy', version: 'validation-record-v1' });
    expect(parseValidationRecordJson({ record_version: 'validation-record-v2', record_json: '{not json' }).kind)
      .toBe('unreadable');
    expect(parseValidationRecordJson({ record_version: 'validation-record-v2', record_json: '[]' }).kind)
      .toBe('unreadable');
    const mismatch = parseValidationRecordJson({
      record_version: 'validation-record-v2',
      record_json: JSON.stringify({ version: 'validation-record-v1' }),
    });
    expect(mismatch.kind).toBe('unreadable');
  });

  it('lists every absent section of an otherwise-versioned snapshot', () => {
    const parsed = parseValidationRecordJson({
      record_version: 'validation-record-v2',
      record_json: JSON.stringify({ version: 'validation-record-v2', gate: { pass: true, criteria: [] } }),
    });
    expect(parsed.kind).toBe('readable');
    if (parsed.kind !== 'readable') throw new Error('unreachable');
    expect(parsed.missing.slice().sort()).toEqual([
      'benchmark', 'contracts', 'datasetHash', 'embargo', 'randomEntry', 'score', 'splitPlan', 'strategyHash', 'testedCombinations',
    ]);
  });

  it('says that random evidence is missing, except for a v3 candidate without trades', () => {
    const missing = (version: string, tradeCount: number, randomEntry?: null) => {
      const parsed = parseValidationRecordJson({
        record_version: version,
        record_json: JSON.stringify({ version, validationMetrics: { values: { tradeCount } }, benchmark: { benchmarks: [], ...(randomEntry === null ? { randomEntry } : {}) } }),
      });
      return parsed.kind === 'readable' && parsed.missing.includes('randomEntry');
    };
    expect(missing('validation-record-v3', 0, null)).toBe(false);
    expect(missing('validation-record-v3', 3, null)).toBe(true);
    expect(missing('validation-record-v3', 0)).toBe(true);
    expect(missing('validation-record-v2', 0, null)).toBe(true);
  });

  it('reads a real composer-built passing and failing record', async () => {
    const { db } = makeMockClient();
    const report = await seedHistory(db);
    const records = await db.listValidationRecords();
    expect(records).toHaveLength(SEED_STRATEGIES.length);

    const ranked = rankValidationRecords(records);
    // Row order is evidence from the rows themselves: the passing MA 3/8
    // assessment leads, the failed default assessment follows.
    expect(ranked[0].gate_passed).toBe(true);
    expect(ranked[0].strategy_id).toBe(report.strategyIds[1]);
    expect(ranked[1].gate_passed).toBe(false);
    expect(ranked[1].strategy_id).toBe(report.strategyIds[0]);

    const passed = parseValidationRecordJson(ranked[0]);
    if (passed.kind !== 'readable') throw new Error(`expected a readable record, got ${passed.kind}`);
    expect(passed.missing).toEqual([]);
    expect(passed.contracts.gate).toBe(JUDGE_V2.gate);
    expect(passed.contracts.randomEntry).toBe(JUDGE_V2.randomEntry);
    expect(passed.contracts.score).toBe(SCORE_FORMULA_VERSION);
    expect(passed.gate?.pass).toBe(true);
    expect(passed.gate?.criteria).toHaveLength(8);
    expect(passed.gate?.criteria.every((c) => c.pass)).toBe(true);
    // The lenient thresholds are in the snapshot, not hidden.
    const minTrades = passed.gate?.criteria.find((c) => c.id === 'minTrades');
    expect(minTrades?.threshold).toBe(SEED_LENIENT_GATE.minTrades);
    expect(passed.score?.score).toBe(ranked[0].score);
    expect(passed.score?.components.length).toBeGreaterThan(0);
    expect(passed.benchmarks.map((b) => b.id)).toEqual(['buyHold', 'smaCross', 'rsiReversion', 'bollingerReversion']);
    expect(passed.randomEntry?.runs).toBe(50);
    expect(passed.testedCombinations).toBe(1);
    expect(passed.split?.train).toBeTruthy();
    expect(passed.split?.validation).toBeTruthy();
    expect(passed.strategyHash?.startsWith('strategy-v2:')).toBe(true);
    expect(passed.datasetHash?.startsWith('dataset-content-v2:')).toBe(true);
    expect(passed.validationNetReturn).not.toBeNull();

    const failed = parseValidationRecordJson(ranked[1]);
    if (failed.kind !== 'readable') throw new Error(`expected a readable record, got ${failed.kind}`);
    expect(failed.missing).toEqual([]);
    expect(failed.contracts.score).toBeNull();
    expect(failed.gate?.pass).toBe(false);
    expect(failed.gate?.criteria.some((c) => !c.pass)).toBe(true);
    expect(failed.gate?.criteria.find((c) => c.id === 'minTrades')?.threshold).toBe(DEFAULT_GATE_CONFIG.minTrades);
    expect(failed.score).toBeNull();

    // The latest-view join: Train + Validation rows per strategy, the manual
    // `full` row only for the first, and the test row nowhere.
    const summaries = await db.getBacktestResults();
    const first = latestSummariesFor(summaries, report.strategyIds[0], report.datasetId);
    expect(Object.keys(first).sort()).toEqual(['full', 'train', 'validation']);
    expect(first.full?.id).toBe(report.fullSummaryId);
    const second = latestSummariesFor(summaries, report.strategyIds[1], report.datasetId);
    expect(Object.keys(second).sort()).toEqual(['train', 'validation']);
    expect(summaries.some((s) => s.id === report.hiddenTestSummaryId)).toBe(true);
    expect(hideTestSegments(summaries).some((s) => s.id === report.hiddenTestSummaryId)).toBe(false);

    // The detail read returns the pair the store holds: the summary equals the
    // listed row column for column, and the trades are oldest-entry first.
    const detail = await db.getBacktestResultDetail(second.validation!.id!);
    expect(detail).not.toBeNull();
    expect(sameSummaryRow(second.validation!, detail!.summary)).toBe(true);
    expect(detail!.trades).toHaveLength(second.validation!.trade_count!);
    expect(detail!.trades.every((t, i) => i === 0 || t.entry_time >= detail!.trades[i - 1].entry_time)).toBe(true);
    expect((await db.getBacktestResultDetail(report.hiddenTestSummaryId))!.trades).toEqual([]);
    expect(await db.getBacktestResultDetail(99_999)).toBeNull();

    // Review R1: a re-save under the same key keeps the id AND created_at but
    // changes the row, and that is what the reader must notice — not the
    // trade count, which stays the same here.
    const displayed = first.full!;
    const gen2 = (await db.getBacktestResultDetail(displayed.id!))!.trades.map((t) => ({ ...t, pnl: t.pnl + 1 }));
    await db.saveBacktestResult({ ...displayed, net_return: (displayed.net_return ?? 0) + 0.5 }, gen2);
    const after = (await db.getBacktestResultDetail(displayed.id!))!;
    expect(after.summary.id).toBe(displayed.id);
    expect(after.summary.created_at).toBe(displayed.created_at);
    expect(after.summary.trade_count).toBe(displayed.trade_count);
    expect(sameSummaryRow(displayed, after.summary)).toBe(false);
  });
});

describe('sameSummaryRow', () => {
  const base: BacktestSummary = {
    id: 3, strategy_id: 1, dataset_id: 1, segment: 'full', start_time: 1, end_time: 9,
    net_return: 0.1, trade_count: 4, created_at: '2026-01-01T00:00:00Z',
  };

  it('covers every persisted column exactly once', () => {
    expect(new Set(SUMMARY_COLUMNS).size).toBe(SUMMARY_COLUMNS.length);
    expect(SUMMARY_COLUMNS).toHaveLength(27);
  });

  it('treats absent and null as the same, and any changed column as different', () => {
    expect(sameSummaryRow(base, { ...base })).toBe(true);
    expect(sameSummaryRow(base, { ...base, sortino: null, gate_passed: null })).toBe(true);
    for (const column of SUMMARY_COLUMNS) {
      const changed: BacktestSummary = { ...base, [column]: column === 'segment' ? 'train' : column === 'created_at' ? 'x' : 42 };
      expect(sameSummaryRow(base, changed)).toBe(false);
    }
    // Same count, different content — the case a count check misses.
    expect(sameSummaryRow(base, { ...base, net_return: 0.6 })).toBe(false);
    expect(sameSummaryRow({ ...base, net_return: Number.NaN }, { ...base, net_return: Number.NaN })).toBe(true);
    expect(sameSummaryRow({ ...base, net_return: 0 }, { ...base, net_return: -0 })).toBe(false);
  });
});

// METRIC-DISPLAY-001
describe('fmtStamp', () => {
  it('reads SQLite and ISO timestamps the same way', () => {
    expect(fmtStamp('2026-10-13 13:19:40')).toBe('2026-10-13 13:19');
    expect(fmtStamp('2026-10-13T13:19:40.830Z')).toBe('2026-10-13 13:19');
  });

  it('shows a dash for a missing stamp and leaves an unexpected text as stored', () => {
    expect(fmtStamp(null)).toBe('—');
    expect(fmtStamp(undefined)).toBe('—');
    expect(fmtStamp('')).toBe('—');
    expect(fmtStamp('yesterday')).toBe('yesterday');
  });
});

describe('fmtGateValue', () => {
  it('formats each criterion in its own unit', () => {
    expect(fmtGateValue('minTrades', 9, 'gate-v1')).toBe('9');
    expect(fmtGateValue('minTrades', 9, 'gate-v2')).toBe('9');
    expect(fmtGateValue('maxDrawdown', 0.027, 'gate-v2')).toBe('2.70%');
    expect(fmtGateValue('benchmarkWins', 4, 'gate-v1')).toBe('4');
    expect(fmtGateValue('avgTradeReturn', 0.0054, 'gate-v1')).toBe('0.54%');
    expect(fmtGateValue('rollingConsistency', 0.6092, 'gate-v1')).toBe('60.92%');
    expect(fmtGateValue('maxDrawdown', 0.027, 'gate-v1')).toBe('2.70%');
    expect(fmtGateValue('monthlyConcentration', 1, 'gate-v1')).toBe('100.00%');
    expect(fmtGateValue('tradeConcentration', 0.3066, 'gate-v1')).toBe('30.66%');
    expect(fmtGateValue('randomEntryPercentile', 95, 'gate-v1')).toBe('95.0');
  });

  it('keeps the raw reading for anything it cannot type', () => {
    expect(fmtGateValue('minTrades', 9, 'gate-v3')).toBe('9.0000');
    expect(fmtGateValue('minTrades', 9, null)).toBe('9.0000');
    expect(fmtGateValue('someNewCriterion', 0.5, 'gate-v1')).toBe('0.5000');
    expect(fmtGateValue('constructor', 0.5, 'gate-v1')).toBe('0.5000');
  });

  it('does not round a fractional count to an integer', () => {
    expect(fmtGateValue('minTrades', 9.5, 'gate-v1')).toBe('9.50');
  });

  it('shows a dash for a missing or non-finite value', () => {
    expect(fmtGateValue('maxDrawdown', null, 'gate-v1')).toBe('—');
    expect(fmtGateValue('maxDrawdown', undefined, 'gate-v1')).toBe('—');
    expect(fmtGateValue('maxDrawdown', Number.NaN, 'gate-v1')).toBe('—');
    expect(fmtGateValue('maxDrawdown', Number.POSITIVE_INFINITY, 'gate-v1')).toBe('—');
  });
});

import { describe, expect, it } from 'vitest';
import { describeDatasetUses } from './datasetText';

describe('describeDatasetUses', () => {
  it('names each table and falls back to its own name', () => {
    expect(describeDatasetUses([
      { table: 'backtest_summary', rows: 2 },
      { table: 'validation_records', rows: 1 },
      { table: 'later_feature', rows: 3 },
    ])).toBe('回測摘要 2 筆、驗證紀錄 1 筆、later_feature 3 筆');
  });
});

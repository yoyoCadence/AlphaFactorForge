// How the page names a dataset, and what keeps it from being deleted.
import type { Dataset, DatasetUse } from '../tauri-client/commands';

export const datasetName = (dataset: Dataset): string =>
  `${dataset.symbol} · ${dataset.interval} · ${dataset.candle_count} 根`;

/** The tables that can refer to a dataset. The Rust test in
 *  `src-tauri/src/db/dataset_delete.rs` lists the same ones. */
const TABLE_LABEL: Record<string, string> = {
  backtest_summary: '回測摘要',
  discovery_jobs: '策略探索的工作',
  discovery_runs: '策略探索',
  market_quality_events: '市場品質事件',
  market_snapshots: '市場快照',
  research_attempts: '研究嘗試',
  validation_records: '驗證紀錄',
};

/** For example 「回測摘要 2 筆、驗證紀錄 1 筆」. */
export function describeDatasetUses(uses: readonly DatasetUse[]): string {
  return uses.map(({ table, rows }) => `${TABLE_LABEL[table] ?? table} ${rows} 筆`).join('、');
}

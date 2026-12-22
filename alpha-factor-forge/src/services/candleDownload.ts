// PARITY-002 — what the download form offers, and how it words the answer.
import type { DownloadResult } from '../tauri-client/commands';
import { fmtTime } from './resultsExplorer';

export const DOWNLOAD_PAIRS = ['BTCUSDT', 'ETHUSDT'] as const;
export const DOWNLOAD_INTERVALS = ['15m', '1h', '4h', '1d'] as const;

/** Both pairs started on 2017-08-17 at 04:00 UTC
 *  (docs/crypto-listing-registration-v1.md), so this is their first whole day. */
export const FIRST_DAY = '2017-08-18';

/** `2024-07-15`, in UTC. */
export const utcDay = (ms: number): string => new Date(ms).toISOString().slice(0, 10);

/** The last year, today included. */
export function lastYear(nowMs: number): { from: string; to: string } {
  const from = new Date(nowMs);
  from.setUTCFullYear(from.getUTCFullYear() - 1);
  return { from: utcDay(from.getTime()), to: utcDay(nowMs) };
}

/** Why this range cannot be downloaded, or null. An emptied date field is ''. */
export function rangeProblem(from: string, to: string, today: string): string | null {
  if (from === '' || to === '') return '請填寫開始與結束日期';
  if (from < FIRST_DAY) return `最早只能從 ${FIRST_DAY} 開始，之前沒有這些商品的資料`;
  if (to > today) return `結束日期不能晚於今天（UTC ${today}）`;
  if (from > to) return '開始日期不能晚於結束日期';
  return null;
}

const count = (value: number) => value.toLocaleString('en-US');
const RANGES_NAMED = 3;

export function describeDownload(result: DownloadResult): { kind: 'ok' | 'warn' | 'error'; text: string } {
  const { datasetId, bars, missing, refused, conflict } = result;
  if (conflict) return { kind: 'error', text: '沒有匯入：Binance 的兩份檔案對同一根 K 線給了不同的數值' };
  const unused = refused.length > 0 ? `${count(refused.length)} 個檔案沒有通過檢查，沒有使用` : null;
  if (datasetId === null) return { kind: 'error', text: `沒有匯入：${unused ?? 'Binance 沒有這段期間的 K 線'}` };
  if (missing.length === 0 && unused === null) return { kind: 'ok', text: `已下載 ${count(bars)} 根，沒有缺漏` };
  const lost = missing.reduce((sum, range) => sum + range.bars, 0);
  const named = missing.slice(0, RANGES_NAMED).map(({ firstMs, lastMs }) => (
    firstMs === lastMs ? fmtTime(firstMs) : `${fmtTime(firstMs)} → ${fmtTime(lastMs)}`
  )).join('、');
  const gaps = missing.length > 0
    ? `缺 ${count(lost)} 根（${count(missing.length)} 處）：${named}${missing.length > RANGES_NAMED ? ' 等' : ''}`
    : null;
  return { kind: 'warn', text: [`已下載 ${count(bars)} 根`, gaps, unused].filter((part) => part !== null).join('；') };
}

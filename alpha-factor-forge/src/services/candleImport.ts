// FEAT-DATA-ENTRY-001 — turns pasted text or a file into candles. Pure, no IO.
//
// Every format becomes one table first (columns and rows), so guessing which
// column is which, letting the user correct it, and reporting a bad row work the
// same for JSON objects, exchange arrays and CSV. Nothing is repaired: a row that
// cannot be read fails the whole import and is named.

import { inspectMarketDataCandle, type MarketDataRule } from '../core/market-data/quality';
import type { Candle } from '../tauri-client/commands';

export const IMPORT_FIELDS = ['time', 'open', 'high', 'low', 'close', 'volume'] as const;
export type ImportField = (typeof IMPORT_FIELDS)[number];
/** Which column holds each field. */
export type ColumnMap = Record<ImportField, number>;

export const IMPORT_FIELD_LABEL: Record<ImportField, string> = {
  time: '時間', open: '開盤價', high: '最高價', low: '最低價', close: '收盤價', volume: '成交量',
};

export interface ImportTable {
  format: 'json' | 'csv';
  columns: string[];
  rows: unknown[][];
  /** How a message names row `i`: its line in a CSV file, or its place in a list. */
  rowName: (i: number) => string;
  /** What the data says about itself, or null. */
  symbol: string | null;
  interval: string | null;
}

/** The first match wins, so an unambiguous epoch column beats a date text. */
const ALIASES: Record<ImportField | 'symbol', readonly string[]> = {
  time: ['t', 'timestamp', 'unix', 'unixtimestamp', 'opentime', 'time', 'datetime', 'date', '時間', '日期'],
  open: ['o', 'open', 'openprice', '開盤價', '開盤', '開'],
  high: ['h', 'high', 'highprice', '最高價', '最高', '高'],
  low: ['l', 'low', 'lowprice', '最低價', '最低', '低'],
  close: ['c', 'close', 'closeprice', '收盤價', '收盤', '收'],
  volume: ['v', 'volume', 'vol', '成交量', '量'],
  symbol: ['symbol', 'ticker', 'pair', '商品', '代號'],
};

const plainName = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

function findColumn(columns: readonly string[], field: ImportField | 'symbol'): number {
  const names = columns.map(plainName);
  for (const alias of ALIASES[field]) {
    const at = names.indexOf(alias);
    if (at >= 0) return at;
  }
  // 「Volume BTC」, 「Volume USDT」: the first is the traded asset's own amount.
  return field === 'volume' ? names.findIndex((name) => name.startsWith('volume')) : -1;
}

/** The columns whose names are recognised. */
export function guessColumns(columns: readonly string[]): Partial<ColumnMap> {
  const map: Partial<ColumnMap> = {};
  for (const field of IMPORT_FIELDS) {
    const at = findColumn(columns, field);
    if (at >= 0) map[field] = at;
  }
  return map;
}

export function isCompleteMap(map: Partial<ColumnMap>): map is ColumnMap {
  return IMPORT_FIELDS.every((field) => map[field] !== undefined);
}

/** Read JSON or CSV. Throws a message for the user when it is neither. */
export function readImportText(text: string): ImportTable {
  const body = text.trim(); // also drops a byte order mark
  if (body === '') throw new Error('沒有可匯入的內容');
  return /^[[{]/.test(body) ? readJson(body) : readCsv(body);
}

function readJson(body: string): ImportTable {
  let raw: unknown;
  try {
    raw = JSON.parse(body);
  } catch {
    throw new Error('JSON 格式不完整或有誤，無法讀取');
  }
  const record = raw as Record<string, unknown>;
  const list = Array.isArray(raw) ? raw : record.candles;
  if (!Array.isArray(list) || list.length === 0) throw new Error('JSON 需為非空的 K 線陣列，或 { candles: [...] }');
  const own = (key: string) => {
    const value = Array.isArray(raw) ? undefined : record[key];
    return typeof value === 'string' && value.trim() !== '' ? value.trim() : null;
  };
  const rowName = (i: number) => `第 ${i + 1} 根`;
  const base = { format: 'json' as const, rowName, symbol: own('symbol'), interval: own('interval') };
  // Exchange replies list each candle as [open time, open, high, low, close, volume, …].
  if (Array.isArray(list[0])) {
    const rows = list.map((row, i) => {
      if (!Array.isArray(row)) throw new Error(`${rowName(i)}的格式和第 1 根不同`);
      return row as unknown[];
    });
    return { ...base, columns: positionalNames(rows[0].length), rows };
  }
  const columns = Object.keys((list[0] ?? {}) as object);
  const rows = list.map((item) => {
    const candle = (item ?? {}) as Record<string, unknown>;
    return columns.map((column) => candle[column]);
  });
  return { ...base, columns, rows };
}

/** Names for columns without a header, in the order exchanges use. */
function positionalNames(count: number): string[] {
  return Array.from({ length: count }, (_, i) => (i < IMPORT_FIELDS.length ? IMPORT_FIELD_LABEL[IMPORT_FIELDS[i]] : `第 ${i + 1} 欄`));
}

/** How many leading lines may precede a CSV header (a source link, a title). */
const MAX_PREAMBLE_LINES = 5;

function readCsv(body: string): ImportTable {
  const lines = body.split(/\r\n|\n|\r/);
  const separator = [',', ';', '\t', '|'].reduce((best, candidate) => {
    const count = (mark: string) => lines.slice(0, MAX_PREAMBLE_LINES + 1).reduce((most, line) => Math.max(most, line.split(mark).length), 0);
    return count(candidate) > count(best) ? candidate : best;
  });
  const cells = lines.map((line) => splitCsvLine(line, separator));
  const isData = (row: string[]) => row.length >= IMPORT_FIELDS.length && parseTime(row[0]) !== null
    && row.slice(1, IMPORT_FIELDS.length).every((cell) => parseNumber(cell) !== null);
  const isHeader = (row: string[]) => {
    const map = guessColumns(row);
    return map.time !== undefined && map.close !== undefined;
  };
  const start = cells.slice(0, MAX_PREAMBLE_LINES + 1).findIndex((row) => isData(row) || isHeader(row));
  // Names it does not know, right above the data, are still names: going by
  // position there would guess in silence.
  const named = start > 0 && isData(cells[start]) && cells[start - 1].length === cells[start].length;
  const first = Math.max(0, named ? start - 1 : start);
  if (cells[first].length < 2) throw new Error('看不出欄位：請貼上 K 線 JSON，或有欄位名稱的 CSV');
  const headless = isData(cells[first]);
  const columns = headless ? positionalNames(cells[first].length) : cells[first].map((name, i) => name || `第 ${i + 1} 欄`);
  const kept: number[] = [];
  for (let i = first + (headless ? 0 : 1); i < lines.length; i++) if (lines[i].trim() !== '') kept.push(i);
  if (kept.length === 0) throw new Error('CSV 只有欄位名稱，沒有資料');
  const rows = kept.map((i) => cells[i]);
  const symbolAt = findColumn(columns, 'symbol');
  const symbol = symbolAt < 0 ? null : rows[0][symbolAt] || null;
  const other = symbol === null ? -1 : rows.findIndex((row) => row[symbolAt] !== symbol);
  if (other >= 0) throw new Error(`檔案含有多個商品（${symbol}、${rows[other][symbolAt]}），請分開匯入`);
  return { format: 'csv', columns, rows, rowName: (i) => `第 ${kept[i] + 1} 行`, symbol, interval: null };
}

function splitCsvLine(line: string, separator: string): string[] {
  if (!line.includes('"')) return line.split(separator).map((cell) => cell.trim());
  const cells: string[] = [];
  let cell = '';
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (ch === '"') {
      if (quoted && line[i + 1] === '"') { cell += '"'; i++; } else quoted = !quoted;
    } else if (ch === separator && !quoted) {
      cells.push(cell.trim());
      cell = '';
    } else cell += ch;
  }
  cells.push(cell.trim());
  return cells;
}

function parseNumber(cell: unknown): number | null {
  if (typeof cell === 'number') return Number.isFinite(cell) ? cell : null;
  if (typeof cell !== 'string') return null;
  const text = cell.trim();
  const plain = /^-?\d{1,3}(,\d{3})+(\.\d+)?$/.test(text) ? text.replace(/,/g, '') : text;
  // Number() alone would accept '' and '0x10'.
  return /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(plain) ? Number(plain) : null;
}

const DATE_TEXT = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?:[T ]+(\d{1,2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3})\d*)?)?)?\s*(Z|UTC|[+-]\d{2}:?\d{2})?$/i;

/** Epoch milliseconds of a time cell, or null when it is not a time. Numbers may
 *  be in seconds, milliseconds, microseconds or nanoseconds: the ranges those
 *  units take in any usable year do not overlap. Text without a zone is UTC. */
export function parseTime(cell: unknown): number | null {
  const epoch = parseNumber(cell);
  if (epoch !== null) {
    if (epoch < 1e11) return epoch * 1000;
    if (epoch < 1e14) return epoch;
    return epoch < 1e17 ? epoch / 1e3 : epoch / 1e6;
  }
  const match = typeof cell === 'string' ? DATE_TEXT.exec(cell.trim()) : null;
  if (!match) return null;
  const [year, month, day, hour, minute, second] = match.slice(1, 7).map((part) => Number(part ?? 0));
  const at = Date.UTC(year, month - 1, day, hour, minute, second, Number((match[7] ?? '').padEnd(3, '0')));
  const back = new Date(at);
  // Date.UTC would turn 2024-02-31 into March.
  if (back.getUTCMonth() !== month - 1 || hour > 23 || minute > 59 || second > 59) return null;
  const zone = /^([+-])(\d{2}):?(\d{2})$/.exec(match[8] ?? '');
  return zone ? at - (zone[1] === '-' ? -1 : 1) * (Number(zone[2]) * 60 + Number(zone[3])) * 60_000 : at;
}

const RULE_TEXT: Record<MarketDataRule, string> = {
  timestamp_not_integer: '時間不是整數毫秒',
  timestamp_out_of_range: '時間不在 2000 到 2099 年之間',
  timestamp_not_representable: '時間超出可表示的範圍',
  price_not_positive: '價格必須大於 0',
  volume_negative: '成交量不可為負數',
  high_below_low: '最高價低於最低價',
  ohlc_out_of_range: '開盤價或收盤價不在最高價與最低價之間',
};

const quoteCell = (cell: unknown) => (cell === undefined || cell === null || cell === '' ? '空白' : `「${String(cell).slice(0, 40)}」`);

/** The table's candles in time order. Throws on the first row that is not one. */
export function buildCandles(table: ImportTable, map: ColumnMap): Candle[] {
  const read = table.rows.map((row, i) => {
    const time = parseTime(row[map.time]);
    if (time === null) throw new Error(`${table.rowName(i)}：時間 ${quoteCell(row[map.time])} 無法辨識（可用 epoch 數字或 2024-01-31 08:00）`);
    const value = (field: ImportField) => {
      const number = parseNumber(row[map[field]]);
      if (number === null) throw new Error(`${table.rowName(i)}：${IMPORT_FIELD_LABEL[field]} ${quoteCell(row[map[field]])} 不是數字`);
      return number;
    };
    const candle: Candle = {
      timestamp: time, open: value('open'), high: value('high'), low: value('low'), close: value('close'), volume: value('volume'),
    };
    const issue = inspectMarketDataCandle(i, candle);
    if (issue) throw new Error(`${table.rowName(i)}：${RULE_TEXT[issue.rule]}`);
    return { i, candle };
  });
  read.sort((a, b) => a.candle.timestamp - b.candle.timestamp || a.i - b.i);
  for (let k = 1; k < read.length; k++) {
    if (read[k].candle.timestamp === read[k - 1].candle.timestamp) {
      throw new Error(`${table.rowName(read[k - 1].i)}和${table.rowName(read[k].i)}的時間相同`);
    }
  }
  return read.map(({ candle }) => candle);
}

/** A trading pair named in a file name such as BTCUSDT-1h-2024-01.csv, or null. */
export function symbolFromFileName(name: string): string | null {
  return name.toUpperCase().split(/[^A-Z0-9]+/).find((part) => /^[A-Z0-9]{2,}(USDT|USDC|BUSD|FDUSD|USD|EUR|TWD|BTC|ETH)$/.test(part)) ?? null;
}

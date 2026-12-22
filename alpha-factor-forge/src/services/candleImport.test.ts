import { describe, expect, it } from 'vitest';
import { buildCandles, guessColumns, isCompleteMap, parseTime, readImportText, symbolFromFileName, type ColumnMap } from './candleImport';

/** Read `text` with the guessed columns, as the import form does by default. */
function importText(text: string) {
  const table = readImportText(text);
  const map = guessColumns(table.columns);
  if (!isCompleteMap(map)) throw new Error(`columns not recognised: ${table.columns.join()}`);
  return { table, candles: buildCandles(table, map) };
}

const T0 = Date.UTC(2024, 0, 1);
const HOUR = 3_600_000;
const two = [
  { timestamp: T0, open: 1, high: 3, low: 0.5, close: 2, volume: 10 },
  { timestamp: T0 + HOUR, open: 2, high: 4, low: 1.5, close: 3, volume: 20 },
];

describe('formats', () => {
  it.each<[string, string]>([
    ['short JSON keys', JSON.stringify([{ t: T0, o: 1, h: 3, l: 0.5, c: 2, v: 10 }, { t: T0 + HOUR, o: 2, h: 4, l: 1.5, c: 3, v: 20 }])],
    ['long JSON keys in an object', JSON.stringify({ symbol: 'X', candles: two })],
    ['exchange arrays with text prices', JSON.stringify([[T0, '1', '3', '0.5', '2', '10', T0 + HOUR - 1, '9'], [T0 + HOUR, '2', '4', '1.5', '3', '20', 0, '9']])],
    ['CSV without a header', `${T0},1,3,0.5,2,10,0\n${T0 + HOUR},2,4,1.5,3,20,0\n`],
    ['CSV in microseconds', `open_time,open,high,low,close,volume\n${T0}000,1,3,0.5,2,10\n${T0 + HOUR}000,2,4,1.5,3,20`],
    ['CSV in seconds, columns out of order', `volume,close,low,high,open,time\r\n10,2,0.5,3,1,${T0 / 1000}\r\n20,3,1.5,4,2,${T0 / 1000 + 3600}\r\n`],
    ['CSV with date text, a BOM and blank lines', '\uFEFFDate;Open;High;Low;Close;Volume\n\n2024-01-01 00:00;1;3;0.5;2;10\n2024-01-01 01:00;2;4;1.5;3;20\n\n'],
    ['newest first, under a source line, with both epoch and date', `https://www.example.com\nUnix,Date,Symbol,Open,High,Low,Close,Volume BTC,Volume USDT\n${T0 + HOUR},2024-01-01 01:00:00,BTC/USDT,2,4,1.5,3,20,999\n${T0},2024-01-01 00:00:00,BTC/USDT,1,3,0.5,2,10,999`],
    ['quoted CSV with thousands separators', '"time","open","high","low","close","volume"\n"2024-01-01T00:00:00Z","1","3","0.5","2","10"\n"2024-01-01T09:00:00+08:00","2","4","1.5","3","20.0"'],
    ['Chinese column names', '時間,開盤價,最高價,最低價,收盤價,成交量\n2024/1/1,1,3,0.5,2,10\n2024/1/1 01:00,2,4,1.5,3,20'],
  ])('%s', (_, text) => {
    expect(importText(text).candles).toEqual(two);
  });

  it('keeps what the data says about itself', () => {
    expect(importText(JSON.stringify({ symbol: ' BTCUSDT ', interval: '1h', candles: two })).table).toMatchObject({ format: 'json', symbol: 'BTCUSDT', interval: '1h' });
    expect(importText(`Unix,Symbol,Open,High,Low,Close,Volume\n${T0},ETHUSDT,1,3,0.5,2,10`).table).toMatchObject({ format: 'csv', symbol: 'ETHUSDT', interval: null });
    expect(importText(JSON.stringify({ symbol: ' ', candles: two })).table.symbol).toBeNull();
  });

  it('reads thousands separators only where they are unambiguous', () => {
    const row = (open: string) => () => importText(`time,open,high,low,close,volume\n2024-01-01,"${open}",70000,1,60000,5`);
    expect(row('61,234.5')().candles[0].open).toBe(61234.5);
    expect(row('61,23')).toThrow('第 2 行：開盤價 「61,23」 不是數字');
  });

  it('takes the asset volume, and not an adjusted close', () => {
    expect(guessColumns(['Date', 'Open', 'High', 'Low', 'Adj Close', 'Close', 'Volume BTC', 'Volume USDT'])).toEqual({ time: 0, open: 1, high: 2, low: 3, close: 5, volume: 6 });
  });
});

describe('columns the names do not settle', () => {
  it('are left for the user to choose', () => {
    const table = readImportText('時刻,first,top,bottom,last,qty\n2024-01-01,1,3,0.5,2,10');
    expect(table.columns).toEqual(['時刻', 'first', 'top', 'bottom', 'last', 'qty']);
    expect(isCompleteMap(guessColumns(table.columns))).toBe(false);
    const map: ColumnMap = { time: 0, open: 1, high: 2, low: 3, close: 4, volume: 5 };
    expect(buildCandles(table, map)).toEqual([two[0]]);
  });
});

describe('parseTime', () => {
  it('tells the epoch units apart', () => {
    for (const at of [Date.UTC(2000, 0, 1), T0, Date.UTC(2099, 11, 31)]) {
      for (const cell of [at, String(at), at / 1000, at * 1000, `${at}000000`]) expect(parseTime(cell), String(cell)).toBe(at);
    }
  });
  it('reads date text as UTC unless it names a zone', () => {
    expect(parseTime('2024-01-01')).toBe(T0);
    expect(parseTime('2024-01-01 08:00:00 UTC')).toBe(T0 + 8 * HOUR);
    expect(parseTime('2024-01-01T08:00+08:00')).toBe(T0);
    expect(parseTime('2023-12-31T19:00:00.000-0500')).toBe(T0);
    expect(parseTime('2024-01-01 00:00:00.5')).toBe(T0 + 500);
  });
  it('refuses text it would have to guess about', () => {
    for (const cell of ['01/02/2024', '2024-02-31', '2024-01-01 24:00', '2024-01-01 10:60', '2024-01-01 10:00:60', 'yesterday', '', null, undefined, {}]) {
      expect(parseTime(cell), String(cell)).toBeNull();
    }
  });
});

describe('problems are named, never repaired', () => {
  const csv = (...rows: string[]) => () => importText(['time,open,high,low,close,volume', ...rows].join('\n'));
  it.each<[string, () => unknown, string]>([
    ['empty text', () => importText('  '), '沒有可匯入的內容'],
    ['broken JSON', () => importText('[{"t":1'), 'JSON 格式不完整'],
    ['no candles', () => importText('{"candles":[]}'), '非空的 K 線陣列'],
    ['prose', () => importText('not json'), '看不出欄位'],
    ['a header alone', csv(), '沒有資料'],
    ['a missing value', csv('2024-01-01,1,3,0.5,2,10', '', '2024-01-02,1,3,,2,10'), '第 4 行：最低價 空白 不是數字'],
    ['a bad time', csv('01/02/2024,1,3,0.5,2,10'), '第 2 行：時間 「01/02/2024」 無法辨識'],
    ['a time that is only a year', csv('2024,1,3,0.5,2,10'), '第 2 行：時間不在 2000 到 2099 年之間'],
    ['an impossible bar', csv('2024-01-01,1,3,0.5,9,10'), '第 2 行：開盤價或收盤價不在最高價與最低價之間'],
    ['a zero price', csv('2024-01-01,0,3,0,2,10'), '第 2 行：價格必須大於 0'],
    ['a repeated time', csv('2024-01-02,1,3,0.5,2,10', '2024-01-01,1,3,0.5,2,10', '2024-01-02,1,3,0.5,2,10'), '第 2 行和第 4 行的時間相同'],
    ['a missing JSON key', () => importText(JSON.stringify([{ t: T0, o: 1, h: 3, l: 0.5, c: 2, v: 1 }, { t: T0 + 1, o: 1, h: 3, l: 0.5, c: 2 }])), '第 2 根：成交量 空白 不是數字'],
    ['mixed rows', () => importText(JSON.stringify([[T0, 1, 3, 0.5, 2, 10], { t: 1 }])), '第 2 根的格式和第 1 根不同'],
    ['several symbols', () => importText('time,symbol,open,high,low,close,volume\n2024-01-01,AAA,1,3,0.5,2,10\n2024-01-01,BBB,1,3,0.5,2,10'), '多個商品（AAA、BBB）'],
  ])('%s', (_, run, message) => {
    expect(run).toThrow(message);
  });
});

it('finds a trading pair in a file name', () => {
  expect(symbolFromFileName('BTCUSDT-1h-2024-01.csv')).toBe('BTCUSDT');
  expect(symbolFromFileName('Binance_ethusdt_d.csv')).toBe('ETHUSDT');
  expect(symbolFromFileName('candles.csv')).toBeNull();
  expect(symbolFromFileName('USDT.csv')).toBeNull();
});

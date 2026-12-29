// FEAT-DATA-ENTRY-001 — paste or open candle data, check what was understood,
// then import it. Reading and checking live in services/candleImport.ts and
// services/candleSpacing.ts; this component only holds the choices.
import React, { useMemo, useRef, useState } from 'react';
import {
  buildCandles, guessColumns, IMPORT_FIELD_LABEL, IMPORT_FIELDS, isCompleteMap, readImportText, symbolFromFileName,
  type ColumnMap, type ImportTable,
} from '../services/candleImport';
import { findPriceJumps } from '../core/market-data/priceJump';
import { toCoreCandles } from '../services/candleAdapter';
import { inspectSpacing, resolveInterval, spacingWarnings } from '../services/candleSpacing';
import { priceJumpWarnings } from '../services/priceJumpWarnings';
import type { ImportCandlesInput } from '../tauri-client/dbClient';
import { fmtTime } from '../services/resultsExplorer';
import { makeStyles } from './panelStyles';
import { DataWarnings } from './DataWarnings';
import { useTheme } from '../theme/ThemeProvider';

/** A text this long is slow to read and near the longest one a browser holds. */
const MAX_FILE_BYTES = 200_000_000;
const UNNAMED_SYMBOL = 'IMPORT';

export interface ImportPanelProps {
  /** Another data operation is running, or there is no backend. */
  busy: boolean;
  available: boolean;
  /** Import the candles. Resolves to whether they were stored. */
  onImport: (input: ImportCandlesInput) => Promise<boolean>;
  onError: (message: string) => void;
}

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Run `read`, turning what it throws into a message. */
function attempt<T>(read: () => T): { value: T; problem: null } | { value: null; problem: string } {
  try {
    return { value: read(), problem: null };
  } catch (error) {
    return { value: null, problem: messageOf(error) };
  }
}

function understand(table: ImportTable, map: ColumnMap) {
  const candles = buildCandles(table, map);
  const spacing = inspectSpacing(candles.map((candle) => candle.timestamp));
  const interval = resolveInterval(spacing, table.interval);
  const jumps = findPriceJumps(toCoreCandles(candles));
  return { candles, interval, warnings: [...priceJumpWarnings(jumps), ...spacingWarnings(spacing, interval)] };
}

export function ImportPanel({ busy, available, onImport, onError }: ImportPanelProps): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const picker = useRef<HTMLInputElement>(null);
  const [text, setText] = useState('');
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [chosen, setChosen] = useState<Partial<ColumnMap>>({});
  const [typedSymbol, setTypedSymbol] = useState<string | null>(null);

  const source = file?.text ?? text;
  const start = (next: { text: string; file: { name: string; text: string } | null }) => {
    setText(next.text);
    setFile(next.file);
    setChosen({});
    setTypedSymbol(null);
  };

  const table = useMemo(() => (source.trim() === '' ? null : attempt(() => readImportText(source))), [source]);
  const guessed = useMemo(() => (table?.value ? guessColumns(table.value.columns) : {}), [table]);
  const map = useMemo(() => ({ ...guessed, ...chosen }), [guessed, chosen]);
  const ready = useMemo(
    () => (table?.value && isCompleteMap(map) ? attempt(() => understand(table.value, map)) : null),
    [table, map],
  );
  const missing = table?.value && !isCompleteMap(map)
    ? `請指定欄位：${IMPORT_FIELDS.filter((field) => map[field] === undefined).map((field) => IMPORT_FIELD_LABEL[field]).join('、')}`
    : null;
  const problem = table?.problem ?? missing ?? ready?.problem ?? null;
  const symbol = typedSymbol ?? table?.value?.symbol ?? (file && symbolFromFileName(file.name)) ?? UNNAMED_SYMBOL;

  async function openFile(picked: File | undefined) {
    if (!picked) return;
    if (picked.size > MAX_FILE_BYTES) {
      onError(`「${picked.name}」超過 ${MAX_FILE_BYTES / 1e6} MB，請分成較短的期間匯入`);
      return;
    }
    try {
      start({ text: '', file: { name: picked.name, text: await picked.text() } });
    } catch (error) {
      onError(`無法讀取「${picked.name}」：${messageOf(error)}`);
    }
  }

  async function submit() {
    const name = symbol.trim();
    if (problem !== null || !ready?.value || !table?.value || name === '') {
      onError(problem ?? '請填寫商品名稱');
      return;
    }
    const { candles, interval } = ready.value;
    const stored = await onImport({
      exchange: 'import', symbol: name, interval, source: table.value.format === 'csv' ? 'csv' : 'import', candles,
    });
    if (stored) start({ text: '', file: null });
  }

  const columnPickers = table?.value && (
    <div data-testid="import-columns" style={{ ...S.grid3, marginTop: 6 }}>
      {IMPORT_FIELDS.map((field) => (
        <label key={field} style={{ display: 'flex', flexDirection: 'column', gap: 3, minWidth: 0 }}>
          <span style={S.label}>{IMPORT_FIELD_LABEL[field]}</span>
          <select
            data-testid={`import-column-${field}`}
            value={map[field] ?? ''}
            onChange={(e) => setChosen((current) => ({ ...current, [field]: Number(e.target.value) }))}
            style={{ ...S.input, fontSize: 11 }}
          >
            {map[field] === undefined && <option value="">請選擇</option>}
            {table.value.columns.map((column, i) => <option key={i} value={i}>{column}</option>)}
          </select>
        </label>
      ))}
    </div>
  );

  return (
    <div data-testid="import-panel">
      <input
        ref={picker}
        type="file"
        data-testid="import-file"
        aria-label="K 線檔案"
        accept=".csv,.json,.txt"
        hidden
        onChange={(e) => {
          void openFile(e.target.files?.[0]);
          e.target.value = ''; // so the same file can be picked again after a fix
        }}
      />
      {file ? (
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11 }}>
          <span data-testid="import-file-name" style={{ minWidth: 0, overflowWrap: 'anywhere' }}>{file.name}</span>
          <button type="button" aria-label="移除檔案" title="移除檔案" style={{ ...S.btnGhost, padding: '1px 6px' }} onClick={() => start({ text: '', file: null })}>✕</button>
        </div>
      ) : (
        <textarea
          aria-label="K 線資料"
          value={text}
          onChange={(e) => start({ text: e.target.value, file: null })}
          placeholder='貼上 K 線 JSON 或 CSV，例如 { "symbol":"BTCUSDT","candles":[{ "t":.., "o":.., "h":.., "l":.., "c":.., "v":.. }, …] }'
          rows={3}
          style={{ ...S.input, fontSize: 11, resize: 'vertical' }}
        />
      )}

      {ready?.value && (
        <div data-testid="import-preview" style={{ fontSize: 11, color: t.color.muted, marginTop: 4 }}>
          {table?.value?.format.toUpperCase()} · {ready.value.candles.length.toLocaleString('en-US')} 根 · 週期 {ready.value.interval} · {fmtTime(ready.value.candles[0].timestamp)} → {fmtTime(ready.value.candles[ready.value.candles.length - 1].timestamp)} UTC
          <DataWarnings warnings={ready.value.warnings} />
        </div>
      )}
      {/* While text is being typed or pasted, a half-finished one is no error. */}
      {problem !== null && (file || missing) && (
        <div role="alert" data-testid="import-problem" style={{ fontSize: 11, color: t.color.danger, marginTop: 4 }}>{problem}</div>
      )}
      {isCompleteMap(guessed) && table?.value ? (
        <details style={{ marginTop: 4, fontSize: 11 }}>
          <summary style={{ cursor: 'pointer' }}>欄位對應</summary>
          {columnPickers}
        </details>
      ) : columnPickers}

      <div style={{ display: 'flex', gap: 6, marginTop: 6, alignItems: 'flex-end', flexWrap: 'wrap' }}>
        {table?.value && (
          <label style={{ display: 'flex', flexDirection: 'column', gap: 3, flex: '1 1 110px', minWidth: 0 }}>
            <span style={S.label}>商品名稱</span>
            <input data-testid="import-symbol" value={symbol} onChange={(e) => setTypedSymbol(e.target.value)} style={{ ...S.input, fontSize: 11 }} />
          </label>
        )}
        <button type="button" style={S.btnGhost} onClick={() => picker.current?.click()} disabled={busy || !available}>選擇檔案</button>
        <button type="button" data-testid="import-submit" style={S.btnGhost} onClick={submit} disabled={busy || source.trim() === '' || !available} aria-busy={busy}>匯入</button>
      </div>
    </div>
  );
}

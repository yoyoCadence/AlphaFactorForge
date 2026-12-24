// Dataset picker / import section, extracted from BacktestPanel (REF-003).
// Presentational: all state + handlers stay in the panel and arrive as props
// (sample loading and selection cross-cut panel state).
import React, { useMemo, useRef } from 'react';
import type { Dataset } from '../tauri-client/commands';
import type { Candle as CoreCandle } from '../core/backtest';
import { findPriceJumps } from '../core/market-data/priceJump';
import { inspectSpacing, spacingWarnings } from '../services/candleSpacing';
import { priceJumpWarnings } from '../services/priceJumpWarnings';
import { datasetName } from '../services/datasetText';
import { fmtTime } from '../services/resultsExplorer';
import { HelpTip } from './HelpTip';
import { BackupPanel } from './BackupPanel';
import { DeleteDataset } from './DeleteDataset';
import { DownloadPanel } from './DownloadPanel';
import { ImportPanel, type ImportPanelProps } from './ImportPanel';
import { DataWarnings } from './DataWarnings';
import { makeStyles } from './panelStyles';
import { useTheme } from '../theme/ThemeProvider';

export interface DatasetSectionProps {
  datasets: Dataset[];
  selId: number | null;
  busyData: boolean;
  /** Candles of the selected dataset, empty until they are loaded. */
  candles: readonly CoreCandle[];
  tauriAvailable: boolean;
  helpText: string;
  onSelectDataset: (id: number | null) => void;
  onLoadSample: () => void;
  onRefresh: () => void;
  onDownloaded: () => Promise<unknown>;
  onDelete: (dataset: Dataset) => void;
  onImport: ImportPanelProps['onImport'];
  onImportError: ImportPanelProps['onError'];
}

export function DatasetSection({
  datasets,
  selId,
  busyData,
  candles,
  tauriAvailable,
  helpText,
  onSelectDataset,
  onLoadSample,
  onRefresh,
  onDownloaded,
  onDelete,
  onImport,
  onImportError,
}: DatasetSectionProps): React.ReactElement {
  const S = makeStyles(useTheme());
  const selected = datasets.find((d) => d.id === selId);
  const picker = useRef<HTMLSelectElement>(null);
  return (
    <section style={S.card}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 6, margin: '0 0 8px' }}>
        <h2 style={{ ...S.h2, margin: 0 }}>資料集</h2>
        <HelpTip id="dataset" label="資料集" text={helpText} />
      </div>
      <select
        ref={picker}
        aria-label="資料集"
        value={selId ?? ''}
        onChange={(e) => onSelectDataset(e.target.value ? Number(e.target.value) : null)}
        style={{ ...S.input, marginBottom: 8 }}
      >
        {datasets.length === 0 && <option value="">（尚無資料集）</option>}
        {datasets.map((d) => (
          <option key={d.id} value={d.id}>
            {datasetName(d)}
          </option>
        ))}
      </select>
      {selected && candles.length > 0 && <DatasetHealth dataset={selected} candles={candles} />}
      <div style={{ display: 'flex', gap: 6, marginBottom: 8, flexWrap: 'wrap' }}>
        <button data-testid="load-sample" style={S.btnGhost} onClick={onLoadSample} disabled={busyData || !tauriAvailable} aria-busy={busyData}>
          {busyData ? '處理中…' : '載入樣本資料'}
        </button>
        <button aria-label="重新整理資料集" style={S.btnGhost} onClick={onRefresh} disabled={!tauriAvailable}>
          重新整理
        </button>
        {selected && (
          <DeleteDataset
            key={selected.id}
            name={datasetName(selected)}
            disabled={busyData || !tauriAvailable}
            onDelete={() => {
              picker.current?.focus(); // the button leaves with the dataset
              onDelete(selected);
            }}
          />
        )}
      </div>
      <DownloadPanel available={tauriAvailable} selId={selId} onDownloaded={onDownloaded} onSelect={onSelectDataset} />
      <ImportPanel busy={busyData} available={tauriAvailable} onImport={onImport} onError={onImportError} />
      <BackupPanel available={tauriAvailable} />
    </section>
  );
}

/** Where the selected data comes from, and whether its bars are complete, filed
 *  under the right interval and free of splits. */
function DatasetHealth({ dataset, candles }: { dataset: Dataset; candles: readonly CoreCandle[] }): React.ReactElement {
  const t = useTheme();
  const warnings = useMemo(
    () => [
      ...priceJumpWarnings(findPriceJumps(candles)),
      ...spacingWarnings(inspectSpacing(candles.map((candle) => candle.t)), dataset.interval),
    ],
    [candles, dataset.interval],
  );
  return (
    <div data-testid="dataset-health" style={{ fontSize: 11, color: t.color.muted, margin: '0 0 8px' }}>
      <div>{fmtTime(dataset.start_time)} → {fmtTime(dataset.end_time)} UTC · 來源 {dataset.source}</div>
      {warnings.length === 0
        ? <div style={{ color: t.color.ok }}>✓ K 線連續，沒有缺漏</div>
        : <DataWarnings warnings={warnings} />}
    </div>
  );
}

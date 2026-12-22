// FEAT-DATA-ENTRY-001 S2 — delete the selected dataset, after asking once in
// place. Give it the dataset's id as `key`, so that another selection closes
// the question.
import React, { useEffect, useRef, useState } from 'react';
import { makeStyles } from './panelStyles';
import { useTheme } from '../theme/ThemeProvider';

export interface DeleteDatasetProps {
  /** How the question names it, such as 「BTCUSDT · 1h · 720 根」. */
  name: string;
  disabled: boolean;
  onDelete: () => void;
}

export function DeleteDataset({ name, disabled, onDelete }: DeleteDatasetProps): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const [asking, setAsking] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const kept = useRef(false);

  // The focused button disappears with each step, so pass the focus on: to the
  // harmless answer first, and back to the opener when the dataset is kept.
  useEffect(() => {
    if (asking) keep.current?.focus();
    else if (kept.current) opener.current?.focus();
  }, [asking]);

  const answer = (confirmed: boolean) => {
    kept.current = !confirmed;
    setAsking(false);
    if (confirmed) onDelete();
  };

  if (!asking) {
    return (
      <button ref={opener} type="button" data-testid="delete-dataset" aria-label="刪除資料集" style={S.btnGhost} disabled={disabled} onClick={() => setAsking(true)}>
        刪除
      </button>
    );
  }
  return (
    <div
      role="group"
      aria-label="確認刪除資料集"
      data-testid="delete-dataset-question"
      style={{ flexBasis: '100%', fontSize: 11 }}
      onKeyDown={(e) => { if (e.key === 'Escape') answer(false); }}
    >
      <div style={{ marginBottom: 4 }}>刪除「{name}」？刪除後無法復原。</div>
      <div style={{ display: 'flex', gap: 6 }}>
        <button ref={keep} type="button" style={S.btnGhost} onClick={() => answer(false)}>保留</button>
        <button type="button" data-testid="delete-dataset-confirm" style={{ ...S.btnGhost, color: t.color.danger }} disabled={disabled} onClick={() => answer(true)}>確定刪除</button>
      </div>
    </div>
  );
}

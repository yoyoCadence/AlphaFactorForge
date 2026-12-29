// P14 — back the whole workspace up into a new folder under the downloads.
// Restoring needs a workspace that is not open, so it is a command of the
// service and not a button here.
import React, { useState } from 'react';
import { describeBackup } from '../services/workspaceBackup';
import { files } from '../tauri-client/dataClient';
import { useTheme } from '../theme/ThemeProvider';
import { makeStyles } from './panelStyles';

export function BackupPanel({ available }: { available: boolean }): React.ReactElement {
  const t = useTheme();
  const S = makeStyles(t);
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<{ ok: boolean; text: string } | null>(null);

  async function backUp() {
    setBusy(true);
    setAnswer(null);
    try {
      setAnswer({ ok: true, text: describeBackup(await files.backupWorkspace()) });
    } catch (error) {
      setAnswer({ ok: false, text: `備份失敗，沒有留下備份：${error instanceof Error ? error.message : String(error)}` });
    } finally {
      setBusy(false);
    }
  }

  return (
    <details data-testid="backup-panel" style={{ marginTop: 8, fontSize: 11 }}>
      <summary style={{ cursor: 'pointer' }}>備份整個工作區</summary>
      <div style={{ color: t.color.muted, margin: '6px 0' }}>
        資料、策略、結果和試驗帳本會存進「下載」裡的一個新資料夾，備份時可以繼續使用。請再把它複製到另一顆硬碟。還原要用命令
        alpha-factor-forge-service restore。
      </div>
      <button type="button" style={S.btnGhost} onClick={backUp} disabled={busy || !available} aria-busy={busy}>
        {busy ? '備份中…' : '開始備份'}
      </button>
      <div role="status" data-testid="backup-answer">
        {answer && (
          <div style={{ color: answer.ok ? t.color.ok : t.color.danger, marginTop: 4, overflowWrap: 'anywhere', whiteSpace: 'pre-line' }}>{answer.text}</div>
        )}
      </div>
    </details>
  );
}

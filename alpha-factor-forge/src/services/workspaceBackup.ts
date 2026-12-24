// P14 — what the user is told about a finished backup.
import type { WorkspaceBackup } from '../tauri-client/commands';

const NAMED = 3;

export function describeBackup({ path, bytes, notIncluded }: WorkspaceBackup): string {
  const done = `已備份並檢查過（${(bytes / 1e6).toFixed(1)} MB）：${path}`;
  if (notIncluded.length === 0) return done;
  const more = notIncluded.length > NAMED ? ` 等 ${notIncluded.length} 項` : '';
  return `${done}\n工作區資料夾裡有這些沒有備份：${notIncluded.slice(0, NAMED).join('、')}${more}`;
}

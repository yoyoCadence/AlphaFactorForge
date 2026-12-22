// UX-002 — the outermost boundary. React unmounts the whole tree when a render
// throws and nothing catches it, which leaves an empty window. This shows what
// failed and offers a reload instead.
//
// It wraps ThemeProvider too, so its fallback reads the skin through CSS
// variables with plain defaults (as styles.css does) and never through theme
// code, which may be the part that failed.

import React from 'react';

interface State {
  error: unknown;
  failed: boolean;
}

/** The text to show and copy. A thrown value need not be an Error. */
export function describeError(error: unknown): string {
  if (error instanceof Error) {
    const summary = `${error.name}: ${error.message}`;
    // Chromium's stack starts with the summary; WebKit's (macOS) omits it.
    if (!error.stack) return summary;
    return error.stack.includes(error.message) ? error.stack : `${summary}\n${error.stack}`;
  }
  try {
    return String(error);
  } catch {
    return 'unknown error';
  }
}

export function ErrorFallback({ error, onReload }: { error: unknown; onReload: () => void }): React.ReactElement {
  return (
    <div style={{ minHeight: '100vh', display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 24 }}>
      <div
        role="alert"
        data-testid="app-error"
        style={{
          width: 'min(720px, 100%)',
          padding: 20,
          background: 'var(--afs-card-bg, #f7f6f2)',
          color: 'var(--afs-ink, #16150f)',
          border: '1px solid var(--afs-line, #b9b5a8)',
        }}
      >
        <h1 style={{ margin: '0 0 8px', fontSize: 18 }}>畫面發生錯誤</h1>
        <p style={{ margin: '0 0 4px', lineHeight: 1.6 }}>
          介面無法繼續顯示。已儲存的資料集、策略與結果不受影響；尚未儲存的編輯會遺失。
        </p>
        <p style={{ margin: '0 0 12px', lineHeight: 1.6 }}>重新載入後若仍出現，請複製下方訊息回報。</p>
        <pre
          data-testid="app-error-detail"
          tabIndex={0}
          style={{
            margin: '0 0 12px', padding: 10, maxHeight: 260, overflow: 'auto', fontSize: 12,
            whiteSpace: 'pre-wrap', overflowWrap: 'anywhere', userSelect: 'text',
            border: '1px solid var(--afs-line, #b9b5a8)',
          }}
        >
          {describeError(error)}
        </pre>
        <button
          data-testid="app-error-reload"
          onClick={onReload}
          style={{
            padding: '6px 14px', cursor: 'pointer', border: 'none',
            background: 'var(--afs-primary-bg, #16150f)', color: 'var(--afs-primary-ink, #f7f6f2)',
          }}
        >
          重新載入
        </button>
      </div>
    </div>
  );
}

export class AppErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { error: null, failed: false };

  // `failed` is separate because `throw null` is legal.
  static getDerivedStateFromError(error: unknown): State {
    return { error, failed: true };
  }

  componentDidCatch(error: unknown, info: React.ErrorInfo): void {
    console.error('render failed', error, info.componentStack);
  }

  render(): React.ReactNode {
    if (!this.state.failed) return this.props.children;
    return <ErrorFallback error={this.state.error} onReload={() => globalThis.location.reload()} />;
  }
}

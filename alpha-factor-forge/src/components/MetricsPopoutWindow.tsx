import React, { useEffect, useState } from 'react';
import { popoutWindows, type MetricsWindowSnapshot } from '../tauri-client/windowBridge';
import { MetricsTable } from './MetricsTable';
import { AnnualizationNote } from './AnnualizationNote';
import { metricsSampleColumns } from '../services/sampleSpan';
import { useTheme } from '../theme/ThemeProvider';

export function MetricsPopoutWindow(): React.ReactElement {
  const t = useTheme();
  const [snapshot, setSnapshot] = useState<MetricsWindowSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    popoutWindows.onMetricsSnapshot((incoming) => {
      if (!disposed) setSnapshot(incoming);
    })
      .then((off) => {
        if (disposed) {
          off();
          return;
        }
        unlisten = off;
        return popoutWindows.signalMetricsReady();
      })
      .catch((e) => !disposed && setError(String(e)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  return (
    <div style={{ height: '100vh', display: 'flex', flexDirection: 'column', overflow: 'hidden', background: 'transparent', color: t.color.ink, fontFamily: t.font.sans }}>
      <header style={{ height: t.header.height, flexShrink: 0, display: 'flex', alignItems: 'center', gap: 10, padding: '0 14px', background: t.header.bg, borderBottom: `1px solid ${t.header.border}` }}>
        <div style={{ width: 12, height: 12, background: t.header.markBg, transform: `rotate(${t.header.markRotate})`, borderRadius: t.header.markRadius }} />
        <h1 style={{ margin: 0, fontSize: 'inherit', fontWeight: 700 }}>ALPHAFACTORFORGE /metrics</h1>
        <span style={{ marginLeft: 'auto', color: t.header.muted, fontFamily: t.font.mono, fontSize: 11 }}>{snapshot?.title ?? '等待回測結果…'}</span>
      </header>
      <main style={{ flex: 1, minHeight: 0, overflow: 'auto', padding: 16 }}>
        {error && <div role="alert" style={{ padding: 12, color: t.color.danger }}>{error}</div>}
        {!error && !snapshot && <div data-testid="metrics-window-loading" style={{ padding: 12, color: t.color.muted }}>正在等待主視窗的績效資料…</div>}
        {!error && snapshot && (
          <section style={{ padding: 16, background: t.color.cardBg, border: `${t.shape.borderWidth}px ${t.shape.borderStyle} ${t.color.line}`, borderRadius: t.shape.radius }}>
            <MetricsTable data={snapshot} fontSize={15} />
            <AnnualizationNote columns={metricsSampleColumns(snapshot.samples, !!snapshot.inSample && !!snapshot.outSample)} />
          </section>
        )}
      </main>
    </div>
  );
}

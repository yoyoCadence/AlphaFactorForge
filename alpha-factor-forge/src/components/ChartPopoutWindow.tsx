import React, { useEffect, useRef, useState } from 'react';
import { CandleChart } from '../charts/CandleChart';
import {
  applyChartView,
  mergeChartSnapshot,
  popoutWindows,
  type ChartWindowSnapshot,
} from '../tauri-client/windowBridge';
import { useTheme } from '../theme/ThemeProvider';

export function ChartPopoutWindow(): React.ReactElement {
  const t = useTheme();
  const [snapshot, setSnapshot] = useState<ChartWindowSnapshot | null>(null);
  // Events can arrive before the last one is rendered.
  const latestRef = useRef(snapshot);
  const [height, setHeight] = useState(() => Math.max(320, globalThis.innerHeight - t.header.height - 8));
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const resize = () => setHeight(Math.max(320, globalThis.innerHeight - t.header.height - 8));
    resize();
    globalThis.addEventListener('resize', resize);
    return () => globalThis.removeEventListener('resize', resize);
  }, [t.header.height]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void)[] = [];
    const show = (next: ChartWindowSnapshot) => {
      latestRef.current = next;
      if (!disposed) setSnapshot(next);
    };
    const fail = (e: unknown) => { if (!disposed) setError(String(e)); };
    Promise.all([
      popoutWindows.onChartSnapshot((incoming) => show(mergeChartSnapshot(latestRef.current, incoming))),
      popoutWindows.onChartView((view) => {
        const next = applyChartView(latestRef.current, view);
        // Without this dataset's candles, ask for everything again.
        if (next) show(next);
        else popoutWindows.signalChartReady().catch(fail);
      }),
      popoutWindows.onChartCursor((cursor) => {
        if (latestRef.current) show({ ...latestRef.current, upto: cursor.upto });
      }),
    ])
      .then((offs) => {
        if (disposed) {
          offs.forEach((off) => off());
          return;
        }
        unlisten = offs;
        return popoutWindows.signalChartReady();
      })
      .catch(fail);
    return () => {
      disposed = true;
      unlisten.forEach((off) => off());
    };
  }, []);

  return (
    <div style={{ height: '100vh', display: 'flex', flexDirection: 'column', overflow: 'hidden', background: 'transparent', color: t.color.ink, fontFamily: t.font.sans }}>
      <header style={{ height: t.header.height, flexShrink: 0, display: 'flex', alignItems: 'center', gap: 10, padding: '0 14px', background: t.header.bg, borderBottom: `1px solid ${t.header.border}` }}>
        <div style={{ width: 12, height: 12, background: t.header.markBg, transform: `rotate(${t.header.markRotate})`, borderRadius: t.header.markRadius }} />
        <h1 style={{ margin: 0, fontSize: 'inherit', fontWeight: 700 }}>ALPHAFACTORFORGE /chart</h1>
        <span style={{ marginLeft: 'auto', color: t.header.muted, fontFamily: t.font.mono, fontSize: 11 }}>{snapshot?.title ?? '等待主視窗資料…'}</span>
      </header>
      <main style={{ flex: 1, minHeight: 0, padding: 8 }}>
        {error && <div role="alert" style={{ padding: 12, color: t.color.danger }}>{error}</div>}
        {!error && !snapshot && <div data-testid="chart-window-loading" style={{ padding: 12, color: t.color.muted }}>正在同步圖表資料…</div>}
        {!error && snapshot && snapshot.candles.length === 0 && <div style={{ padding: 12, color: t.color.muted }}>主視窗尚未載入資料集。</div>}
        {!error && snapshot && snapshot.candles.length > 0 && (
          <CandleChart
            candles={snapshot.candles}
            strat={snapshot.strat}
            show={snapshot.show}
            trades={snapshot.trades}
            splitIndex={snapshot.splitIndex}
            upto={snapshot.upto}
            height={height}
            plainWheelZooms
          />
        )}
      </main>
    </div>
  );
}

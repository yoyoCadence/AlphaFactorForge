// Slice 3 — candlestick canvas with indicator overlays.
//
// Fit-to-width / wheel-zoom render of the latest `maxBars` candles: price pane
// (candles + MA fast/slow + EMA + Bollinger), a volume strip, an RSI subpanel
// and a time axis. Indicators come from core/indicators (computed over the full series
// so warm-up is correct, then drawn over the visible window). An optional `upto`
// cursor clips the window to bars [.., upto] for bar replay (a dashed playhead
// marks it). Slice 10 adds cursor-anchored wheel zoom, reset, and drag-pan with
// replay-safe bounds. On a page that scrolls, the wheel zooms only with Ctrl or
// Cmd (UX-LAYOUT-001). Pure drawing — no IO.
//
// PERF-CHART-COMPUTE-001: the full-series indicators and trade-marker indices
// are memoized on data/periods/toggles (chartSeries.ts), so replay, zoom and pan
// repaints only paint. Hover repaints nothing: Crosshair.tsx sits on top, and
// both read their positions from chartLayout.ts. Pointer moves are coalesced to at most one
// per animation frame (frameThrottle.ts), always the latest position.

import React, { useEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import type { Series } from '../core/indicators';
import type { Candle as CoreCandle } from '../core/backtest';
import type { ClosedTrade } from '../core/metrics';
import type { ParamsStrategy } from '../services/strategy';
import { valueToY, replayWindow, barAtX, reconcileBarWindow, zoomBarWindow, panBarWindow, type BarWindow } from './scale';
import { paintGrid, paintHoldings, paintSplit, paintTimeAxis, paintBars, paintSeries, paintLine, type Bar, type Geom } from './chartPaint';
import { computeChartSeries, tradeMarks, type ChartSeries, type TradeMarks } from './chartSeries';
import { barX, chartLayout, visibleSpans, type ChartLayout } from './chartLayout';
import { barInterval, barTimeText, timeTicks, type TimeTick } from './timeAxis';
import { Crosshair } from './Crosshair';
import { animationFrames, createFrameThrottle } from './frameThrottle';
import { useTheme } from '../theme/ThemeProvider';
import type { ChartTheme } from '../theme/theme';

export interface OverlayToggles {
  ma: boolean;
  ema: boolean;
  bb: boolean;
  rsi: boolean;
  vol: boolean;
  trades: boolean;
  /** Volume-strip colouring. Off = one neutral `chart.vol` (the skin's own
   *  choice); on = the classic up/down tint, which keeps direction visible at
   *  the cost of fighting the palette. Lives here rather than in a separate
   *  prop so it rides the existing pop-out snapshot with no bridge change. */
  volUpDown: boolean;
}

export interface CandleChartProps {
  candles: CoreCandle[];
  strat: ParamsStrategy;
  show: OverlayToggles;
  /** Trades of the latest backtest: entry/exit markers, and a tint over the bars
   *  each position was open (drawn when show.trades). */
  trades?: ClosedTrade[];
  /** First out-of-sample bar of the current Holdout setting, or null without one. */
  splitIndex?: number | null;
  /** Bar-replay cursor: when set, draw only candles up to this index (inclusive)
   *  and mark it as the current bar. Undefined = show the latest bars (no replay). */
  upto?: number;
  /** Called with the bar index under the mouse on hover, or null on leave
   *  (Slice 9). Drives the shared 「此根資訊」 readout in BacktestPanel. */
  onHoverBar?: (index: number | null) => void;
  height?: number;
  maxBars?: number;
  /** The wheel zooms without Ctrl or Cmd too. Only for a window that the chart
   *  fills: on a page that scrolls, the wheel has to scroll it. */
  plainWheelZooms?: boolean;
}

/** Canvas axis type. Kept in one place so the price axis, the panel labels and
 *  the last-price tag cannot drift apart. Matches the design mock. */
const AXIS_FONT = "9px 'IBM Plex Mono', monospace";

export function CandleChart({ candles, strat, show, trades, splitIndex = null, upto, onHoverBar, height = 360, maxBars = 500, plainWheelZooms = false }: CandleChartProps): React.ReactElement {
  const C = useTheme().chart;
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const [hover, setHoverAt] = useState<HoverPoint | null>(null);
  const [viewWindow, setViewWindow] = useState<BarWindow | null>(null);
  const [followReplay, setFollowReplay] = useState(true);
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ pointerId: number; startX: number; window: BarWindow; barWidth: number; moved: boolean } | null>(null);
  // Latest bar geometry, read by the native wheel listener and the pointer
  // handlers to map a mouse x back to a bar index.
  const layoutRef = useRef<ChartLayout | null>(null);
  // The hovered bar as last set, read by handlers that may run before the
  // re-render that would refresh `hover` (a flushed pointer frame).
  const hoverRef = useRef<number | null>(null);

  // Full-series data depends only on these inputs — not on hover, replay,
  // zoom or pan — so repaints reuse it. Keyed on the primitive periods and
  // toggles, not on the `strat` / `show` object identities.
  const { fastMA, slowMA, emaPeriod, bbPeriod, bbMult, rsiPeriod } = strat;
  const series = useMemo(
    () => computeChartSeries(candles, { fastMA, slowMA, emaPeriod, bbPeriod, bbMult, rsiPeriod }, { ma: show.ma, ema: show.ema, bb: show.bb, rsi: show.rsi }),
    [candles, fastMA, slowMA, emaPeriod, bbPeriod, bbMult, rsiPeriod, show.ma, show.ema, show.bb, show.rsi],
  );
  const times = useMemo(() => candles.map((c) => c.t), [candles]);
  const barMs = useMemo(() => barInterval(times), [times]);
  const marks = useMemo(() => tradeMarks(candles, show.trades ? trades : undefined), [candles, trades, show.trades]);

  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const e of entries) setWidth(e.contentRect.width);
    });
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  const replayMode = upto != null;
  useEffect(() => {
    // A dataset change or entering/leaving replay starts from a predictable fit
    // window. Replay cursor movement itself preserves the zoom level below.
    setViewWindow(null);
    setFollowReplay(true);
    setDragging(false);
    dragRef.current = null;
  }, [candles, replayMode, maxBars]);

  const fittedWindow = replayWindow(candles.length, upto, maxBars);
  const last = candles.length - 1;
  const boundsEnd = upto == null ? last : Math.max(0, Math.min(last, Math.floor(upto)));
  const visibleWindow = viewWindow
    ? replayMode && followReplay
      ? reconcileBarWindow(viewWindow, candles.length, upto)
      : reconcileBarWindow(viewWindow, boundsEnd + 1)
    : fittedWindow;
  const visibleCount = Math.max(0, visibleWindow.end - visibleWindow.start + 1);

  const { start, end } = visibleWindow;
  const layout = useMemo(
    () => (width > 0 && candles.length > 0
      ? chartLayout({ width, height, candles, series, show: { vol: show.vol, rsi: show.rsi }, window: { start, end } })
      : null),
    [width, height, candles, series, show.vol, show.rsi, start, end],
  );
  layoutRef.current = layout;

  // Unlike page text, a canvas keeps what it was painted with: paint again when
  // the font of the axes has been read.
  const [axisFontReady, setAxisFontReady] = useState(() => document.fonts.check(AXIS_FONT));
  useEffect(() => {
    if (axisFontReady) return;
    let mounted = true;
    const done = () => { if (mounted) setAxisFontReady(true); };
    document.fonts.load(AXIS_FONT).then(done, done);
    return () => { mounted = false; };
  }, [axisFontReady]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !layout) return;
    draw(canvas, width, height, candles, series, show, layout, timeTicks(times, layout, barMs, layout.plotW), marks, splitIndex, upto, C);
  }, [candles, series, show, width, height, layout, times, barMs, marks, splitIndex, upto, C, axisFontReady]);

  const setHover = (point: HoverPoint | null) => {
    setHoverAt(point);
    const index = point?.index ?? null;
    if (index === hoverRef.current) return;
    hoverRef.current = index;
    onHoverBar?.(index);
  };
  const updateHover = (clientX: number, clientY: number) => {
    const lay = layoutRef.current;
    const canvas = canvasRef.current;
    if (!lay || !canvas) return;
    const box = canvas.getBoundingClientRect();
    setHover({ index: barAtX(clientX - box.left, lay.padL, lay.plotW, lay.start, lay.n), y: clientY - box.top });
  };
  const handleLeave = () => setHover(null);

  // The keyboard's version of pointing at a bar, and of the wheel. Moving past
  // the edge of the view pans it, but never past the last bar (the replay cursor).
  const handleKey = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    const from = hoverRef.current ?? end;
    const step = e.shiftKey ? 10 : 1;
    const to = { ArrowLeft: from - step, ArrowRight: from + step, Home: 0, End: boundsEnd }[e.key];
    const zoom = { '+': -1, '=': -1, '-': 1 }[e.key];
    if ((to === undefined && zoom === undefined) || !layout || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault(); // the arrow keys would also scroll the page
    const index = Math.max(0, Math.min(boundsEnd, to ?? from));
    const beyond = Math.min(0, index - start) + Math.max(0, index - end);
    const next = zoom === undefined
      ? panBarWindow({ start, end }, beyond, boundsEnd)
      : zoomBarWindow({ start, end }, index, zoom, boundsEnd, 10, maxBars);
    if (next.start !== start || next.end !== end) {
      const isFit = next.start === fittedWindow.start && next.end === fittedWindow.end;
      setViewWindow(isFit ? null : next);
      // As with the mouse: panning away from the replay cursor stops following it.
      if (isFit || next.end === boundsEnd) setFollowReplay(true);
      else if (zoom === undefined) setFollowReplay(false);
    }
    setHover({ index, y: null });
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const lay = layoutRef.current;
    if (e.button !== 0 || viewWindow == null || !lay || lay.n <= 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      window: { start: lay.start, end: lay.end },
      barWidth: lay.plotW / lay.n,
      moved: false,
    };
  };

  // One pointer position: hover, or pan once a drag crosses the 4px threshold.
  // Reassigned every render so a frame always runs the current handler.
  const applyMoveRef = useRef<(move: PointerMove) => void>(() => undefined);
  applyMoveRef.current = ({ clientX, clientY, pointerId }) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== pointerId) {
      updateHover(clientX, clientY);
      return;
    }
    const dx = clientX - drag.startX;
    if (!drag.moved && Math.abs(dx) < 4) {
      updateHover(clientX, clientY);
      return;
    }
    if (!drag.moved) {
      drag.moved = true;
      setDragging(true);
      setHover(null);
    }
    // Dragging content right reveals older bars; dragging left reveals newer.
    const next = panBarWindow(drag.window, -dx / drag.barWidth, boundsEnd);
    setViewWindow(next);
    if (replayMode) setFollowReplay(next.end === boundsEnd);
  };
  // Moves arrive faster than the screen repaints: apply at most one per frame,
  // the latest. flushSync renders and paints that update within the frame.
  const [pointerMoves] = useState(() =>
    createFrameThrottle<PointerMove>((move) => flushSync(() => applyMoveRef.current(move)), animationFrames),
  );
  useEffect(() => () => pointerMoves.cancel(), [pointerMoves]);

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    // preventDefault belongs to the event itself; the move is applied later.
    const drag = dragRef.current;
    if (drag && drag.pointerId === e.pointerId && (drag.moved || Math.abs(e.clientX - drag.startX) >= 4)) e.preventDefault();
    pointerMoves.schedule({ clientX: e.clientX, clientY: e.clientY, pointerId: e.pointerId });
  };

  const finishPointer = (e: React.PointerEvent<HTMLCanvasElement>, cancelled = false) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    // Apply the gesture's last move before ending it, so a release (or cancel)
    // inside the same frame keeps the final pan position.
    pointerMoves.flush();
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    dragRef.current = null;
    setDragging(false);
    if (cancelled) handleLeave();
    else updateHover(e.clientX, e.clientY);
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    // React/Chromium may register wheel delegation as passive, which makes
    // preventDefault() ineffective and scrolls the whole page while zooming.
    // Bind directly with passive:false so chart zoom exclusively consumes it.
    const handleWheel = (e: WheelEvent) => {
      const lay = layoutRef.current;
      // Without the key the event is left alone, and the page scrolls. A pinch on
      // a touchpad arrives as a wheel with ctrlKey.
      if (!lay || lay.n <= 0 || !(plainWheelZooms || e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      const x = e.clientX - canvas.getBoundingClientRect().left;
      const anchor = barAtX(x, lay.padL, lay.plotW, lay.start, lay.n);
      const next = zoomBarWindow({ start: lay.start, end: lay.end }, anchor, e.deltaY, boundsEnd, 10, maxBars);
      const isFit = next.start === fittedWindow.start && next.end === fittedWindow.end;
      setViewWindow(isFit ? null : next);
      if (isFit) setFollowReplay(true);
      else if (replayMode && next.end === boundsEnd) setFollowReplay(true);
    };
    canvas.addEventListener('wheel', handleWheel, { passive: false });
    return () => canvas.removeEventListener('wheel', handleWheel);
  }, [boundsEnd, replayMode, maxBars, plainWheelZooms, fittedWindow.start, fittedWindow.end]);

  const shown = hover && hover.index >= start && hover.index <= end ? hover : null;
  const readBar = shown?.index ?? end;
  const bar = candles[readBar];
  const digits = layout?.price.digits ?? 2;

  return (
    <div ref={wrapRef} style={{ width: '100%', position: 'relative' }}>
      <canvas
        ref={canvasRef}
        data-testid="candle-canvas"
        role="slider"
        tabIndex={0}
        aria-label="K 線圖讀數位置"
        aria-valuemin={1}
        aria-valuemax={boundsEnd + 1}
        aria-valuenow={readBar + 1}
        aria-valuetext={bar && `${barTimeText(bar.t, barMs)} UTC，開 ${bar.o.toFixed(digits)}，高 ${bar.h.toFixed(digits)}，低 ${bar.l.toFixed(digits)}，收 ${bar.c.toFixed(digits)}`}
        onKeyDown={handleKey}
        onBlur={handleLeave}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={finishPointer}
        onPointerCancel={(e) => finishPointer(e, true)}
        onPointerLeave={() => { if (!dragRef.current) { pointerMoves.cancel(); handleLeave(); } }}
        style={{ width: '100%', height, display: 'block', cursor: dragging ? 'grabbing' : viewWindow != null ? 'grab' : 'crosshair', touchAction: 'none', userSelect: 'none' }}
      />
      {layout && shown && (
        <Crosshair
          layout={layout}
          width={width}
          height={height}
          index={shown.index}
          y={shown.y ?? valueToY(candles[shown.index].c, layout.price.extent, layout.price.top, layout.price.height)}
          timeText={barTimeText(times[shown.index], barMs)}
        />
      )}
      <div style={{ position: 'absolute', top: 8, right: 62, display: 'flex', alignItems: 'center', gap: 5, padding: '2px 4px', background: C.bg, border: `1px solid ${C.grid}`, color: C.label, fontFamily: 'ui-monospace, monospace', fontSize: 10 }}>
        <span data-testid="chart-zoom-status" data-window-start={visibleWindow.start} data-window-end={visibleWindow.end} data-dragging={dragging} aria-live="polite">顯示 {visibleCount} 根</span>
        <button
          type="button"
          data-testid="chart-zoom-reset"
          aria-label="重置圖表縮放"
          title="重置為自動適配"
          disabled={viewWindow == null}
          onClick={() => { setViewWindow(null); setFollowReplay(true); }}
          style={{ padding: '1px 5px', border: `1px solid ${C.axis}`, background: C.surface2, boxShadow: 'none', color: C.label, font: 'inherit', cursor: viewWindow == null ? 'default' : 'pointer' }}
        >
          重置
        </button>
      </div>
    </div>
  );
}

/** Filled triangle marker with a white outline. `apexY` is the point nearest
 *  the candle; 'up' points up (buy, sits below the bar), 'down' points down. */
function drawMarker(ctx: CanvasRenderingContext2D, x: number, apexY: number, dir: 'up' | 'down', color: string, outline: string): void {
  const s = 4; // half base width
  const hgt = 7;
  ctx.beginPath();
  if (dir === 'up') {
    ctx.moveTo(x, apexY);
    ctx.lineTo(x - s, apexY + hgt);
    ctx.lineTo(x + s, apexY + hgt);
  } else {
    ctx.moveTo(x, apexY);
    ctx.lineTo(x - s, apexY - hgt);
    ctx.lineTo(x + s, apexY - hgt);
  }
  ctx.closePath();
  ctx.fillStyle = color;
  ctx.fill();
  ctx.lineWidth = 1;
  ctx.strokeStyle = outline;
  ctx.stroke();
}

/** The latest pointer position waiting for its animation frame. */
interface PointerMove {
  clientX: number;
  clientY: number;
  pointerId: number;
}

/** The bar being read, and the pointer's height over the chart; null when the
 *  keyboard moved there, which reads the bar's close. */
interface HoverPoint {
  index: number;
  y: number | null;
}

function draw(
  canvas: HTMLCanvasElement,
  w: number,
  h: number,
  candles: CoreCandle[],
  series: ChartSeries,
  show: OverlayToggles,
  layout: ChartLayout,
  ticks: TimeTick[],
  marks: TradeMarks,
  splitIndex: number | null,
  upto: number | undefined,
  C: ChartTheme,
): void {
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = C.bg;
  ctx.fillRect(0, 0, w, h);

  // `end` is inclusive; the memoized indicators cover the full series.
  const { padL, padR, plotW, start, end, n, axisTop } = layout;
  const { top: priceTop, height: priceH, extent: ext, digits: priceDigits } = layout.price;

  const { maFast, maSlow, ema: emaArr, bb, rsi: rsiArr } = series;

  const py = (p: number) => valueToY(p, ext, priceTop, priceH);
  const priceLabel = (value: number): string => value.toFixed(priceDigits);
  const xc = (i: number) => barX(layout, i);

  // Bar geometry in the local (visible-window) index space the paint helpers use.
  const bodyW = Math.max(1, (plotW / n) * 0.7);
  const geom: Geom = { x: (i) => xc(start + i), y: py, barWidth: bodyW };
  const visible: Bar[] = [];
  for (let i = start; i <= end; i++) visible.push({ open: candles[i].o, high: candles[i].h, low: candles[i].l, close: candles[i].c });
  /** Full-series indicator -> visible slice, with warm-up NaNs as nulls. */
  const slice = (s: Series | null | undefined): (number | null)[] | null =>
    s ? Array.from({ length: n }, (_, i) => (Number.isFinite(s[start + i]) ? s[start + i] : null)) : null;

  // price grid + right-axis labels, in the range's own decimals rather than
  // paintGrid's default whole numbers.
  ctx.textBaseline = 'middle';
  paintHoldings(ctx, C, visibleSpans(marks.spans, layout), { top: priceTop, bottom: priceTop + priceH });
  paintTimeAxis(ctx, C, ticks.map((tick) => ({ x: xc(tick.index), label: tick.label })), { left: padL, right: padL + plotW, top: priceTop, bottom: axisTop });
  paintGrid(ctx, C, { left: padL, right: padL + plotW, top: priceTop, bottom: priceTop + priceH }, ext.max, ext.min, 4, priceLabel);
  // paintGrid sets this same face inside a save/restore; repeat it so the
  // VOL / RSI / 30 / 70 labels below stay in one type with the price axis.
  ctx.font = AXIS_FONT;

  // candles — `C.style` decides the mark; 'line' / 'area' skins draw no bars at
  // all and render the close series across the whole window instead.
  if (C.style === 'line' || C.style === 'area') paintSeries(ctx, C, visible, geom, priceTop + priceH);
  else paintBars(ctx, C, visible, geom);

  const overlay = (s: Series | null | undefined, color: string, dash?: number[]) => {
    const values = slice(s);
    if (values) paintLine(ctx, C, values, geom, color, dash);
  };

  if (bb) {
    overlay(bb.upper, C.bb);
    overlay(bb.middle, C.bb);
    overlay(bb.lower, C.bb);
  }
  overlay(maFast, C.ma1);
  // The OHLC-bar skin draws both MAs in its two-colour palette, so the design
  // dashes the slow one to keep them apart at a glance.
  overlay(maSlow, C.ma2, C.style === 'bar' ? [5, 3] : undefined);
  overlay(emaArr, C.ema);

  // trade markers: buy ▲ below the low (green), sell ▼ above the high (red)
  for (const lg of marks.legs) {
    if (lg.index < start || lg.index > end) continue;
    const c = candles[lg.index];
    const x = xc(lg.index);
    if (lg.kind === 'buy') drawMarker(ctx, x, py(c.l) + 4, 'up', C.up, C.bg);
    else drawMarker(ctx, x, py(c.h) - 4, 'down', C.down, C.bg);
  }

  // volume strip
  if (layout.volume) {
    const { top: volTop, height: volH, max: maxVol } = layout.volume;
    if (maxVol > 0) {
      // 0.85 for the skin's neutral fill (the design's value); the up/down tint
      // keeps its original 0.5 so it stays a backdrop to the price pane.
      ctx.globalAlpha = show.volUpDown ? 0.5 : 0.85;
      for (let i = start; i <= end; i++) {
        const c = candles[i];
        const bh = (c.v / maxVol) * volH;
        ctx.fillStyle = show.volUpDown ? (c.c >= c.o ? C.up : C.down) : C.vol;
        ctx.fillRect(xc(i) - bodyW / 2, volTop + volH - bh, bodyW, bh);
      }
      ctx.globalAlpha = 1;
    }
    ctx.fillStyle = C.label;
    ctx.fillText('VOL', padL + plotW + 4, volTop + 6);
  }

  // RSI subpanel
  if (layout.rsi && rsiArr) {
    const { top: rsiTop, height: rsiH } = layout.rsi;
    const ry = (v: number) => rsiTop + (1 - v / 100) * rsiH;
    ctx.save();
    ctx.strokeStyle = C.grid;
    ctx.lineWidth = 1;
    // Always dashed, unlike the price grid, which follows the skin's own `dash`:
    // 30/70 are reference levels rather than scale lines, and the design keeps
    // that distinction in every skin.
    ctx.setLineDash([2, 3]);
    for (const g of [30, 70]) {
      const y = ry(g);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + plotW, y);
      ctx.stroke();
    }
    ctx.restore();
    ctx.fillStyle = C.label;
    for (const g of [30, 70]) ctx.fillText(String(g), padL + plotW + 4, ry(g));
    paintLine(ctx, C, Array.from({ length: n }, (_, i) => (Number.isFinite(rsiArr[start + i]) ? rsiArr[start + i] : null)), { ...geom, y: ry }, C.rsi);
    ctx.fillStyle = C.label;
    ctx.fillText('RSI', padL + 2, rsiTop + 6);
  }

  // Last-price tag: a dashed accent rule at the newest VISIBLE close plus a
  // filled tag in the right gutter. `end` is already clipped to the replay
  // cursor, so this reads the price at the cursor and never a future bar —
  // which is also why it is derived from the window rather than candles[last].
  {
    const lastClose = candles[end].c;
    const ly = py(lastClose);
    ctx.save();
    ctx.strokeStyle = C.accent;
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(padL, ly);
    ctx.lineTo(padL + plotW, ly);
    ctx.stroke();
    ctx.restore();
    const tagX = padL + plotW + 2;
    const tagW = padR - 4;
    ctx.fillStyle = C.accent;
    ctx.fillRect(tagX, ly - 8, tagW, 16);
    ctx.fillStyle = C.accentInk;
    ctx.font = AXIS_FONT;
    ctx.textAlign = 'center';
    // Same decimals as the axis labels it sits among.
    ctx.fillText(priceLabel(lastClose), tagX + tagW / 2, ly);
    ctx.textAlign = 'left';
  }

  // Out-of-sample begins at the left edge of its first bar. During replay `end`
  // is the cursor, so the line appears only once that bar has been reached.
  if (splitIndex != null && splitIndex > start && splitIndex <= end) {
    paintSplit(ctx, C, padL + ((splitIndex - start) * plotW) / n, { right: padL + plotW, top: priceTop, bottom: axisTop });
  }

  // replay playhead: draw only when the actual cursor is inside a panned window.
  const playhead = upto == null ? null : Math.max(0, Math.min(candles.length - 1, Math.floor(upto)));
  if (playhead != null && playhead >= start && playhead <= end) {
    const x = xc(playhead);
    ctx.save();
    ctx.strokeStyle = C.accent;
    ctx.globalAlpha = 0.6;
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(x, priceTop);
    ctx.lineTo(x, axisTop);
    ctx.stroke();
    ctx.restore();
  }
}

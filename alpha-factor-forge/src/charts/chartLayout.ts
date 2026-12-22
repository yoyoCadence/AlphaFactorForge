// FEAT-CHART-AXES-001 — where everything on the candle chart sits, computed once
// and read by both the canvas painter and the crosshair on top of it. Pure.

import type { Candle } from '../core/backtest';
import type { ChartSeries, HoldingSpan } from './chartSeries';
import { extentOf, padExtent, priceDecimals, priceGutterWidth, type BarWindow, type Extent } from './scale';

const PAD_L = 6;
const PAD_TOP = 6;
const GAP = 6;
const VOLUME_H = 46;
const RSI_H = 64;
/** Strip under the panes for the time labels. */
export const TIME_AXIS_H = 18;

export interface Pane {
  top: number;
  height: number;
}

export interface ChartLayout {
  padL: number;
  padR: number;
  plotW: number;
  start: number;
  end: number;
  n: number;
  price: Pane & { extent: Extent; digits: number };
  volume: (Pane & { max: number }) | null;
  rsi: Pane | null;
  /** Bottom of the lowest pane and top of the time labels. */
  axisTop: number;
}

export function chartLayout(input: {
  width: number;
  height: number;
  candles: readonly Candle[];
  series: ChartSeries;
  show: { vol: boolean; rsi: boolean };
  window: BarWindow;
}): ChartLayout {
  const { width, height, candles, series, show } = input;
  const { start, end } = input.window;
  const axisTop = height - TIME_AXIS_H;
  const priceH = axisTop - PAD_TOP - (show.vol ? VOLUME_H + GAP : 0) - (show.rsi ? RSI_H + GAP : 0);
  const volumeTop = PAD_TOP + priceH + GAP;
  const rsiTop = (show.vol ? volumeTop + VOLUME_H : PAD_TOP + priceH) + GAP;

  // Price extent over the visible window (candles + overlays).
  const { maFast, maSlow, ema, bb } = series;
  const vals: number[] = [];
  let maxVolume = 0;
  for (let i = start; i <= end; i++) {
    vals.push(candles[i].h, candles[i].l);
    for (const s of [maFast, maSlow, ema, bb?.upper, bb?.lower]) {
      if (s && Number.isFinite(s[i])) vals.push(s[i]);
    }
    maxVolume = Math.max(maxVolume, candles[i].v);
  }
  const extent = padExtent(extentOf(vals), 0.05);
  // CHART-PRECISION-001: the decimals follow the visible price range, and the
  // right gutter follows the label length, so a sub-cent instrument reads as
  // its own prices instead of a column of 0.00. The horizontal layout is
  // therefore derived after the extent.
  const digits = priceDecimals(extent.min, extent.max);
  const padR = priceGutterWidth(Math.max(extent.max.toFixed(digits).length, extent.min.toFixed(digits).length));
  return {
    padL: PAD_L,
    padR,
    plotW: width - PAD_L - padR,
    start,
    end,
    n: end - start + 1,
    price: { top: PAD_TOP, height: priceH, extent, digits },
    volume: show.vol ? { top: volumeTop, height: VOLUME_H, max: maxVolume } : null,
    rsi: show.rsi ? { top: rsiTop, height: RSI_H } : null,
    axisTop,
  };
}

/** Centre of bar `i`. */
export function barX(layout: ChartLayout, i: number): number {
  return layout.padL + ((i - layout.start + 0.5) * layout.plotW) / layout.n;
}

/** Pixel extent of each holding span that reaches into the window, from the
 *  centre of its entry bar to the centre of its exit bar. A span that goes on
 *  past the last visible bar stops there, so replay never shows how long an open
 *  position will last. */
export function visibleSpans(
  spans: readonly HoldingSpan[],
  layout: ChartLayout,
): { x: number; width: number; side: HoldingSpan['side'] }[] {
  const { start, end, padL } = layout;
  return spans.filter((span) => span.to > start && span.from < end && span.to > span.from).map((span) => {
    const x = span.from < start ? padL : barX(layout, span.from);
    const right = span.to > end ? padL + layout.plotW : barX(layout, span.to);
    return { x, width: right - x, side: span.side };
  });
}

/** What the horizontal crosshair reads at `y`, in the units of the pane under
 *  it. Null between panes and outside them, where no value exists. */
export function crosshairValue(layout: ChartLayout, y: number): string | null {
  const within = (pane: Pane | null): pane is Pane => pane != null && y >= pane.top && y <= pane.top + pane.height;
  const share = (pane: Pane) => 1 - (y - pane.top) / pane.height;
  const { price, volume, rsi } = layout;
  if (within(price)) return (price.extent.min + share(price) * (price.extent.max - price.extent.min)).toFixed(price.digits);
  if (volume && within(volume)) return compactAmount(share(volume) * volume.max);
  if (rsi && within(rsi)) return (share(rsi) * 100).toFixed(1);
  return null;
}

/** A volume short enough for the price gutter. */
export function compactAmount(value: number): string {
  for (const [size, suffix] of [[1e12, 'T'], [1e9, 'B'], [1e6, 'M'], [1e3, 'K']] as const) {
    if (value >= size) return `${(value / size).toFixed(2)}${suffix}`;
  }
  return value.toFixed(2);
}

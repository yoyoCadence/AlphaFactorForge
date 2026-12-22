// FEAT-RESULT-VIZ-001 — equity against buy-and-hold, with drawdown below it.
//
// SVG rather than canvas: the chart is static between runs, scales with the
// page, and its lines can be asserted in E2E. All arithmetic is in
// equityCurve.ts. The two panels share the time axis and never a value axis.

import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useTheme } from '../theme/ThemeProvider';
import { fmtTime } from '../services/resultsExplorer';
import { axisPercent, drawIndexes, equityColours, linePath, niceTicks, signedPercent, type EquityCurve } from './equityCurve';
import { barAtX, extentOf, padExtent, valueToY, type Extent } from './scale';

const RETURN_TOP = 8;
const RETURN_H = 132;
const DRAWDOWN_TOP = RETURN_TOP + RETURN_H + 16;
const DRAWDOWN_H = 48;
const HEIGHT = DRAWDOWN_TOP + DRAWDOWN_H + 18;
const PAD_R = 6;
/** Room the 樣本外 label needs to the right of the split. */
const SPLIT_LABEL_W = 48;

function tickStep(ticks: number[]): number {
  return ticks.length > 1 ? ticks[1] - ticks[0] : 0;
}

export interface EquityChartProps {
  curve: EquityCurve;
  /** First out-of-sample bar, or null when the run had no holdout. */
  splitIndex: number | null;
}

export function EquityChart({ curve, splitIndex }: EquityChartProps): React.ReactElement {
  const t = useTheme();
  const C = t.chart;
  const colour = equityColours(t);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [picked, setPicked] = useState<number | null>(null);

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
  // A new run must not open on the bar that was being read in the old one.
  useEffect(() => setPicked(null), [curve]);

  const n = curve.times.length;
  const plot = useMemo(() => {
    if (n === 0 || width <= 0) return null;
    const returns: Extent = padExtent(extentOf([0, ...curve.strategy, ...curve.buyHold]), 0.06);
    const worst = curve.drawdown.reduce((low, value) => Math.min(low, value), 0);
    const falls: Extent = { min: worst < 0 ? worst * 1.08 : -0.01, max: 0 };
    const returnTicks = niceTicks(returns.min, returns.max, 4);
    const fallTicks = niceTicks(falls.min, 0, 2);
    const returnLabels = returnTicks.map((v) => axisPercent(v, tickStep(returnTicks)));
    const fallLabels = fallTicks.map((v) => axisPercent(v, tickStep(fallTicks)));
    const longest = Math.max(...[...returnLabels, ...fallLabels].map((label) => label.length));
    const padL = Math.ceil(longest * 5.8 + 8);
    const plotW = Math.max(1, width - padL - PAD_R);
    const x = (i: number) => padL + ((i + 0.5) * plotW) / n;
    const yReturn = (v: number) => valueToY(v, returns, RETURN_TOP, RETURN_H);
    const yFall = (v: number) => valueToY(v, falls, DRAWDOWN_TOP, DRAWDOWN_H);
    const line = (values: number[], y: (v: number) => number) =>
      linePath(drawIndexes(values, plotW), x, (i) => y(values[i]));
    const fall = line(curve.drawdown, yFall);
    return {
      padL, plotW, x, yReturn, yFall,
      returnTicks: returnTicks.map((v, k) => ({ y: yReturn(v), label: returnLabels[k], zero: v === 0 })),
      fallTicks: fallTicks.map((v, k) => ({ y: yFall(v), label: fallLabels[k], zero: v === 0 })),
      strategy: line(curve.strategy, yReturn),
      buyHold: line(curve.buyHold, yReturn),
      fall,
      fallArea: `${fall}L${x(n - 1).toFixed(2)},${yFall(0)}L${x(0).toFixed(2)},${yFall(0)}Z`,
    };
  }, [curve, n, width]);

  const shown = picked != null && picked < n ? picked : n - 1;
  const pick = (index: number) => setPicked(Math.max(0, Math.min(n - 1, index)));
  const onKeyDown = (e: React.KeyboardEvent) => {
    const jump = e.shiftKey ? Math.max(1, Math.round(n / 20)) : 1;
    const next = { ArrowLeft: shown - jump, ArrowRight: shown + jump, Home: 0, End: n - 1 }[e.key];
    if (next === undefined) return;
    e.preventDefault(); // the arrow keys would also scroll the page
    pick(next);
  };

  if (n === 0) return <div ref={wrapRef} />;

  const outOfSample = splitIndex != null && shown >= splitIndex;
  const readout: { key: string; label: string; colour: string; width: number; value: string }[] = [
    { key: 'strategy', label: '策略', colour: colour.strategy, width: 2, value: signedPercent(curve.strategy[shown]) },
    { key: 'buyhold', label: '買進持有', colour: colour.buyHold, width: 1.25, value: signedPercent(curve.buyHold[shown]) },
    { key: 'drawdown', label: '回撤', colour: colour.drawdown, width: 1.25, value: signedPercent(curve.drawdown[shown]) },
  ];
  const when = `${picked == null ? '期末 ' : ''}${fmtTime(curve.times[shown])} UTC${outOfSample ? ' · 樣本外' : ''}`;
  const axisText = { fontFamily: t.font.mono, fontSize: 9.5, fill: C.label } as const;
  const splitX = plot && splitIndex != null && splitIndex > 0 && splitIndex < n
    ? plot.padL + (splitIndex * plot.plotW) / n
    : null;
  const splitLabelFits = plot != null && splitX != null && splitX + SPLIT_LABEL_W < plot.padL + plot.plotW;

  return (
    <div>
      <div data-testid="equity-readout" style={{ display: 'flex', flexWrap: 'wrap', gap: '2px 12px', fontFamily: t.font.mono, fontSize: 11, marginBottom: 4 }}>
        {readout.map((item) => (
          <span key={item.key} data-testid={`equity-${item.key}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <svg width={14} height={8} aria-hidden="true">
              <line x1={0} x2={14} y1={4} y2={4} stroke={item.colour} strokeWidth={item.width} />
            </svg>
            <span style={{ color: t.color.muted }}>{item.label}</span>
            <strong style={{ color: t.color.ink }}>{item.value}</strong>
          </span>
        ))}
        <span data-testid="equity-when" style={{ color: t.color.muted }}>{when}</span>
      </div>
      <div
        ref={wrapRef}
        data-testid="equity-chart"
        role="slider"
        tabIndex={0}
        aria-label="權益曲線讀數位置"
        aria-valuemin={1}
        aria-valuemax={n}
        aria-valuenow={shown + 1}
        aria-valuetext={`${when}，${readout.map((item) => `${item.label} ${item.value}`).join('，')}`}
        onKeyDown={onKeyDown}
        onPointerMove={(e) => {
          if (plot) pick(barAtX(e.clientX - e.currentTarget.getBoundingClientRect().left, plot.padL, plot.plotW, 0, n));
        }}
        onPointerLeave={() => setPicked(null)}
        style={{ height: HEIGHT, background: C.bg }}
      >
        {plot && (
          <svg width={width} height={HEIGHT} aria-hidden="true" style={{ display: 'block' }}>
            {[...plot.returnTicks, ...plot.fallTicks].map((tick, k) => (
              <g key={k}>
                <line x1={plot.padL} x2={plot.padL + plot.plotW} y1={tick.y} y2={tick.y} stroke={tick.zero ? C.axis : C.grid} />
                <text x={plot.padL - 5} y={tick.y + 3} textAnchor="end" {...axisText}>{tick.label}</text>
              </g>
            ))}
            {splitX != null && (
              <g data-testid="equity-split">
                <line x1={splitX} x2={splitX} y1={RETURN_TOP} y2={DRAWDOWN_TOP + DRAWDOWN_H} stroke={C.label} strokeDasharray="6 4" />
                <text x={splitX + (splitLabelFits ? 5 : -5)} y={RETURN_TOP + 9} textAnchor={splitLabelFits ? 'start' : 'end'} {...axisText}>
                  樣本外 →
                </text>
              </g>
            )}
            <path data-testid="equity-line-buyhold" d={plot.buyHold} fill="none" stroke={colour.buyHold} strokeWidth={1.25} strokeLinejoin="round" />
            <path data-testid="equity-line-strategy" d={plot.strategy} fill="none" stroke={colour.strategy} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
            <path d={plot.fallArea} fill={colour.drawdown} fillOpacity={0.14} />
            <path data-testid="equity-line-drawdown" d={plot.fall} fill="none" stroke={colour.drawdown} strokeWidth={1.25} strokeLinejoin="round" />
            {picked != null && (
              <g>
                <line x1={plot.x(shown)} x2={plot.x(shown)} y1={RETURN_TOP} y2={DRAWDOWN_TOP + DRAWDOWN_H} stroke={C.label} />
                <circle cx={plot.x(shown)} cy={plot.yReturn(curve.buyHold[shown])} r={4} fill={colour.buyHold} stroke={C.bg} strokeWidth={2} />
                <circle cx={plot.x(shown)} cy={plot.yReturn(curve.strategy[shown])} r={4} fill={colour.strategy} stroke={C.bg} strokeWidth={2} />
                <circle cx={plot.x(shown)} cy={plot.yFall(curve.drawdown[shown])} r={4} fill={colour.drawdown} stroke={C.bg} strokeWidth={2} />
              </g>
            )}
            <text x={plot.padL} y={HEIGHT - 5} {...axisText}>{fmtTime(curve.times[0]).slice(0, 10)}</text>
            <text x={plot.padL + plot.plotW} y={HEIGHT - 5} textAnchor="end" {...axisText}>{fmtTime(curve.times[n - 1]).slice(0, 10)}</text>
          </svg>
        )}
      </div>
    </div>
  );
}

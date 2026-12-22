// FEAT-CHART-AXES-001 — the guides and value labels under the pointer. Drawn
// over the canvas, so moving the pointer never repaints the bars.

import React from 'react';
import { useTheme } from '../theme/ThemeProvider';
import { barX, crosshairValue, type ChartLayout } from './chartLayout';
import { AXIS_CHAR_WIDTH } from './timeAxis';

const TAG_H = 16;

export interface CrosshairProps {
  layout: ChartLayout;
  width: number;
  height: number;
  index: number;
  /** Pointer height over the chart. */
  y: number;
  timeText: string;
}

export function Crosshair({ layout, width, height, index, y, timeText }: CrosshairProps): React.ReactElement {
  const C = useTheme().chart;
  const x = barX(layout, index);
  const right = layout.padL + layout.plotW;
  const value = crosshairValue(layout, y);
  const timeW = timeText.length * AXIS_CHAR_WIDTH + 10;
  const timeX = Math.max(0, Math.min(width - timeW, x - timeW / 2));
  const line = { stroke: C.label, strokeOpacity: 0.85, strokeDasharray: '2 2' } as const;
  const text = { fill: C.bg, fontFamily: "'IBM Plex Mono', monospace", fontSize: 9, textAnchor: 'middle', dominantBaseline: 'central' } as const;
  return (
    <svg data-testid="chart-crosshair" width={width} height={height} aria-hidden="true" style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
      <line x1={x} x2={x} y1={layout.price.top} y2={layout.axisTop} {...line} />
      {value !== null && (
        <>
          <line x1={layout.padL} x2={right} y1={y} y2={y} {...line} />
          <rect x={right + 2} y={y - TAG_H / 2} width={layout.padR - 4} height={TAG_H} fill={C.label} />
          <text data-testid="crosshair-value" x={right + layout.padR / 2} y={y} {...text}>{value}</text>
        </>
      )}
      <rect x={timeX} y={layout.axisTop + 1} width={timeW} height={TAG_H} fill={C.label} />
      <text data-testid="crosshair-time" x={timeX + timeW / 2} y={layout.axisTop + 1 + TAG_H / 2} {...text}>{timeText}</text>
    </svg>
  );
}

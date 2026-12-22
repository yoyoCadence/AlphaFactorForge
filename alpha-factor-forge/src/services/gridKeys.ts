// A11Y-SEMANTICS-001 — where a key moves the focus inside a grid of cells. Pure.

export interface GridCell {
  row: number;
  col: number;
}

/** The cell a key moves to, or null when the key is not a grid key. Moving past
 *  an edge stays on it; Home and End go to the ends of the row. */
export function gridMove(key: string, from: GridCell, rows: number, cols: number): GridCell | null {
  const { row, col } = from;
  const to = {
    ArrowUp: { row: row - 1, col },
    ArrowDown: { row: row + 1, col },
    ArrowLeft: { row, col: col - 1 },
    ArrowRight: { row, col: col + 1 },
    Home: { row, col: 0 },
    End: { row, col: cols - 1 },
  }[key];
  if (!to) return null;
  const clamp = (value: number, count: number) => Math.max(0, Math.min(count - 1, value));
  return { row: clamp(to.row, rows), col: clamp(to.col, cols) };
}

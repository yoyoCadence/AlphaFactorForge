import { describe, expect, it } from 'vitest';
import { gridMove } from './gridKeys';

describe('gridMove', () => {
  const from = { row: 1, col: 2 };
  it.each([
    ['ArrowUp', { row: 0, col: 2 }],
    ['ArrowDown', { row: 2, col: 2 }],
    ['ArrowLeft', { row: 1, col: 1 }],
    ['ArrowRight', { row: 1, col: 3 }],
    ['Home', { row: 1, col: 0 }],
    ['End', { row: 1, col: 4 }],
  ])('%s', (key, to) => {
    expect(gridMove(key, from, 3, 5)).toEqual(to);
  });
  it('stays on the edge', () => {
    expect(gridMove('ArrowUp', { row: 0, col: 0 }, 3, 5)).toEqual({ row: 0, col: 0 });
    expect(gridMove('ArrowLeft', { row: 0, col: 0 }, 3, 5)).toEqual({ row: 0, col: 0 });
    expect(gridMove('ArrowDown', { row: 2, col: 4 }, 3, 5)).toEqual({ row: 2, col: 4 });
    expect(gridMove('ArrowRight', { row: 2, col: 4 }, 3, 5)).toEqual({ row: 2, col: 4 });
  });
  it('leaves other keys alone', () => {
    expect(gridMove('Tab', from, 3, 5)).toBeNull();
    expect(gridMove('a', from, 3, 5)).toBeNull();
  });
});

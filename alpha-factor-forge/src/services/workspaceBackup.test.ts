import { describe, expect, it } from 'vitest';
import { describeBackup } from './workspaceBackup';

describe('describeBackup', () => {
  const made = { path: 'C:\\Users\\me\\Downloads\\b', bytes: 97_450_000, notIncluded: [] as string[] };

  it('says where it is and how large', () => {
    expect(describeBackup(made)).toBe('已備份並檢查過（97.5 MB）：C:\\Users\\me\\Downloads\\b');
  });

  it('names what was left out, a long list with its number', () => {
    expect(describeBackup({ ...made, notIncluded: ['a', 'b', 'c'] })).toMatch(/沒有備份：a、b、c$/);
    expect(describeBackup({ ...made, notIncluded: ['a', 'b', 'c', 'd'] })).toMatch(/沒有備份：a、b、c 等 4 項$/);
  });
});

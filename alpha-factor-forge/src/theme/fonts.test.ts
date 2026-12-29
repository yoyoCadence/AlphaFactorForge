import { describe, expect, it } from 'vitest';
import CSS from '../assets/fonts/fonts.css?raw';
import LICENSES from '../assets/fonts/LICENSES.txt?raw';
import { inRanges, isChinese, nonAsciiCodePoints, parseUnicodeRange, type CodePointRange } from './fontRanges';
import { SKIN_ORDER, THEMES } from './theme';

// FONT-OFFLINE-001: the desktop app blocks every web font, so a skin only looks
// as designed when its fonts ship with the app. `npm run fonts` writes them.

const SOURCES = import.meta.glob<string>(['../**/*.{ts,tsx}', '!../**/*.test.{ts,tsx}'], { query: '?raw', import: 'default', eager: true });
const FILES = Object.keys(import.meta.glob('../assets/fonts/**/*.woff2'));

const faces = [...CSS.matchAll(/@font-face \{([^}]*)\}/g)].map(([, body]) => {
  const value = (name: string) => new RegExp(`${name}: ([^;]+);`).exec(body)?.[1];
  const range = value('unicode-range');
  return {
    family: value('font-family')!.replace(/'/g, ''),
    weights: value('font-weight')!.split(' ').map(Number),
    url: /url\('\.\/([^']+)'\)/.exec(body)![1],
    ranges: range === undefined ? null : parseUnicodeRange(range),
  };
});
const families = new Set(faces.map(({ family }) => family));
const SYSTEM = ['system-ui', 'sans-serif', 'serif', 'monospace', 'ui-monospace'];
const stack = (font: string) => font.split(',').map((name) => name.replace(/'/g, '')).filter((name) => !SYSTEM.includes(name));

describe('bundled fonts', () => {
  it('are the files on disk, no more and no fewer', () => {
    expect(faces.map(({ url }) => `../assets/fonts/${url}`).sort()).toEqual([...FILES].sort());
  });

  it('include every font a skin names, and no other', () => {
    const named = new Set(SKIN_ORDER.flatMap((id) => [...stack(THEMES[id].font.sans), ...stack(THEMES[id].font.mono)]));
    expect([...families].sort()).toEqual([...named].sort());
  });

  it('have their licence beside them', () => {
    for (const family of families) expect(LICENSES).toContain(`\n${family}\n  `);
    expect(LICENSES).toContain('SIL OPEN FONT LICENSE Version 1.1');
  });

  it('cover the Chinese text of the interface in every weight (else run `npm run fonts`)', () => {
    const text = nonAsciiCodePoints(Object.values(SOURCES)).filter(isChinese);
    expect(text.length).toBeGreaterThan(600);
    const chinese = new Map<string, CodePointRange[]>();
    for (const { family, weights, ranges } of faces) {
      if (ranges?.some(([from]) => from >= 0x4e00 && from <= 0x9fff)) {
        const key = `${family} ${weights[0]}`;
        chinese.set(key, [...(chinese.get(key) ?? []), ...ranges]);
      }
    }
    for (const id of SKIN_ORDER) {
      expect(stack(THEMES[id].font.sans).some((family) => [...chinese.keys()].some((key) => key.startsWith(`${family} `))), id).toBe(true);
    }
    for (const [key, ranges] of chinese) {
      expect(String.fromCodePoint(...text.filter((code) => !inRanges(code, ranges))), key).toBe('');
    }
  });
});

describe('unicode-range', () => {
  it('reads single characters and ranges, and refuses anything else', () => {
    expect(parseUnicodeRange('U+0-ff, U+4E00,U+131')).toEqual([[0, 0xff], [0x4e00, 0x4e00], [0x131, 0x131]]);
    for (const bad of ['', 'U+4??', '4E00', 'U+1-']) expect(() => parseUnicodeRange(bad), bad).toThrow(/not a unicode-range/);
  });
});

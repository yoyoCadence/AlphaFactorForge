// Which characters the bundled fonts cover (FONT-OFFLINE-001). Used by
// scripts/bundle-fonts.ts, which picks the font files, and by the test that
// checks them. The app itself does not import it.

export type CodePointRange = readonly [from: number, to: number];

/** Reads the value of a CSS `unicode-range`. */
export function parseUnicodeRange(text: string): CodePointRange[] {
  return text.split(',').map((part) => {
    const [, from, to] = /^\s*U\+([0-9a-f]+)(?:-([0-9a-f]+))?\s*$/i.exec(part) ?? [];
    if (from === undefined) throw new Error(`not a unicode-range: ${JSON.stringify(part)}`);
    return [parseInt(from, 16), parseInt(to ?? from, 16)] as const;
  });
}

export const inRanges = (code: number, ranges: readonly CodePointRange[]): boolean =>
  ranges.some(([from, to]) => code >= from && code <= to);

/** Every character of the given sources outside ASCII, as code points. Comments
 *  count too: that only adds characters, and needs no parser. */
export function nonAsciiCodePoints(sources: readonly string[]): number[] {
  const found = new Set<number>();
  for (const source of sources) for (const char of source) if (char > '\x7f') found.add(char.codePointAt(0)!);
  return [...found].sort((a, b) => a - b);
}

/** Chinese characters, and the punctuation and full-width forms set with them. */
export const isChinese = (code: number): boolean =>
  (code >= 0x3001 && code <= 0x3011) || (code >= 0x3400 && code <= 0x9fff) || (code >= 0xff01 && code <= 0xff5e);

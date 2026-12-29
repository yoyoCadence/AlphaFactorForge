// Writes src/assets/fonts: the font files the app ships, their @font-face rules
// and their licences (FONT-OFFLINE-001). Run `npm run fonts` when the test
// src/theme/fonts.test.ts reports characters that the fonts do not cover, or to
// add a family. It downloads about 115 MB from the npm registry.
//
// The files are the published ones, byte for byte: each package is pinned by
// its version and checksum. Google splits a font into parts, the most frequent
// Chinese characters together. The parts that hold a character of the interface
// are taken, which also covers most characters a user types; a rare one falls
// back to a system font. IBM reserves the name "Plex" for unmodified files, so
// those two families come whole from IBM.

import { createHash } from 'node:crypto';
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';
import { gunzipSync } from 'node:zlib';

import { inRanges, nonAsciiCodePoints, parseUnicodeRange } from '../src/theme/fontRanges';

interface Family {
  /** The name the skins use (theme.ts). */
  name: string;
  /** From the name table of the font files. */
  copyright: string;
  package: string;
  version: string;
  integrity: string;
  /** One file per weight; a package of variable fonts has one file for all. */
  weights?: number[];
}

const FAMILIES: Family[] = [
  {
    name: 'IBM Plex Sans',
    copyright: 'Copyright © 2017 IBM Corp. with Reserved Font Name "Plex"',
    package: '@ibm/plex-sans', version: '2.0.0',
    integrity: 'sha512-iGvuyYd1nBw5ojlspC+uMKvQNd1rlbPR4LX9bzn6KsnXULPemANYmHyZPlrDGDBWaJb84crU/A4rNoH5dl3/Wg==',
    weights: [400, 500, 600, 700],
  },
  {
    name: 'IBM Plex Mono',
    copyright: 'Copyright © 2017 IBM Corp. with Reserved Font Name "Plex"',
    package: '@ibm/plex-mono', version: '2.5.0',
    integrity: 'sha512-STBJIPxPomOYPmBMO7z5TKPJUotAF9u3gAUumTqVgwgrAO+K4FRNh0MlhsoJjKhJKsMbBJR10/bk4inkj/wc1w==',
    weights: [400, 500, 600, 700],
  },
  {
    name: 'JetBrains Mono',
    copyright: 'Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono)',
    package: '@fontsource-variable/jetbrains-mono', version: '5.3.1',
    integrity: 'sha512-vMT6GZLekHGSS+WxmiIcIiA7rStudDPKVMNezDVonS/8cVB12vyF0bhGAHWWBJuTq4c8VYf36/N+eMLhlPsQBg==',
  },
  {
    name: 'Space Grotesk',
    copyright: 'Copyright 2020 The Space Grotesk Project Authors (https://github.com/floriankarsten/space-grotesk)',
    package: '@fontsource-variable/space-grotesk', version: '5.3.1',
    integrity: 'sha512-GhwnT6YFaclGwj/9pICM7l1TIXxlV1SH4m2hc0dFkkrmonervA/Hl88sMblYVYMFxfDVLaUQ7Hr4xw8lqM4+Dg==',
  },
  {
    name: 'Manrope',
    copyright: 'Copyright 2019 The Manrope Project Authors (https://github.com/googlefonts/manrope)',
    package: '@fontsource-variable/manrope', version: '5.3.2',
    integrity: 'sha512-j5bkPIJfdCdwLbeqxTn+/eCWEA5MYDC47nQTQI55OaXT6JfjjeHZpSkFpVsEVHaZC9DU63RITWnw0UDoro6raw==',
  },
  {
    name: 'Barlow Semi Condensed',
    copyright: 'Copyright 2017 The Barlow Project Authors (https://github.com/jpt/barlow)',
    package: '@fontsource/barlow-semi-condensed', version: '5.3.1',
    integrity: 'sha512-Yhp9eZeIW1jqcDDjxipJgK6PoVu0yk80TJbQQR45NEdJny9A9EanULALvAQoh3IKKk/67HTUDkFVl63QHZh89A==',
    weights: [400, 500, 600, 700],
  },
  {
    name: 'Spectral',
    copyright: 'Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral)',
    package: '@fontsource/spectral', version: '5.3.1',
    integrity: 'sha512-WPB3I9NPvcM3JtgF7n06qC5G1xjC7DzeWHjVNSiTLZcgiO40ukGPupVPAerTYYTEM6/lPpKSD+8ate4TKsJHNw==',
    weights: [400, 600, 700],
  },
  {
    name: 'Archivo',
    copyright: 'Copyright 2020 The Archivo Project Authors (https://github.com/Omnibus-Type/Archivo)',
    package: '@fontsource-variable/archivo', version: '5.3.1',
    integrity: 'sha512-kslyKExv7f1/M2puYDcNKh7cqWIBkkjKguP4cX2luuXuAW4Ogzz9DFvm6g8p92sozdTBUaxum0KNyrLvZt+DYg==',
  },
  {
    name: 'Space Mono',
    copyright: 'Copyright 2016 The Space Mono Project Authors (https://github.com/googlefonts/spacemono)',
    package: '@fontsource/space-mono', version: '5.3.1',
    integrity: 'sha512-9GvOsaKXmry6gyltiNRn9fziPrYSHnAL6icqdl5KSujwjFFLaaaBjjSpZHg93LLYeoO9CQTTGpq+BH/bTmifDw==',
    weights: [400, 700],
  },
  {
    name: 'Jost',
    copyright: 'Copyright 2020 The Jost Project Authors (https://github.com/indestructible-type/Jost)',
    package: '@fontsource-variable/jost', version: '5.3.1',
    integrity: 'sha512-G0jKj36J7k8vSCp+akdgGceSJBe8bRifYdB620zScwvh9YU1hdlFa3CSRVQ8LmMhdsCy+MRZWB3X8eyf+wvCaw==',
  },
  {
    name: 'Sora',
    copyright: 'Copyright 2019 The Sora Project Authors (https://github.com/sora-xor/sora-font)',
    package: '@fontsource-variable/sora', version: '5.3.1',
    integrity: 'sha512-51uJPQjPEb8Laes5+iVksx/Zv4sLPbhkF+/d6W8AlD+bsdsEQIROdCd6o9Blt3RVxwtiUup3BdoJjjVips5LGA==',
  },
  {
    name: 'Noto Sans TC',
    copyright: '(c) 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name \'Source\'.',
    package: '@fontsource-variable/noto-sans-tc', version: '5.3.2',
    integrity: 'sha512-aNag5M9caPp/WveA3mzC3fjGBDDPoQmV20lDEk9QuXqEb9q7iEyVM095J2RZ8tyagcJVPfShAyKeOHbeljQVBw==',
  },
  {
    name: 'Noto Serif TC',
    copyright: '(c) 2017-2024 Adobe (http://www.adobe.com/).',
    package: '@fontsource-variable/noto-serif-tc', version: '5.3.2',
    integrity: 'sha512-EVY1QSgrn61maJPoMMbCviUCO4UbfH50DvVofRTAi/XJ/gFDGewwU4R8nqZ5sapTt4dvyynguJRJykK2Jtuzsg==',
  },
  {
    name: 'LXGW WenKai TC',
    copyright: 'Copyright 2024 The LXGW WenKai Project Authors (https://github.com/lxgw/LxgwWenkaiTC)',
    package: '@fontsource/lxgw-wenkai-tc', version: '5.3.2',
    integrity: 'sha512-pw2+iCz07MZ2cTu3PCxu9JsQEePlSYbggf4VG7akZHfu/SW9ohWnym+mqFrVqHgfXxs5hxZ4OBOIRNtK4WLZjQ==',
    weights: [400, 700],
  },
  {
    name: 'Chiron Hei HK',
    copyright: 'Copyright 2025 The Chiron Hei HK Project Authors (https://github.com/chiron-fonts/chiron-hei-hk)',
    package: '@fontsource-variable/chiron-hei-hk', version: '5.3.3',
    integrity: 'sha512-A5YzxfwShqQW7mOHaFe3P7AMfEpuheu386XWLlcNF69PYLMHU9J1/910Ni6Ll4Ii7mxnwYmo97fjbQD0u8iACA==',
  },
  {
    name: 'Chiron Sung HK',
    copyright: 'Copyright 2025 The Chiron Sung HK Project Authors (https://github.com/chiron-fonts/chiron-sung-hk)',
    package: '@fontsource-variable/chiron-sung-hk', version: '5.3.2',
    integrity: 'sha512-aitxm0eYnK/C1wJ5xoDtGcd9h76J7/9QLfeuoiCwZhdpkbwqhl8s14KNZAUB/4i+bcuB8C3zhJfVSpkmkNZU/A==',
  },
  {
    name: 'Chiron GoRound TC',
    copyright: 'Copyright 2025 The Chiron GoRound TC Project Authors (https://github.com/chiron-fonts/chiron-go-round-tc)',
    package: '@fontsource-variable/chiron-goround-tc', version: '5.3.2',
    integrity: 'sha512-7dBvtAmv33jX74zD7rBJla9cMQ9u4Xd4dSdNOv8UiRXJNK0yKAwLd2T+eZ/koXN+Yg+nqqDyx8P1IuAMtBmIhA==',
  },
  {
    name: 'Iansui',
    copyright: 'Copyright 2025 The Iansui Project Authors (https://github.com/ButTaiwan/iansui)',
    package: '@fontsource/iansui', version: '5.3.2',
    integrity: 'sha512-H/XGePOnPE4Xu29xvu3WP3uca4JVNqWn1ODhzAKWI4KsR5LNpfyyJ5fAyaHyuLJX8meE2dpJ4RrxxAxvm9nUZg==',
    weights: [400],
  },
  {
    name: 'Noto Sans HK',
    copyright: '(c) 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name \'Source\'.',
    package: '@fontsource-variable/noto-sans-hk', version: '5.3.2',
    integrity: 'sha512-eNJrzT6JMsJb2eCGBeuLFRqN2ahNCMF7bjzJF1s7cDn8Lz5hNuRZbYXquEiIkLt68QDD57SLOoDEP9dhqvyHOw==',
  },
  {
    name: 'Huninn',
    copyright: 'Copyright 2025 The Huninn Project Authors (https://github.com/justfont/Huninn)',
    package: '@fontsource/huninn', version: '5.3.2',
    integrity: 'sha512-kC7XjE2sDfqI7CIMogwK/7FE0rfnji3zlluce3qBU5VQ+cYL09cgeux9ECCzeWFNKDyMB/+DXthNzHpPEdSEvQ==',
    weights: [400],
  },
];

const outDir = resolve(process.cwd(), 'src/assets/fonts');
const IBM_WEIGHTS: Record<number, string> = { 400: 'Regular', 500: 'Medium', 600: 'SemiBold', 700: 'Bold' };

/** The files of a package, by their path in it. */
async function download({ package: name, version, integrity }: Family): Promise<Map<string, Buffer>> {
  const url = `https://registry.npmjs.org/${name}/-/${basename(name)}-${version}.tgz`;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const archive = Buffer.from(await response.arrayBuffer());
  const actual = `sha512-${createHash('sha512').update(archive).digest('base64')}`;
  if (actual !== integrity) throw new Error(`${name}@${version}: checksum ${actual}, expected ${integrity}`);
  const tar = gunzipSync(archive);
  const files = new Map<string, Buffer>();
  const text = (from: number, length: number) => tar.toString('utf8', from, from + length).replace(/\0.*$/s, '');
  for (let at = 0; at + 512 <= tar.length && tar[at] !== 0;) {
    const size = parseInt(text(at + 124, 12), 8);
    if (text(at + 156, 1) === '0') files.set(text(at, 100).replace(/^package\//, ''), tar.subarray(at + 512, at + 512 + size));
    at += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

function file(files: Map<string, Buffer>, path: string, family: Family): Buffer {
  const content = files.get(path);
  if (!content) throw new Error(`${family.package}@${family.version} has no ${path}`);
  return content;
}

async function sourceTexts(dir: string): Promise<string[]> {
  const entries = await readdir(dir, { recursive: true });
  return Promise.all(entries.filter((path) => /\.tsx?$/.test(path) && !path.includes('.test.'))
    .map((path) => readFile(join(dir, path), 'utf8')));
}

const characters = nonAsciiCodePoints(await sourceTexts(resolve(process.cwd(), 'src')));
const rules: string[] = [];
let bytes = 0;
let licence = '';

await rm(outDir, { recursive: true, force: true });
for (const family of FAMILIES) {
  const files = await download(family);
  const dir = family.name.toLowerCase().replace(/ /g, '-');
  await mkdir(join(outDir, dir), { recursive: true });
  const add = async (path: string, weight: string, range?: string) => {
    const content = file(files, path, family);
    bytes += content.length;
    await writeFile(join(outDir, dir, basename(path)), content);
    rules.push([
      '@font-face {',
      `  font-family: '${family.name}';`,
      `  font-weight: ${weight};`,
      '  font-display: swap;',
      `  src: url('./${dir}/${basename(path)}') format('woff2');`,
      ...(range === undefined ? [] : [`  unicode-range: ${range};`]),
      '}',
    ].join('\n'));
  };

  if (family.package.startsWith('@ibm/')) {
    for (const weight of family.weights!) {
      await add(`fonts/complete/woff2/${family.name.replace(/ /g, '')}-${IBM_WEIGHTS[weight]}.woff2`, String(weight));
    }
  } else {
    const slug = basename(family.package);
    // The same text in every package, below the copyright line.
    licence ||= file(files, 'LICENSE', family).toString('utf8').replace(/^[\s\S]*?(?=^-{10,}$)/m, '');
    const parts = JSON.parse(file(files, 'unicode.json', family).toString('utf8')) as Record<string, string>;
    const [axis] = Object.entries((JSON.parse(file(files, 'metadata.json', family).toString('utf8')) as {
      variable?: Record<string, { min: string; max: string }> | false;
    }).variable || {}).filter(([name]) => name === 'wght');
    // The parts of a Chinese font have numbers. Its named parts (latin, ...) are
    // left out, because every skin puts a Latin font before the Chinese one.
    const chinese = Object.keys(parts).some((key) => key.startsWith('['));
    for (const [key, range] of Object.entries(parts)) {
      if (chinese && !key.startsWith('[')) continue;
      const ranges = parseUnicodeRange(range);
      if (key !== 'latin' && !characters.some((code) => inRanges(code, ranges))) continue;
      const part = key.replace(/[[\]]/g, '');
      if (family.weights) for (const weight of family.weights) await add(`files/${slug}-${part}-${weight}-normal.woff2`, String(weight), range);
      else await add(`files/${slug}-${part}-wght-normal.woff2`, `${axis[1].min} ${axis[1].max}`, range);
    }
  }
  if ((JSON.parse(file(files, 'package.json', family).toString('utf8')) as { license: string }).license !== 'OFL-1.1') {
    throw new Error(`${family.package} is not under OFL-1.1`);
  }
  console.log(`${family.name}: ${(await readdir(join(outDir, dir))).length} files`);
}

await writeFile(join(outDir, 'fonts.css'), `/* Written by scripts/bundle-fonts.ts (npm run fonts). Do not edit. */\n\n${rules.join('\n\n')}\n`);
await writeFile(join(outDir, 'LICENSES.txt'), [
  'AlphaFactorForge ships the fonts below, unmodified, under the SIL Open Font License 1.1, which follows the list.',
  '',
  ...FAMILIES.flatMap(({ name, copyright, package: source, version }) => [name, `  ${copyright}`, `  From the npm package ${source}@${version}`, '']),
  licence.trim(),
  '',
].join('\n'));
console.log(`${rules.length} files, ${(bytes / 1e6).toFixed(1)} MB`);

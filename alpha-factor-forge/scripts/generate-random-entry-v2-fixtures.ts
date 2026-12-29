import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';

import { canonicalizeFixtureSource } from '../src/parity/indicatorFixture';
import { buildRandomEntryV2ParityFixture } from '../src/parity/randomEntryV2Fixture';

const projectRoot = process.cwd();
const sources = {
  generator: 'src/parity/randomEntryV2Fixture.ts',
  randomEntryV2: 'src/services/randomEntryV2.ts',
  gate: 'src/services/gate.ts',
  backtest: 'src/core/backtest/index.ts',
  backtestRunner: 'src/services/backtestRunner.ts',
  sampleData: 'src/services/sampleData.ts',
} as const;
const outputPath = resolve(projectRoot, 'fixtures/rs-core/random-entry-v2.json');

async function sourceHash(relativePath: string): Promise<string> {
  const contents = canonicalizeFixtureSource(
    await readFile(resolve(projectRoot, relativePath), 'utf8'),
  );
  return `sha256:${createHash('sha256').update(contents).digest('hex')}`;
}

const hashes = {} as Record<keyof typeof sources, string>;
for (const [key, path] of Object.entries(sources) as [keyof typeof sources, string][]) {
  hashes[key] = await sourceHash(path);
}

const fixture = buildRandomEntryV2ParityFixture(hashes);

await mkdir(dirname(outputPath), { recursive: true });
await writeFile(outputPath, `${JSON.stringify(fixture, null, 2)}\n`, 'utf8');
console.log(`wrote ${outputPath}`);

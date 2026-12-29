import { describe, expect, it } from 'vitest';
import fixture from '../../fixtures/rs-core/random-entry-v2.json';
import backtestSource from '../core/backtest/index.ts?raw';
import { sha256Hex } from '../core/hashing';
import backtestRunnerSource from '../services/backtestRunner.ts?raw';
import gateSource from '../services/gate.ts?raw';
import randomEntryV2Source from '../services/randomEntryV2.ts?raw';
import sampleDataSource from '../services/sampleData.ts?raw';
import { canonicalizeFixtureSource } from './indicatorFixture';
import { buildRandomEntryV2ParityFixture } from './randomEntryV2Fixture';
import generatorSource from './randomEntryV2Fixture.ts?raw';

const hashSource = async (source: string) => `sha256:${await sha256Hex(canonicalizeFixtureSource(source))}`;

describe('random-entry-v2 parity fixture', () => {
  it('is exactly reproducible from the current TypeScript reference sources', async () => {
    const regenerated = buildRandomEntryV2ParityFixture({
      generator: await hashSource(generatorSource),
      randomEntryV2: await hashSource(randomEntryV2Source),
      gate: await hashSource(gateSource),
      backtest: await hashSource(backtestSource),
      backtestRunner: await hashSource(backtestRunnerSource),
      sampleData: await hashSource(sampleDataSource),
    });
    expect(regenerated).toEqual(fixture);
  });
});

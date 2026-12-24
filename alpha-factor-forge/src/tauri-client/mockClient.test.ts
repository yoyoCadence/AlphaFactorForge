// PERSIST-001 mock-parity tests (PR #65 review P2): the dev mock must reject
// exactly the bundles native Tauri rejects, keep its append-only records
// immutable, and return detached rows from every read.

import { describe, it, expect } from 'vitest';
import type { BacktestResult } from '../core/backtest';
import type { Metrics } from '../core/metrics';
import { planValidationSplit } from '../core/validation/split';
import { deriveEmbargoBars } from '../services/embargo';
import { defaultStrategy } from '../services/strategy';
import { buildStrategyDef } from '../services/strategyRecord';
import { strategyHashFromDefinitionJson } from '../core/hashing';
import { MANUAL_NUMERIC_POLICY } from '../services/manualStrategyDefinition';
import { strategyFromPrepared } from '../services/strategyLibrary';
import { DEFAULT_GATE_CONFIG, type GateVerdict } from '../services/gate';
import { scoreCandidate } from '../services/score';
import type { BenchmarkRun } from '../services/benchmarks';
import { JUDGE_V1, JUDGE_V2, type JudgeVersions } from '../services/judgeVersions';
import {
  buildBenchmarkRecord,
  buildValidationBundle,
  buildValidationRecord,
  type ValidationBundle,
} from '../services/validationRecord';
import { makeMockClient } from './mockClient';

const metrics = (): Metrics => ({
  netReturn: 0.2, cagr: 0.4, maxDrawdown: 0.1, sharpe: 1, sortino: 2, calmar: 2,
  winRate: 0.6, tradeCount: 3, profitFactor: 2, avgTradeReturn: 0.05,
  medianTradeReturn: 0.05, avgHoldingBars: 2, exposure: 0.5, turnover: 0.05,
  largestWin: 0.1, largestLoss: -0.05, consecutiveLosses: 1, monthlyReturns: {},
});

const result = (startTime: number): BacktestResult => ({
  trades: [{ entryTime: startTime, exitTime: startTime + 2, side: 'LONG', entryPrice: 100, exitPrice: 105, pnl: 5, pnlPct: 0.05, bars: 2, reason: 'signal' }],
  equity: Array.from({ length: 10 }, (_, i) => ({ time: startTime + i, equity: 1000 + i })),
  metrics: metrics(),
});

const verdict = (): GateVerdict => ({
  pass: true,
  criteria: [
    { id: 'minTrades', pass: true, value: 36, threshold: 30 },
    { id: 'avgTradeReturn', pass: true, value: 0.1, threshold: 0 },
    { id: 'rollingConsistency', pass: true, value: 0.6, threshold: 0.55 },
    { id: 'maxDrawdown', pass: true, value: 0.1, threshold: 0.35 },
    { id: 'monthlyConcentration', pass: true, value: 0.2, threshold: 0.4 },
    { id: 'tradeConcentration', pass: true, value: 0.1, threshold: 0.25 },
    { id: 'benchmarkWins', pass: true, value: 4, threshold: 4 },
    { id: 'randomEntryPercentile', pass: true, value: 96, threshold: 95 },
  ],
  config: DEFAULT_GATE_CONFIG,
});

const makeBundle = (judge: JudgeVersions = JUDGE_V2): ValidationBundle => {
  const run = { train: result(0), validation: result(100) };
  const benchmarks: BenchmarkRun[] = (
    ['buyHold', 'smaCross', 'rsiReversion', 'bollingerReversion'] as const
  ).map((id) => ({ id, strat: id === 'buyHold' ? null : defaultStrategy(), result: result(100) }));
  const record = buildValidationRecord({
    strategyId: 1,
    strategyHash: `strategy-v2:${'a'.repeat(64)}`,
    datasetId: 2,
    datasetHash: `dataset-content-v2:${'b'.repeat(64)}`,
    embargo: deriveEmbargoBars(defaultStrategy(), 0),
    splitPlan: planValidationSplit(100, 22),
    validationRun: run,
    benchmark: buildBenchmarkRecord({
      judge,
      interval: '1h',
      validationRange: { from: 56, to: 66 },
      costs: { feePct: 0.05, slipPct: 0.02 },
      benchmarks,
      randomEntry: { runs: 20, seed: 7, netReturns: Array(20).fill(0.01), candidateNetReturn: 0.2, candidatePercentile: 96 },
    }),
    outcome: {
      passed: true,
      gate: verdict(),
      score: scoreCandidate({
        validationRun: { validation: run.validation },
        strat: defaultStrategy(),
        testedCombinations: 1,
      }),
    },
    testedCombinations: 1,
  });
  return buildValidationBundle({ record, validationRun: run });
};

const save = (db: ReturnType<typeof makeMockClient>['db'], b: ValidationBundle) =>
  db.saveValidationRecord(b.trainSummary, b.trainTrades, b.validationSummary, b.validationTrades, b.record);

describe('mockClient strategy UPSERT parity', () => {
  it('prepares a detached exact view for a marked long-decimal row and preserves original lineage on re-save', async () => {
    const { db } = makeMockClient();
    const strategy = { ...defaultStrategy(), feePct: 0.0036944444444444438 };
    const def = await buildStrategyDef(strategy, 'Exact');
    const id = await db.saveStrategy(def);
    const stored = (await db.getStrategies())[0];
    const prepared = await db.prepareSavedStrategy(id);
    expect(prepared).toEqual({ sourceStrategyId: id, sourceStrategyHash: def.strategy_hash, numericPolicy: MANUAL_NUMERIC_POLICY, interpretedDefinitionJson: def.original_definition_json });
    expect(strategyFromPrepared(stored, prepared)).toEqual(strategy);
    prepared.interpretedDefinitionJson = '{}';
    expect((await db.getStrategies())[0].original_definition_json).toBe(def.original_definition_json);
    const changed = await buildStrategyDef({ ...strategy, fastMA: 10 }, 'Changed', stored);
    const childId = await db.saveStrategy(changed);
    const child = (await db.getStrategies()).find((row) => row.id === childId)!;
    expect(child.parent_strategy_id).toBe(id);
    await db.saveStrategy(await buildStrategyDef({ ...strategy, fastMA: 10 }, 'Renamed', child));
    expect((await db.getStrategies()).find((row) => row.id === childId)?.parent_strategy_id).toBe(id);
    expect(await db.getStrategies()).toHaveLength(2);
    await expect(db.prepareSavedStrategy(999)).rejects.toThrow(/找不到/);
  });

  it('refuses to guess the Rust interpretation for unproven legacy decimals or incomplete markers', async () => {
    const { db } = makeMockClient();
    const json = JSON.stringify({ ...defaultStrategy(), feePct: 0.0036944444444444438 });
    const def = { ...await buildStrategyDef(defaultStrategy(), 'Legacy'), original_definition_json: json, strategy_hash: await strategyHashFromDefinitionJson(json) };
    await expect(db.saveStrategy(def)).rejects.toThrow(/桌面程式/);
    const partialJson = JSON.stringify({ ...defaultStrategy(), numericPolicy: MANUAL_NUMERIC_POLICY });
    await expect(db.saveStrategy({ ...def, original_definition_json: partialJson, strategy_hash: await strategyHashFromDefinitionJson(partialJson) })).rejects.toThrow(/數值版本/);
    expect(await db.getStrategies()).toEqual([]);
  });

  it.each(['validated', 'rejected'] as const)(
    'keeps one stable row and its %s lifecycle when re-saved with a new name/source',
    async (lifecycle) => {
      const { db } = makeMockClient();
      const legacyJson = JSON.stringify(defaultStrategy());
      const original = {
        ...await buildStrategyDef(defaultStrategy(), 'Original name'),
        original_definition_json: legacyJson,
        strategy_hash: await strategyHashFromDefinitionJson(legacyJson),
        lifecycle,
        param_schema_json: '{"version":1}',
        ai_prompt_hash: 'original-provenance',
      };
      const id = await db.saveStrategy(original);
      const reordered = JSON.stringify(Object.fromEntries(
        Object.entries(JSON.parse(original.original_definition_json) as Record<string, unknown>).reverse(),
      ));
      expect(reordered).not.toBe(original.original_definition_json);
      const resave = {
        ...original,
        id: 999,
        name: 'Renamed strategy',
        source: 'sweep' as const,
        lifecycle: 'candidate' as const,
        original_definition_json: reordered,
        dsl_json: '{"replacement":true}',
        param_schema_json: '{"version":2}',
        ai_prompt_hash: 'replacement-provenance',
        parent_strategy_id: 999,
      };
      expect(await db.saveStrategy(resave)).toBe(id);
      expect(await db.saveStrategy(resave)).toBe(id);
      expect(await db.getStrategies()).toEqual([
        { ...original, id, name: 'Renamed strategy', source: 'sweep', hidden: false },
      ]);
    },
  );

  it('hides a strategy without losing it, and lists it again on a save', async () => {
    const { db } = makeMockClient();
    const def = await buildStrategyDef(defaultStrategy(), 'Kept');
    const id = await db.saveStrategy(def);
    await db.setStrategyHidden(id, true);
    expect(await db.getStrategies()).toEqual([{ ...def, id, hidden: true }]);
    expect((await db.prepareSavedStrategy(id)).sourceStrategyId).toBe(id);
    await db.saveStrategy(def);
    expect(await db.getStrategies()).toEqual([{ ...def, id, hidden: false }]);
    await expect(db.setStrategyHidden(999, true)).rejects.toThrow(/not found/);
  });

  it('refuses missing, self and conflicting copy parents before changing rows', async () => {
    const { db } = makeMockClient();
    const first = await buildStrategyDef(defaultStrategy(), 'First');
    const firstId = await db.saveStrategy(first);
    const second = await buildStrategyDef({ ...defaultStrategy(), fastMA: 10 }, 'Second');
    const secondId = await db.saveStrategy(second);
    const before = structuredClone(await db.getStrategies());
    await expect(db.saveStrategy({ ...first, name: 'Bad self', parent_strategy_id: firstId })).rejects.toThrow(/own parent/);
    await expect(db.saveStrategy({ ...second, name: 'Bad parent', parent_strategy_id: firstId })).rejects.toThrow(/different parent/);
    await expect(db.saveStrategy({ ...first, name: 'Missing', parent_strategy_id: 999 })).rejects.toThrow(/not found/);
    expect(await db.getStrategies()).toEqual(before);
    const child = { ...await buildStrategyDef({ ...defaultStrategy(), fastMA: 12 }, 'Child'), parent_strategy_id: firstId };
    const childId = await db.saveStrategy(child);
    const withChild = structuredClone(await db.getStrategies());
    await expect(db.saveStrategy({ ...child, name: 'Wrong lineage', parent_strategy_id: secondId })).rejects.toThrow(/different parent/);
    expect(await db.getStrategies()).toEqual(withChild);
    expect(await db.saveStrategy({ ...child, name: 'Renamed' })).toBe(childId);
  });

  it('rejects a forged hash or mismatched type before changing a stored row', async () => {
    const { db } = makeMockClient();
    const original = await buildStrategyDef(defaultStrategy(), 'Stored name');
    const id = await db.saveStrategy(original);
    await expect(db.saveStrategy({ ...original, name: 'Forged', strategy_hash: 'legacy-hash' }))
      .rejects.toThrow(/identity/);
    await expect(db.saveStrategy({ ...original, name: 'Wrong mode', type: 'blocks' }))
      .rejects.toThrow(/identity/);
    expect(await db.getStrategies()).toEqual([{ ...original, id, hidden: false }]);
  });

  it('keeps distinct strategy hashes in separate rows while retaining the first id', async () => {
    const { db } = makeMockClient();
    const first = await buildStrategyDef(defaultStrategy(), 'First');
    const second = await buildStrategyDef({ ...defaultStrategy(), fastMA: 10 }, 'Second');
    const firstId = await db.saveStrategy(first);
    const secondId = await db.saveStrategy(second);
    expect(first.strategy_hash).not.toBe(second.strategy_hash);
    expect(firstId).not.toBe(secondId);
    expect(await db.saveStrategy({ ...first, name: 'First renamed' })).toBe(firstId);
    expect(await db.getStrategies()).toHaveLength(2);
  });
});

describe('mockClient validation records', () => {
  it('saves composer bundles, appends on re-save, and reads back detached rows', async () => {
    const { db } = makeMockClient();
    const b = makeBundle();
    const id1 = await save(db, b);
    const id2 = await save(db, b);
    expect(id2).not.toBe(id1);

    const list = await db.listValidationRecords();
    expect(list).toHaveLength(2);
    expect(list[0].id).toBe(id2); // newest first

    // detached reads: tampering with a returned row must not touch the store
    list[0].record_json = 'tampered';
    expect((await db.getValidationRecord(id2)).record_json).toBe(b.record.record_json);
    const got = await db.getValidationRecord(id1);
    got.gate_passed = false;
    expect((await db.getValidationRecord(id1)).gate_passed).toBe(true);

    expect(await db.listValidationRecords(b.record.strategy_id)).toHaveLength(2);
    expect(await db.listValidationRecords(999)).toHaveLength(0);
    // summaries still flow through the normal upsert path (latest view)
    expect(await db.getBacktestResults()).toHaveLength(2);
  });

  it('rejects the same illegal bundles native Tauri rejects, persisting nothing', async () => {
    const { db } = makeMockClient();
    const b = makeBundle();
    const attempt = (over: Partial<ValidationBundle>) =>
      save(db, { ...b, ...over });

    await expect(attempt({ trainSummary: { ...b.trainSummary, segment: 'full' } }))
      .rejects.toThrow(/train segment/);
    await expect(attempt({ record: { ...b.record, strategy_id: 999 } }))
      .rejects.toThrow(/identity/);
    await expect(attempt({ trainSummary: { ...b.trainSummary, gate_passed: false } }))
      .rejects.toThrow(/Phase B/);
    await expect(attempt({ validationSummary: { ...b.validationSummary, benchmark_result_json: null } }))
      .rejects.toThrow(/benchmark/);
    // finite but DIFFERENT score between latest view and record row
    await expect(attempt({ validationSummary: { ...b.validationSummary, score: 999 } }))
      .rejects.toThrow(/equal the record score/);
    // passing gate without a score
    await expect(attempt({ record: { ...b.record, score: null } }))
      .rejects.toThrow(/finite score/);
    // envelope contradicting the row
    await expect(attempt({
      record: {
        ...b.record,
        record_json: b.record.record_json.replace('"gatePassed":true', '"gatePassed":false'),
      },
    })).rejects.toThrow(/gatePassed/);
    // summary breakdown snapshot differing from the record's
    await expect(attempt({
      validationSummary: {
        ...b.validationSummary,
        score_breakdown_json: '{"formulaVersion":"score-v1","score":123}',
      },
    })).rejects.toThrow(/breakdown/);

    // every rejection happened BEFORE any write
    expect(await db.listValidationRecords()).toHaveLength(0);
    expect(await db.getBacktestResults()).toHaveLength(0);
  });

  it('accepts key-order-only JSON differences exactly like the Rust validator', async () => {
    const { db } = makeMockClient();
    const b = makeBundle();
    const reorder = (json: string): string => {
      const o = JSON.parse(json) as Record<string, unknown>;
      return JSON.stringify(
        Object.fromEntries(Object.keys(o).reverse().map((k) => [k, o[k]])),
      );
    };
    const id = await save(db, {
      ...b,
      validationSummary: {
        ...b.validationSummary,
        score_breakdown_json: reorder(b.validationSummary.score_breakdown_json!),
        benchmark_result_json: reorder(b.validationSummary.benchmark_result_json!),
      },
    });
    expect(id).toBeGreaterThan(0);
  });

  it('saves candidates of both judges, and no mixture of the two', async () => {
    const { db } = makeMockClient();
    await save(db, makeBundle(JUDGE_V1));
    await save(db, makeBundle(JUDGE_V2));
    expect((await db.listValidationRecords()).map((r) => r.record_version).sort()).toEqual(['validation-record-v2', 'validation-record-v3']);
    const { validationSummary, record } = makeBundle(JUDGE_V2);
    const env = JSON.parse(record.record_json) as { contracts: Record<string, string>; gate: { version: string } };
    for (const mixed of [
      { ...env, contracts: { ...env.contracts, gate: 'gate-v1' } },
      { ...env, contracts: { ...env.contracts, randomEntry: 'random-entry-v1' } },
      { ...env, gate: { ...env.gate, version: 'gate-v1' } },
    ]) {
      const bundle = { ...makeBundle(JUDGE_V2), validationSummary, record: { ...record, record_json: JSON.stringify(mixed) } };
      await expect(save(db, bundle)).rejects.toThrow(/contract versions|Gate evidence/);
    }
  });

  it('accepts missing Random Entry evidence exactly when there were no trades', async () => {
    const { db } = makeMockClient();
    const b = makeBundle();
    const without = (tradeCount: number) => {
      const env = JSON.parse(b.record.record_json) as { benchmark: { randomEntry: unknown } };
      env.benchmark.randomEntry = null;
      return {
        ...b,
        validationSummary: { ...b.validationSummary, trade_count: tradeCount, benchmark_result_json: JSON.stringify(env.benchmark) },
        record: { ...b.record, record_json: JSON.stringify(env) },
      };
    };
    await expect(save(db, without(3))).rejects.toThrow(/bench-record-v2 object/);
    expect(await save(db, without(0))).toBeGreaterThan(0);
    await expect(save(db, { ...b, validationSummary: { ...b.validationSummary, trade_count: 0 } })).rejects.toThrow(/bench-record-v2 object/);
  });

  it.each([JUDGE_V1, JUDGE_V2])('rejects a benchmark impersonated by null, a non-object, or a wrong version ($gate)', async (judge) => {
    const { db } = makeMockClient();
    const b = makeBundle(judge);
    // keep summary and envelope CONSISTENT — the shape lock itself must reject
    const withBenchmark = (benchJson: string) => {
      const env = JSON.parse(b.record.record_json) as Record<string, unknown>;
      env.benchmark = JSON.parse(benchJson);
      return {
        ...b,
        validationSummary: { ...b.validationSummary, benchmark_result_json: benchJson },
        record: { ...b.record, record_json: JSON.stringify(env) },
      };
    };
    for (const bogus of [
      'null',
      '[]',
      '{}',
      JSON.stringify({ version: 'bench-record-v999', benchmarks: [], randomEntry: {} }),
      JSON.stringify({ version: judge.benchmarkRecord, benchmarks: [] }),
    ]) {
      await expect(save(db, withBenchmark(bogus))).rejects.toThrow(`${judge.benchmarkRecord} object`);
    }
    expect(await db.listValidationRecords()).toHaveLength(0);
  });
});

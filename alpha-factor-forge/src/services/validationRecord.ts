// PERSIST-001: the immutable validation-record composer (PR #64 handoff
// Resolution, revised Option C).
//
// Builds the self-contained decision audit snapshot (`validation-record-v3`, or
// v2 for a candidate judged by `gate-v1`) and
// the full save bundle (Train + Validation summary rows + trade rows + record
// row) that the atomic `save_validation_record` command persists in ONE
// transaction. Pure — no IO/UI; unwired until the runner/Results Explorer
// slices call it.
//
// Discipline (Resolution D3/D4): the Gate outcome is a discriminated union so
// "gate failed but has a score" is unrepresentable; every payload passes the
// shared metricsCodec's recursive non-finite guard before it may be
// serialized; the record embeds enough snapshots and contract versions to
// reconstruct the judgment after the mutable `backtest_summary` view is
// overwritten by a re-run. Test segments are never read, executed, or saved.

import type { Metrics } from '../core/metrics';
import type { ParamsStrategy } from './strategy';
import type { EmbargoDerivation } from './embargo';
import type { ValidationSplitPlan } from '../core/validation/split';
import type { ValidationRunResult } from './validationRun';
import {
  DETERMINISTIC_BENCHMARK_IDS,
  type BenchmarkCosts,
  type BenchmarkRun,
  type DeterministicBenchmarkId,
} from './benchmarks';
import type { RandomEntryBenchmark } from './randomEntry';
import { JUDGE_V1, JUDGE_V2, JUDGES, type JudgeVersions } from './judgeVersions';
import {
  type GateVerdict,
  type GateCriterionId,
  type GateConfig,
} from './gate';
import type { ScoreBreakdown } from './score';
import { SCORE_FORMULA_VERSION } from './score';
import {
  assertJsonSafe,
  deepSnapshot,
  encodeMetrics,
  toJsonSafeString,
  type EncodedMetrics,
} from './metricsCodec';
import { nonFiniteStatus, type NonFiniteStatus } from './nonFinite';
import { metricsToBacktestSummary } from './metricsMapper';
import { tradesToRows } from './tradesMapper';
import type { BacktestSummary, TradeRow, ValidationRecordRow } from '../tauri-client/commands';

export const METRICS_CONTRACT_VERSION = 'metrics-v2';
// Contract versions recorded for reproducibility. They name the adopted docs:
export const BENCHMARK_CONTRACT_VERSION = 'benchmark-suite-v1'; // docs/benchmark-suite-contract.md
export const EXECUTION_CONTRACT_VERSION = 'backtest-execution-v1'; // docs/backtest-execution-contract.md

const STRATEGY_IDENTITY = /^strategy-v2:[0-9a-f]{64}$/;
const DATASET_IDENTITY = /^dataset-content-v2:[0-9a-f]{64}$/;
const GATE_CRITERION_IDS: GateCriterionId[] = [
  'minTrades',
  'avgTradeReturn',
  'rollingConsistency',
  'maxDrawdown',
  'monthlyConcentration',
  'tradeConcentration',
  'benchmarkWins',
  'randomEntryPercentile',
];

// ---------- benchmark record (Resolution D2) ----------

export interface BenchmarkRecordEntry {
  id: DeterministicBenchmarkId;
  /** The exact strategy backtested; null only for buyHold, whose behaviour is
   *  fixed by the benchmark contract (enter first tested close, hold to EOD). */
  strat: ParamsStrategy | null;
  /** JSON-safe metrics snapshot — never equity/trades. */
  metrics: EncodedMetrics;
}

export interface BenchmarkRecord {
  version: JudgeVersions['benchmarkRecord'];
  benchmarkContract: typeof BENCHMARK_CONTRACT_VERSION;
  interval: string;
  /** Inclusive bar range of the validation segment (split-plan contract). */
  validationRange: { from: number; to: number };
  startEquity: number | null;
  /** Candidate-inherited costs (legacy percent units). */
  costs: BenchmarkCosts;
  benchmarks: BenchmarkRecordEntry[];
  /** Full Random Entry evidence, including the netReturns distribution. Null
   *  exactly when the candidate closed no Validation trades (v2 only). */
  randomEntry: RandomEntryBenchmark | null;
}

export interface BuildBenchmarkRecordArgs {
  /** The versions the candidate is judged with; they also version the record. */
  judge: JudgeVersions;
  interval: string;
  validationRange: { from: number; to: number };
  startEquity?: number;
  costs: BenchmarkCosts;
  benchmarks: BenchmarkRun[];
  randomEntry: RandomEntryBenchmark | null;
}

/** Snapshot the §6 benchmark outputs: metrics only, all four ids required. */
export function buildBenchmarkRecord(args: BuildBenchmarkRecordArgs): BenchmarkRecord {
  const byId = new Map(args.benchmarks.map((b) => [b.id, b]));
  const missing = DETERMINISTIC_BENCHMARK_IDS.filter((id) => !byId.has(id));
  if (missing.length > 0) {
    throw new RangeError(`missing deterministic benchmark(s): ${missing.join(', ')}`);
  }
  if (args.randomEntry === null && args.judge !== JUDGE_V2) {
    throw new RangeError(`${args.judge.benchmarkRecord} needs Random Entry evidence`);
  }
  // deepSnapshot everywhere: the snapshot must share NO references with the
  // caller's inputs (strategy rule arrays included) — PR #65 review.
  return {
    version: args.judge.benchmarkRecord,
    benchmarkContract: BENCHMARK_CONTRACT_VERSION,
    interval: args.interval,
    validationRange: { ...args.validationRange },
    startEquity: args.startEquity ?? null,
    costs: { ...args.costs },
    benchmarks: DETERMINISTIC_BENCHMARK_IDS.map((id) => {
      const run = byId.get(id)!;
      return {
        id,
        strat: run.strat ? deepSnapshot(run.strat) : null,
        metrics: encodeMetrics(run.result.metrics),
      };
    }),
    randomEntry: deepSnapshot(args.randomEntry),
  };
}

// ---------- gate encoding (Resolution D4) ----------

export interface EncodedGateCriterion {
  id: GateCriterionId;
  pass: boolean;
  /** Finite observed value, or null with an explicit status. */
  value: number | null;
  valueStatus: NonFiniteStatus | null;
  threshold: number;
  detail?: string;
}

export interface EncodedGateVerdict {
  version: JudgeVersions['gate'];
  pass: boolean;
  criteria: EncodedGateCriterion[];
  config: GateConfig;
}

/** JSON-safe GateVerdict: criterion values may be non-finite (e.g. an
 *  infinite metric fed a criterion), so they get the METRIC-001 statuses. */
export function encodeGateVerdict(verdict: GateVerdict, version: JudgeVersions['gate']): EncodedGateVerdict {
  return {
    version,
    pass: verdict.pass,
    criteria: verdict.criteria.map((c) => {
      const status = c.value == null ? null : nonFiniteStatus(c.value);
      return {
        id: c.id,
        pass: c.pass,
        value: status ? null : c.value,
        valueStatus: status,
        threshold: c.threshold,
        ...(c.detail !== undefined ? { detail: c.detail } : {}),
      };
    }),
    config: deepSnapshot(verdict.config),
  };
}

// ---------- assessment outcome (Resolution D3 discriminated union) ----------

/** Gate pass carries a full ScoreBreakdown; gate fail can never carry one. */
export type AssessmentOutcome =
  | { passed: true; gate: GateVerdict; score: ScoreBreakdown }
  | { passed: false; gate: GateVerdict };

// ---------- the immutable record (Resolution D4) ----------

export interface ValidationRecord {
  version: JudgeVersions['validationRecord'];
  contracts: {
    execution: typeof EXECUTION_CONTRACT_VERSION;
    benchmark: typeof BENCHMARK_CONTRACT_VERSION;
    metrics: typeof METRICS_CONTRACT_VERSION;
    gate: JudgeVersions['gate'];
    /** Recorded since v3; a v2 record always used `random-entry-v1`. */
    randomEntry?: typeof JUDGE_V2.randomEntry;
    score: typeof SCORE_FORMULA_VERSION | null;
  };
  strategyId: number;
  strategyHash: string;
  datasetId: number;
  datasetHash: string;
  embargo: EmbargoDerivation;
  splitPlan: ValidationSplitPlan;
  trainMetrics: EncodedMetrics;
  validationMetrics: EncodedMetrics;
  benchmark: BenchmarkRecord;
  gate: EncodedGateVerdict;
  gatePassed: boolean;
  score: ScoreBreakdown | null;
  testedCombinations: { n: number; basis: 'lineage-final-unique' };
}

export interface BuildValidationRecordArgs {
  strategyId: number;
  strategyHash: string;
  datasetId: number;
  datasetHash: string;
  embargo: EmbargoDerivation;
  splitPlan: ValidationSplitPlan;
  /** Train + Validation segment results (VAL-002). Test does not exist. */
  validationRun: Pick<ValidationRunResult, 'train' | 'validation'>;
  benchmark: BenchmarkRecord;
  outcome: AssessmentOutcome;
  /** Lineage-final unique hypotheses; must equal the score's evidence when
   *  the gate passed. */
  testedCombinations: number;
}

/** Build the self-contained immutable snapshot. Throws on inconsistent
 *  outcome/verdict/evidence and on any unencoded non-finite number. */
export function buildValidationRecord(args: BuildValidationRecordArgs): ValidationRecord {
  const { outcome } = args;
  if (!STRATEGY_IDENTITY.test(args.strategyHash)) {
    throw new RangeError('strategyHash must be a durable strategy-v2 identity');
  }
  if (!DATASET_IDENTITY.test(args.datasetHash)) {
    throw new RangeError('datasetHash must be a durable dataset-content-v2 identity');
  }
  if (outcome.passed !== outcome.gate.pass) {
    throw new RangeError('outcome.passed must equal the GateVerdict.pass it embeds');
  }
  if (!Number.isSafeInteger(args.testedCombinations) || args.testedCombinations < 1) {
    throw new RangeError('testedCombinations must be a positive safe integer');
  }
  if (
    outcome.gate.criteria.length !== GATE_CRITERION_IDS.length ||
    outcome.gate.criteria.some((criterion, index) => criterion.id !== GATE_CRITERION_IDS[index])
  ) {
    throw new RangeError('Gate verdict must contain all eight criteria in contract order');
  }
  if (![
    args.embargo.embargoBars,
    args.embargo.maxSignalLookbackBars,
    args.embargo.holdingAllowanceBars,
  ].every(Number.isFinite)) {
    throw new RangeError('embargo derivation contains a non-finite value');
  }
  if (args.embargo.embargoBars !== args.splitPlan.embargoBars) {
    throw new RangeError('embargo derivation must match splitPlan.embargoBars');
  }
  if (
    args.benchmark.validationRange.from !== args.splitPlan.validation.from ||
    args.benchmark.validationRange.to !== args.splitPlan.validation.to
  ) {
    throw new RangeError('benchmark validationRange must match splitPlan.validation');
  }
  const judge = JUDGES.find((candidate) => candidate.benchmarkRecord === args.benchmark.version)!;
  if ((args.benchmark.randomEntry === null) !== (args.validationRun.validation.trades.length === 0)) {
    throw new RangeError('Random Entry evidence must exist exactly when the candidate closed trades');
  }
  if (outcome.passed) {
    if (!Number.isFinite(outcome.score.score)) {
      throw new RangeError('a passing outcome requires a finite score');
    }
    if (outcome.score.testedCombinations.n !== args.testedCombinations) {
      throw new RangeError('testedCombinations must match the score evidence');
    }
  }

  // Every nested part is deep-snapshotted so later caller-side mutation can
  // never rewrite this "immutable" record (PR #65 review).
  const record: ValidationRecord = {
    version: judge.validationRecord,
    contracts: {
      execution: EXECUTION_CONTRACT_VERSION,
      benchmark: BENCHMARK_CONTRACT_VERSION,
      metrics: METRICS_CONTRACT_VERSION,
      gate: judge.gate,
      ...(judge === JUDGE_V2 ? { randomEntry: judge.randomEntry } : {}),
      score: outcome.passed ? SCORE_FORMULA_VERSION : null,
    },
    strategyId: args.strategyId,
    strategyHash: args.strategyHash,
    datasetId: args.datasetId,
    datasetHash: args.datasetHash,
    embargo: deepSnapshot(args.embargo),
    splitPlan: deepSnapshot(args.splitPlan),
    trainMetrics: encodeMetrics(args.validationRun.train.metrics),
    validationMetrics: encodeMetrics(args.validationRun.validation.metrics),
    benchmark: deepSnapshot(args.benchmark),
    gate: encodeGateVerdict(outcome.gate, judge.gate),
    gatePassed: outcome.passed,
    score: outcome.passed ? deepSnapshot(outcome.score) : null,
    testedCombinations: { n: args.testedCombinations, basis: 'lineage-final-unique' },
  };

  assertJsonSafe(record, 'validation record');
  return record;
}

// ---------- the atomic save bundle (Resolution D5) ----------

export interface ValidationBundle {
  trainSummary: BacktestSummary;
  trainTrades: TradeRow[];
  validationSummary: BacktestSummary;
  validationTrades: TradeRow[];
  record: ValidationRecordRow;
}

export interface BuildValidationBundleArgs {
  record: ValidationRecord;
  /** The same run the record snapshotted — trades/equity feed the summaries. */
  validationRun: Pick<ValidationRunResult, 'train' | 'validation'>;
}

const segmentTimes = (equity: { time: number }[]): { startTime: number; endTime: number } => {
  if (equity.length === 0) throw new RangeError('segment equity must not be empty');
  return { startTime: equity[0].time, endTime: equity[equity.length - 1].time };
};

const metricsMatch = (snapshot: EncodedMetrics, metrics: Metrics): boolean =>
  JSON.stringify(snapshot) === JSON.stringify(encodeMetrics(metrics));

/**
 * Assemble everything `save_validation_record` persists in one transaction.
 * Per D3: the Train row's Phase B fields stay unset (null in SQLite); the
 * Validation row carries gate_passed + benchmark record, and score fields
 * exactly when the gate passed.
 */
export function buildValidationBundle(args: BuildValidationBundleArgs): ValidationBundle {
  const { record, validationRun } = args;
  if (!metricsMatch(record.trainMetrics, validationRun.train.metrics)
    || !metricsMatch(record.validationMetrics, validationRun.validation.metrics)) {
    throw new RangeError('validationRun does not match the record metric snapshots');
  }

  const trainSummary = metricsToBacktestSummary(validationRun.train.metrics, {
    strategyId: record.strategyId,
    datasetId: record.datasetId,
    segment: 'train',
    ...segmentTimes(validationRun.train.equity),
  });

  // Guard IMMEDIATELY before every stringify: a value mutated after the
  // record was built must fail closed here, never become a silent JSON null
  // (PR #65 review reproduction).
  const validationSummary: BacktestSummary = {
    ...metricsToBacktestSummary(validationRun.validation.metrics, {
      strategyId: record.strategyId,
      datasetId: record.datasetId,
      segment: 'validation',
      ...segmentTimes(validationRun.validation.equity),
    }),
    gate_passed: record.gatePassed,
    score: record.score ? record.score.score : null,
    score_breakdown_json: record.score
      ? toJsonSafeString(record.score, 'score breakdown')
      : null,
    benchmark_result_json: toJsonSafeString(record.benchmark, 'benchmark record'),
  };

  const row: ValidationRecordRow = {
    strategy_id: record.strategyId,
    dataset_id: record.datasetId,
    record_version: record.version,
    gate_passed: record.gatePassed,
    score: record.score ? record.score.score : null,
    record_json: toJsonSafeString(record, 'validation record'),
  };

  return {
    trainSummary,
    trainTrades: tradesToRows(validationRun.train.trades),
    validationSummary,
    validationTrades: tradesToRows(validationRun.validation.trades),
    record: row,
  };
}

// ---------- shared bundle validation (mirrors the Rust trust boundary) ----------

/**
 * TS mirror of the Rust `validate_validation_bundle` (PR #65 review): the dev
 * mock client runs THIS, so `?mock=1` rejects exactly the bundles native
 * Tauri rejects. Composer-produced bundles always pass; hand-built or
 * post-mutated bundles that contradict themselves fail closed.
 */
export function assertValidBundle(bundle: ValidationBundle): void {
  const { trainSummary, validationSummary, record } = bundle;
  const fail = (msg: string): never => {
    throw new Error(`invalid validation bundle: ${msg}`);
  };

  if (trainSummary.segment !== 'train') fail('first summary must be the train segment');
  if (validationSummary.segment !== 'validation') {
    fail('second summary must be the validation segment');
  }
  for (const s of [trainSummary, validationSummary]) {
    if (s.strategy_id !== record.strategy_id || s.dataset_id !== record.dataset_id) {
      fail('summary identity must match the record');
    }
  }
  if (
    trainSummary.gate_passed != null ||
    trainSummary.score != null ||
    trainSummary.score_breakdown_json != null ||
    trainSummary.benchmark_result_json != null
  ) {
    fail('train summary Phase B fields must be null');
  }
  if (validationSummary.gate_passed !== record.gate_passed) {
    fail('validation summary gate_passed must match the record');
  }
  if (validationSummary.benchmark_result_json == null) {
    fail('validation summary requires the benchmark record');
  }

  if (record.gate_passed) {
    if (record.score == null || !Number.isFinite(record.score)) {
      fail('a passing gate requires a finite score');
    }
    if (validationSummary.score !== record.score) {
      fail('validation summary score must equal the record score');
    }
    if (validationSummary.score_breakdown_json == null) {
      fail('a passing gate requires the score breakdown');
    }
  } else if (
    record.score != null ||
    validationSummary.score != null ||
    validationSummary.score_breakdown_json != null
  ) {
    fail('a failing gate forbids any score fields');
  }

  let env: Record<string, unknown>;
  try {
    env = JSON.parse(record.record_json) as Record<string, unknown>;
  } catch {
    return fail('record_json must be valid JSON');
  }
  const judge = JUDGES.find(({ validationRecord }) => validationRecord === record.record_version);
  if (judge === undefined) {
    return fail('new writes only accept validation-record-v2 and validation-record-v3; v1 is legacy read-only evidence');
  }
  if (env.version !== record.record_version) {
    fail('record_version must match the record_json envelope version');
  }
  if (env.strategyId !== record.strategy_id || env.datasetId !== record.dataset_id) {
    fail('record_json identity must match the record row');
  }
  if (env.gatePassed !== record.gate_passed) {
    fail('record_json gatePassed must match the record row');
  }
  assertEnvelopeBasics(env, judge, fail);
  const envScore = env.score as { score?: unknown } | null;
  if (record.gate_passed) {
    if (envScore == null || envScore.score !== record.score) {
      fail('record_json score must equal the record row score');
    }
    if (!jsonStructuralEqual(env.score, JSON.parse(validationSummary.score_breakdown_json!))) {
      fail('validation summary breakdown must equal the record snapshot');
    }
  } else if (envScore !== null) {
    fail('a failing gate requires a null record_json score');
  }
  // PR #65 second review: the benchmark must be a REAL benchmark record object
  // — JSON null / non-objects / wrong versions can never impersonate the
  // required benchmark evidence, on either side.
  const summaryBenchmark: unknown = JSON.parse(validationSummary.benchmark_result_json!);
  if (!isBenchRecordShape(summaryBenchmark, judge, validationSummary.trade_count === 0)) {
    fail(`validation summary benchmark must be a ${judge.benchmarkRecord} object`);
  }
  if (!jsonStructuralEqual(env.benchmark, summaryBenchmark)) {
    fail('validation summary benchmark must equal the record snapshot');
  }
}

function assertEnvelopeBasics(
  env: Record<string, unknown>,
  judge: JudgeVersions,
  fail: (message: string) => never,
): void {
  const exactKeys = (value: unknown, required: string[], label: string): Record<string, unknown> => {
    if (value === null || typeof value !== 'object' || Array.isArray(value)) {
      return fail(`${label} must be an object`);
    }
    const object = value as Record<string, unknown>;
    const keys = Object.keys(object).sort();
    if (JSON.stringify(keys) !== JSON.stringify([...required].sort())) {
      return fail(`${label} fields do not match ${judge.validationRecord}`);
    }
    return object;
  };
  const top = exactKeys(env, [
    'version', 'contracts', 'strategyId', 'strategyHash', 'datasetId', 'datasetHash',
    'embargo', 'splitPlan', 'trainMetrics', 'validationMetrics', 'benchmark', 'gate',
    'gatePassed', 'score', 'testedCombinations',
  ], 'record_json');
  const contracts = exactKeys(
    top.contracts,
    ['execution', 'benchmark', 'metrics', 'gate', 'score', ...(judge === JUDGE_V1 ? [] : ['randomEntry'])],
    'record_json.contracts',
  );
  if (
    contracts.execution !== EXECUTION_CONTRACT_VERSION ||
    contracts.benchmark !== BENCHMARK_CONTRACT_VERSION ||
    contracts.metrics !== METRICS_CONTRACT_VERSION ||
    contracts.gate !== judge.gate ||
    (judge !== JUDGE_V1 && contracts.randomEntry !== judge.randomEntry)
  ) {
    fail('record_json contract versions are inconsistent');
  }
  if (typeof top.strategyHash !== 'string' || !STRATEGY_IDENTITY.test(top.strategyHash)) {
    fail('record_json strategyHash must be a durable strategy-v2 identity');
  }
  if (typeof top.datasetHash !== 'string' || !DATASET_IDENTITY.test(top.datasetHash)) {
    fail('record_json datasetHash must be a durable dataset-content-v2 identity');
  }
  exactKeys(top.embargo, ['embargoBars', 'maxSignalLookbackBars', 'holdingAllowanceBars'], 'record_json.embargo');
  exactKeys(top.splitPlan, [
    'totalBars', 'usableBars', 'embargoBars', 'train', 'trainValidationEmbargo',
    'validation', 'validationTestEmbargo', 'test',
  ], 'record_json.splitPlan');
  for (const name of ['trainMetrics', 'validationMetrics'] as const) {
    exactKeys(top[name], ['values', 'nonFinite'], `record_json.${name}`);
  }
  const gate = exactKeys(top.gate, ['version', 'pass', 'criteria', 'config'], 'record_json.gate');
  if (gate.version !== judge.gate || !Array.isArray(gate.criteria)) {
    fail('record_json Gate evidence is invalid');
  }
  const gateIds = gate.criteria.map((criterion) => (
    criterion && typeof criterion === 'object' && !Array.isArray(criterion)
      ? (criterion as Record<string, unknown>).id
      : null
  ));
  if (JSON.stringify(gateIds) !== JSON.stringify(GATE_CRITERION_IDS)) {
    fail('record_json Gate must contain all eight criteria in contract order');
  }
  const tested = exactKeys(top.testedCombinations, ['n', 'basis'], 'record_json.testedCombinations');
  if (!Number.isSafeInteger(tested.n) || (tested.n as number) < 1 || tested.basis !== 'lineage-final-unique') {
    fail('record_json testedCombinations evidence is invalid');
  }
  if (recordScoreContractMismatch(contracts.score, top.score, top.gatePassed)) {
    fail('record_json Gate, Score contract, and Score snapshot are inconsistent');
  }
}

function recordScoreContractMismatch(contract: unknown, score: unknown, gatePassed: unknown): boolean {
  return gatePassed === true
    ? contract !== SCORE_FORMULA_VERSION || score === null || typeof score !== 'object' || Array.isArray(score)
    : gatePassed !== false || contract !== null || score !== null;
}

/** Minimal benchmark record shape lock: a non-null object with the exact
 *  version, a benchmarks array, and a randomEntry object ({} never passes).
 *  `bench-record-v2` holds null instead, exactly when there were no trades. */
function isBenchRecordShape(value: unknown, judge: JudgeVersions, noTrades: boolean): boolean {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return false;
  const o = value as Record<string, unknown>;
  if (o.version !== judge.benchmarkRecord || o.benchmarkContract !== BENCHMARK_CONTRACT_VERSION) {
    return false;
  }
  if (!Array.isArray(o.benchmarks) || o.benchmarks.length !== DETERMINISTIC_BENCHMARK_IDS.length) {
    return false;
  }
  const ids = o.benchmarks.map((entry) => (
    entry && typeof entry === 'object' && !Array.isArray(entry)
      ? (entry as Record<string, unknown>).id
      : null
  ));
  if (JSON.stringify(ids) !== JSON.stringify(DETERMINISTIC_BENCHMARK_IDS)) return false;
  if (judge === JUDGE_V2 && noTrades) return o.randomEntry === null;
  if (o.randomEntry === null || typeof o.randomEntry !== 'object' || Array.isArray(o.randomEntry)) {
    return false;
  }
  const random = o.randomEntry as Record<string, unknown>;
  return Number.isSafeInteger(random.runs)
    && (random.runs as number) >= 1
    && Array.isArray(random.netReturns)
    && random.netReturns.length === random.runs;
}

/** JSON structural deep equality, matching Rust's serde_json::Value
 *  semantics: object key ORDER is irrelevant, array order matters
 *  (PR #65 second review — stringify comparison was key-order-sensitive). */
function jsonStructuralEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return false;
  const aArray = Array.isArray(a);
  if (aArray !== Array.isArray(b)) return false;
  if (aArray) {
    const x = a as unknown[];
    const y = b as unknown[];
    return x.length === y.length && x.every((item, i) => jsonStructuralEqual(item, y[i]));
  }
  const left = a as Record<string, unknown>;
  const right = b as Record<string, unknown>;
  const keys = Object.keys(left);
  if (keys.length !== Object.keys(right).length) return false;
  return keys.every(
    (k) => Object.prototype.hasOwnProperty.call(right, k) && jsonStructuralEqual(left[k], right[k]),
  );
}

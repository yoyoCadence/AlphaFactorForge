// Safe strategy_def -> editable form conversion for the SQLite strategy library.
// Persisted JSON is an IO boundary: validate it before it reaches React state or
// the signal/backtest pipeline. The only defaults applied are for two known
// historical shapes from before blocks/code fields were added; active fields
// and present persisted fields remain strictly validated.

import type { PreparedSavedStrategy, StrategyDef } from '../tauri-client/commands';
import { manualNumericPolicy } from './manualStrategyDefinition';
import {
  CODE_LOGIC_KLEENE,
  defaultStrategy,
  OPERAND_IDS,
  type OperandId,
  type ParamsStrategy,
  type Rule,
  type RuleOp,
  type SignalId,
} from './strategy';

const MODES: ParamsStrategy['mode'][] = ['params', 'blocks', 'code'];
const SIGNALS: SignalId[] = [
  'maCrossUp', 'maCrossDown', 'emaCrossUp', 'emaCrossDown',
  'priceAboveSlow', 'priceBelowSlow', 'rsiOversold', 'rsiOverbought',
  'macdCrossUp', 'macdCrossDown', 'bbLowerTouch', 'bbUpperTouch',
  'stochOversold', 'stochOverbought',
];
const RULE_OPS: RuleOp[] = ['>', '<', '>=', '<=', 'crossUp', 'crossDown'];
const NUMBER_KEYS = [
  'fastMA', 'slowMA', 'emaPeriod', 'rsiPeriod', 'rsiBuy', 'rsiSell',
  'macdFast', 'macdSlow', 'macdSignal', 'bbPeriod', 'bbMult',
  'slPct', 'tpPct', 'feePct', 'slipPct', 'sizePct',
] as const satisfies readonly (keyof ParamsStrategy)[];

function isRecord(value: unknown): value is Record<string, unknown> {
  return value != null && typeof value === 'object' && !Array.isArray(value);
}

function isOneOf<T extends string>(value: unknown, values: readonly T[]): value is T {
  return typeof value === 'string' && values.includes(value as T);
}

function parseRules(value: unknown, field: string): Rule[] {
  if (!Array.isArray(value)) throw new Error(`${field} 必須是陣列`);
  return value.map((item, index) => {
    if (!isRecord(item)) throw new Error(`${field}[${index}] 格式錯誤`);
    if (!isOneOf(item.l, OPERAND_IDS)) throw new Error(`${field}[${index}].l 無效`);
    if (!isOneOf(item.op, RULE_OPS)) throw new Error(`${field}[${index}].op 無效`);
    if (typeof item.r !== 'string') throw new Error(`${field}[${index}].r 必須是字串`);
    return { l: item.l as OperandId, op: item.op, r: item.r };
  });
}

/** Parse and validate one persisted manual strategy for loading into the form. */
export function strategyFromDef(def: StrategyDef): ParamsStrategy {
  if (!isOneOf(def.type, MODES)) {
    throw new Error(`策略類型 ${def.type} 尚不能載入此編輯器`);
  }

  let value: unknown;
  try {
    value = JSON.parse(def.original_definition_json);
  } catch {
    throw new Error('策略定義不是有效 JSON');
  }
  if (!isRecord(value)) throw new Error('策略定義必須是物件');
  manualNumericPolicy(value);
  const strategy = strategyFromDefinition(value);
  if (strategy.mode !== def.type) throw new Error('策略 type 與定義 mode 不一致');
  return strategy;
}

/** Validate a parsed definition, such as a saved strategy's or a remembered draft. */
export function strategyFromDefinition(value: unknown): ParamsStrategy {
  if (!isRecord(value)) throw new Error('策略定義必須是物件');
  if (!isOneOf(value.mode, MODES)) throw new Error('策略 mode 無效');

  const numbers = {} as Pick<ParamsStrategy, (typeof NUMBER_KEYS)[number]>;
  for (const key of NUMBER_KEYS) {
    const n = value[key];
    if (typeof n !== 'number' || !Number.isFinite(n)) throw new Error(`策略欄位 ${key} 必須是有限數字`);
    numbers[key] = n;
  }

  if (!isOneOf(value.entrySig, SIGNALS) || !isOneOf(value.exitSig, SIGNALS)) {
    throw new Error('策略訊號識別碼無效');
  }

  const defaults = defaultStrategy();
  const rulesWereNotPersisted = value.entryRules === undefined && value.exitRules === undefined;
  const canRestoreLegacyRules = value.mode === 'params' && rulesWereNotPersisted;
  const entryRules = canRestoreLegacyRules
    ? defaults.entryRules
    : parseRules(value.entryRules, 'entryRules');
  const exitRules = canRestoreLegacyRules
    ? defaults.exitRules
    : parseRules(value.exitRules, 'exitRules');

  const codeWasNotPersisted = value.entryCode === undefined && value.exitCode === undefined;
  const canRestoreLegacyCode = value.mode !== 'code' && codeWasNotPersisted;
  if (!canRestoreLegacyCode && (typeof value.entryCode !== 'string' || typeof value.exitCode !== 'string')) {
    throw new Error('策略程式碼欄位必須是字串');
  }
  const entryCode = canRestoreLegacyCode ? defaults.entryCode : value.entryCode as string;
  const exitCode = canRestoreLegacyCode ? defaults.exitCode : value.exitCode as string;

  // DSL-WARMUP-NOT-001 S2: only a code strategy may carry the marker, and only
  // the one known value; absent keeps the legacy meaning.
  const hasCodeLogic = Object.prototype.hasOwnProperty.call(value, 'codeLogic');
  if (hasCodeLogic && (value.mode !== 'code' || value.codeLogic !== CODE_LOGIC_KLEENE)) {
    throw new Error('策略 codeLogic 僅限 code 模式且必須是 kleene-nan-v1');
  }

  if (!isOneOf(value.fillMode, ['close', 'nextOpen'] as const)) throw new Error('策略成交模式無效');
  if (!isOneOf(value.direction, ['long', 'short', 'both'] as const)) throw new Error('策略方向無效');

  return {
    mode: value.mode,
    ...numbers,
    entrySig: value.entrySig,
    exitSig: value.exitSig,
    entryRules,
    exitRules,
    entryCode,
    exitCode,
    ...(hasCodeLogic ? { codeLogic: CODE_LOGIC_KLEENE } : {}),
    fillMode: value.fillMode,
    direction: value.direction,
  };
}

/** Resolve the backend's verified numeric view only for the requested row.
 * The legacy raw JSON must not be parsed by JS as a substitute for this view. */
export function strategyFromPrepared(def: StrategyDef, prepared: PreparedSavedStrategy): ParamsStrategy {
  if (def.id !== prepared.sourceStrategyId || def.strategy_hash !== prepared.sourceStrategyHash) {
    throw new Error('載入回應與所選來源策略不一致');
  }
  const declared = manualNumericPolicy(JSON.parse(def.original_definition_json));
  const interpreted = manualNumericPolicy(JSON.parse(prepared.interpretedDefinitionJson));
  if (prepared.numericPolicy !== declared || interpreted !== declared) {
    throw new Error('載入回應與來源策略數值版本不一致');
  }
  return strategyFromDef({ ...def, original_definition_json: prepared.interpretedDefinitionJson });
}

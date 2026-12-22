// FEAT-ROBUSTNESS-001 (roadmap F3, F7) — what was tried since the app was
// opened. Pure, and kept in memory only: closing the app forgets it.
//
// The number of tries matters as much as the best result: the best of many
// tries looks good by luck alone, and nothing on the page used to count them.
import { datasetCandleKey, type CompletedRun } from './runArtifact';
import type { ParamsStrategy } from './strategy';
import type { Metrics } from '../core/metrics';
import type { StrategyDef } from '../tauri-client/commands';

/** One finished backtest: its inputs and its numbers, without the trades and
 *  the equity curve, so that a long session stays small. */
export interface SessionRun {
  /** 1 for the first run of the session. */
  no: number;
  finishedAt: number;
  datasetKey: string;
  datasetName: string;
  strategyName: string;
  strategyHash: string;
  strategy: ParamsStrategy;
  sourceStrategy: StrategyDef | null;
  full: Metrics;
  /** Null when Holdout was off. */
  outSample: Metrics | null;
}

export function sessionRun(run: CompletedRun, about: { no: number; finishedAt: number; strategyName: string }): SessionRun {
  const { dataset, strategy } = run.context;
  return {
    ...about,
    datasetKey: datasetCandleKey(dataset.id, dataset.hash),
    datasetName: `${dataset.symbol} · ${dataset.interval} · ${dataset.barCount} 根`,
    strategyHash: run.strategyHash,
    strategy,
    sourceStrategy: run.sourceStrategy ?? null,
    full: run.result.metrics,
    outSample: run.holdoutResult?.outSample.metrics ?? null,
  };
}

/** How many different strategies were run on a dataset. Running one again is
 *  not another try: the engine is deterministic. */
export function strategiesTried(runs: readonly SessionRun[], datasetKey: string): number {
  return new Set(runs.filter((run) => run.datasetKey === datasetKey).map((run) => run.strategyHash)).size;
}

/** The settings that differ, in the order the strategy lists them. */
export function changedSettings(before: ParamsStrategy, after: ParamsStrategy): (keyof ParamsStrategy)[] {
  const keys = Object.keys({ ...before, ...after }) as (keyof ParamsStrategy)[];
  return keys.filter((key) => JSON.stringify(before[key]) !== JSON.stringify(after[key]));
}

/** Pick a run for comparison, or drop it. Two at most: a third replaces the
 *  older pick. */
export function togglePick(picked: readonly number[], no: number): number[] {
  return picked.includes(no) ? picked.filter((other) => other !== no) : [...picked, no].slice(-2);
}

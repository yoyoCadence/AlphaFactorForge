// FEAT-UI-STATE-001 — what the workspace looks like when it is opened again:
// the selected dataset, the strategy draft, Holdout, chart overlays, and which
// sections are open. Pure; `components/RememberedState` loads and saves it.
//
// Results are not part of it: a result belongs to a run, and running again gives
// the same one.

import type { OverlayToggles } from '../charts/CandleChart';
import { defaultStrategy, type ParamsStrategy } from './strategy';
import { strategyFromDefinition } from './strategyLibrary';

export interface WorkspaceState {
  datasetId: number | null;
  strategy: ParamsStrategy;
  strategyName: string;
  /** The saved strategy the draft was made from; a new version names it as its parent. */
  sourceStrategyId: number | null;
  holdout: boolean;
  holdoutPct: number;
  overlays: OverlayToggles;
  metricsOpen: boolean;
  tradesOpen: boolean;
  stressOpen: boolean;
  sweepOpen: boolean;
  discoveryOpen: boolean;
  campaignOpen: boolean;
  resultsOpen: boolean;
  historyOpen: boolean;
}

export function defaultWorkspaceState(): WorkspaceState {
  return {
    datasetId: null,
    strategy: defaultStrategy(),
    strategyName: '',
    sourceStrategyId: null,
    holdout: false,
    holdoutPct: 30,
    overlays: { ma: true, ema: false, bb: false, rsi: true, vol: true, trades: true, volUpDown: false },
    metricsOpen: false,
    tradesOpen: false,
    stressOpen: false,
    sweepOpen: false,
    discoveryOpen: false,
    campaignOpen: false,
    resultsOpen: false,
    historyOpen: false,
  };
}

const isRowId = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) > 0;

/** Read a stored state. Whatever is missing or unusable keeps its default, so an
 *  older, newer or damaged text costs that part and nothing else. */
export function readWorkspaceState(text: string | null): WorkspaceState {
  const state = defaultWorkspaceState();
  let stored: Record<string, unknown>;
  try {
    stored = Object(JSON.parse(text ?? '{}'));
  } catch {
    return state;
  }
  for (const key of Object.keys(state) as (keyof WorkspaceState)[]) {
    if (typeof state[key] === 'boolean' && typeof stored[key] === 'boolean') Object.assign(state, { [key]: stored[key] });
  }
  if (isRowId(stored.datasetId)) state.datasetId = stored.datasetId;
  if (typeof stored.holdoutPct === 'number') state.holdoutPct = Math.min(90, Math.max(5, stored.holdoutPct));
  const overlays = Object(stored.overlays) as Record<string, unknown>;
  for (const key of Object.keys(state.overlays) as (keyof OverlayToggles)[]) {
    if (typeof overlays[key] === 'boolean') state.overlays[key] = overlays[key];
  }
  // The draft, its name and its source belong together.
  try {
    state.strategy = strategyFromDefinition(stored.strategy);
    if (typeof stored.strategyName === 'string') state.strategyName = stored.strategyName;
    if (isRowId(stored.sourceStrategyId)) state.sourceStrategyId = stored.sourceStrategyId;
  } catch {
    // Keep the default strategy.
  }
  return state;
}

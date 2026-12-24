// The contract versions that judge a candidate always move together
// (docs/plans/gate-v2-v1.md §4.4). A run config pins `gate` and `randomEntry`;
// the versions of the records follow from them.

import { GATE_CONTRACT_VERSION, GATE_V2_CONTRACT_VERSION } from './gate';
import { RANDOM_ENTRY_V2_CONTRACT_VERSION } from './randomEntryV2';

/** Runs recorded before 2026-12-23. They stay resumable and reproducible. */
export const JUDGE_V1 = {
  gate: GATE_CONTRACT_VERSION,
  randomEntry: 'random-entry-v1',
  benchmarkRecord: 'bench-record-v1',
  validationRecord: 'validation-record-v2',
} as const;

/** Every new run. */
export const JUDGE_V2 = {
  gate: GATE_V2_CONTRACT_VERSION,
  randomEntry: RANDOM_ENTRY_V2_CONTRACT_VERSION,
  benchmarkRecord: 'bench-record-v2',
  validationRecord: 'validation-record-v3',
} as const;

export const JUDGES = [JUDGE_V1, JUDGE_V2] as const;
export type JudgeVersions = (typeof JUDGES)[number];

/** The two entries of a run config's `contracts` that select a judge. */
export const NEW_RUN_JUDGE_PINS = { randomEntry: JUDGE_V2.randomEntry, gate: JUDGE_V2.gate } as const;

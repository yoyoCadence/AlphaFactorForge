// FEAT-ROBUSTNESS-001 F2 — reasons to distrust a backtest. Pure.
//
// The rules and their numbers live only here. They were agreed with the
// maintainer: docs/plans/overfit-risk-flags-v1.md. There is no total score and no
// green light, because finding nothing proves nothing: in simulation a strategy
// whose edge is gone escapes the out-of-sample rule half of the time.

import { fmtNum, fmtPct } from './resultsExplorer';
import type { CompletedRun } from './runArtifact';
import { SWEEP_METRIC_LABEL } from './paramSweep';
import { describeSweepContext, sameSweepContext, type CompletedSweep } from './sweepArtifact';
import { sweepNeutral } from './sweepHeat';
import { GAP_LABEL, neighbourhoodFloor } from './sweepStability';
import type { StressResult } from './tradeStress';

export type RiskLevel = 'red' | 'yellow' | 'none' | 'unknown';

export interface RiskFlag {
  id: 'trades' | 'decay' | 'neighbours' | 'exposure' | 'luck';
  name: string;
  /** The rule, for the help text. */
  rule: string;
  level: RiskLevel;
  /** What was measured, or why nothing could be. */
  finding: string;
}

/** A sweep, and how many trades its cells need to count. */
export interface SweepEvidence {
  completed: CompletedSweep;
  minTrades: number;
}

const FEW_TRADES = { red: 10, yellow: 30 };
const DECAY = { minTrades: 10, redTrades: 30, keeps: 0.5 };
const NEIGHBOUR_KEEPS = 0.5;
const EXPOSURE = { low: 0.05, high: 0.95 };
const LOSING_REDRAWS = { red: 0.25, yellow: 0.1 };

const percent = (share: number) => `${share * 100}%`;

export const RISK_RULES: Record<RiskFlag['id'], { name: string; rule: string }> = {
  trades: {
    name: '交易筆數',
    rule: `全期少於 ${FEW_TRADES.red} 筆是紅燈，少於 ${FEW_TRADES.yellow} 筆是黃燈。交易越少，結果越可能只是運氣。`,
  },
  decay: {
    name: '樣本外衰退',
    rule: `比較每筆交易的平均報酬。樣本外轉為虧損：滿 ${DECAY.redTrades} 筆是紅燈，不到是黃燈。樣本外仍賺，但不到樣本內的 ${percent(DECAY.keeps)}：黃燈。樣本外少於 ${DECAY.minTrades} 筆時無法判斷。不比淨報酬，因為兩段長度不同。`,
  },
  neighbours: {
    name: '參數孤島',
    rule: `看參數掃描中，這組參數和相鄰組合裡最差的一個。虧損是紅燈，不到這一組的 ${percent(NEIGHBOUR_KEEPS)} 是黃燈。只適用以淨報酬、夏普或卡瑪做的掃描。`,
  },
  exposure: {
    name: '曝險',
    rule: `持倉的 K 線超過 ${percent(EXPOSURE.high)} 是黃燈：幾乎一直持倉，績效多半來自行情本身。少於 ${percent(EXPOSURE.low)} 也是黃燈：結果只靠很少的 K 線。`,
  },
  luck: {
    name: '交易運氣',
    rule: `從這次的交易隨機重抽同樣筆數，看有多少次變成虧損。超過 ${percent(LOSING_REDRAWS.red)} 是紅燈，超過 ${percent(LOSING_REDRAWS.yellow)} 是黃燈。明細在下方的壓力測試。`,
  },
};

type Verdict = Pick<RiskFlag, 'level' | 'finding'>;
const unknown = (finding: string): Verdict => ({ level: 'unknown', finding });

export function fewTrades(trades: number): Verdict {
  return { level: trades < FEW_TRADES.red ? 'red' : trades < FEW_TRADES.yellow ? 'yellow' : 'none', finding: `${trades} 筆` };
}

interface SampleTrades {
  avgTradeReturn: number;
  tradeCount: number;
}

export function outOfSampleDecay(samples: { inSample: SampleTrades; outSample: SampleTrades } | null): Verdict {
  if (!samples) return unknown('沒有開啟 Holdout');
  const { inSample, outSample } = samples;
  if (outSample.tradeCount < DECAY.minTrades) return unknown(`樣本外只有 ${outSample.tradeCount} 筆交易`);
  if (inSample.avgTradeReturn <= 0) return unknown('樣本內就沒有獲利，無從比較');
  const loses = outSample.avgTradeReturn < 0;
  return {
    level: loses && outSample.tradeCount >= DECAY.redTrades ? 'red'
      : loses || outSample.avgTradeReturn < DECAY.keeps * inSample.avgTradeReturn ? 'yellow' : 'none',
    finding: `每筆平均：樣本內 ${fmtPct(inSample.avgTradeReturn)}，樣本外 ${fmtPct(outSample.avgTradeReturn)}（${outSample.tradeCount} 筆）`,
  };
}

export function luckyParameters(context: CompletedRun['context'], sweep: SweepEvidence | null): Verdict {
  if (!sweep) return unknown('沒有參數掃描可以對照');
  const { completed: { context: swept, result }, minTrades } = sweep;
  const { metric, xs, ys, grid, xKey, yKey } = result;
  const col = xs.indexOf(context.strategy[xKey]);
  const row = yKey === null ? 0 : ys.indexOf(context.strategy[yKey]);
  // The same comparison that decides whether the sweep itself is still valid.
  const sameInputs = sameSweepContext(describeSweepContext({ run: context, config: swept.config }), swept);
  if (!sameInputs || col < 0 || row < 0) return unknown('目前的掃描沒有測過這組參數');
  // Losing and earning can only be told apart where break-even is zero.
  if (sweepNeutral(metric) !== 0) return unknown('掃描的指標不是淨報酬、夏普或卡瑪');
  const around = neighbourhoodFloor(grid, row, col, minTrades);
  if ('gap' in around) return unknown(GAP_LABEL[around.gap]);
  const own = grid[row][col].metric!; // a neighbourhood with a worst value has no empty cell
  const show = metric === 'net' ? fmtPct : fmtNum;
  return {
    level: around.worst < 0 ? 'red' : around.worst < NEIGHBOUR_KEEPS * own ? 'yellow' : 'none',
    finding: `${SWEEP_METRIC_LABEL[metric]}：這一組 ${show(own)}，它和鄰格中最差的是 ${show(around.worst)}`,
  };
}

export function extremeExposure(exposure: number): Verdict {
  return { level: exposure > EXPOSURE.high || exposure < EXPOSURE.low ? 'yellow' : 'none', finding: `${fmtPct(exposure)} 的 K 線有持倉` };
}

/** `stress` is null below two trades, and undefined until it is known. */
export function luckOfTrades(stress: Pick<StressResult, 'redrawn'> | null | undefined, error?: string): Verdict {
  if (error !== undefined) return unknown('壓力測試失敗');
  if (stress === undefined) return unknown('計算中…');
  if (stress === null) return unknown('至少要有 2 筆交易');
  const { losing } = stress.redrawn;
  return {
    level: losing > LOSING_REDRAWS.red ? 'red' : losing > LOSING_REDRAWS.yellow ? 'yellow' : 'none',
    finding: `重抽後 ${fmtNum(losing * 100, 1)}% 變成虧損`,
  };
}

export function assessOverfitRisk(
  { context, result, holdoutResult }: Pick<CompletedRun, 'context' | 'result' | 'holdoutResult'>,
  sweep: SweepEvidence | null,
  stress: { stress?: StressResult | null; error?: string },
): RiskFlag[] {
  const { tradeCount, exposure } = result.metrics;
  const verdicts: Record<RiskFlag['id'], Verdict> = {
    trades: fewTrades(tradeCount),
    decay: outOfSampleDecay(holdoutResult && { inSample: holdoutResult.inSample.metrics, outSample: holdoutResult.outSample.metrics }),
    neighbours: luckyParameters(context, sweep),
    exposure: extremeExposure(exposure),
    luck: luckOfTrades(stress.stress, stress.error),
  };
  return (Object.keys(verdicts) as RiskFlag['id'][]).map((id) => ({ id, ...RISK_RULES[id], ...verdicts[id] }));
}

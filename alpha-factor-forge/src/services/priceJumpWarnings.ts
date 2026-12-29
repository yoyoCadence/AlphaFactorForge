// RAW-SPLIT-GUARD-001 — what a reader should know when prices step without
// trading (core/market-data/priceJump.ts). Pure.

import type { PriceJump } from '../core/market-data/priceJump';
import { fmtTime } from './resultsExplorer';

/** Enough digits to recognise the price, and no long tail. */
const short = (price: number) => Number(price.toPrecision(5));

/** One line however many steps there are, because the first already spoils the
 *  result. Empty when there are none. */
export function priceJumpWarnings(jumps: readonly PriceJump[]): string[] {
  if (jumps.length === 0) return [];
  const { time, from, to } = jumps[0];
  const more = jumps.length > 1 ? `，另有 ${jumps.length - 1} 處` : '';
  return [`${fmtTime(time)} UTC 價格從 ${short(from)} 跳到 ${short(to)}${more}。這像是分割或換幣，不是行情，但回測會算成盈虧。請改用調整後的價格，或只用其中一段資料`];
}

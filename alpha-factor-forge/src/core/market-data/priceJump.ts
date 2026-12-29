// RAW-SPLIT-GUARD-001 — price steps between two bars that no trading produced:
// a split, a redenominated token, or another coin under the same symbol. A
// backtest counts such a step as profit or loss.
//
// `src-tauri/src/discovery_core/price_jump.rs` is the exact Rust mirror; the two
// share fixtures/rs-core/price-jump-v1.json. Pure: no React, DOM, IO or wording.

/** In 71,887 daily steps of 65 Binance markets the largest real one was 1.28,
 *  and the smallest that was not real was 100. ETFs can gap more than coins. */
export const JUMP_FACTOR = 1.6;

/** Trading stops for days around such a change. After a longer hole the price
 *  may simply have moved, and the hole itself is reported elsewhere. */
export const LONGEST_PAUSE_MS = 30 * 86_400_000;

export interface PriceJump {
  /** When the bar after the step opens. */
  time: number;
  /** The close before it, and its open. */
  from: number;
  to: number;
}

/** Steps between neighbouring bars, which must be in ascending order. */
export function findPriceJumps(candles: readonly { t: number; o: number; c: number }[]): PriceJump[] {
  const jumps: PriceJump[] = [];
  for (let i = 1; i < candles.length; i++) {
    const { t: time, o: to } = candles[i];
    const { t: before, c: from } = candles[i - 1];
    if (time - before > LONGEST_PAUSE_MS) continue;
    if (to >= from * JUMP_FACTOR || from >= to * JUMP_FACTOR) jumps.push({ time, from, to });
  }
  return jumps;
}

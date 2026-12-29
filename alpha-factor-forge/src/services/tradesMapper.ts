// THE single camelCase ClosedTrade -> snake_case TradeRow mapping.
//
// Persistence callers use this module instead of duplicating field mappings.
// `bars` has no Phase A SQLite column. Rows saved before TRADE-REASON-001 have
// a NULL reason; it cannot be recovered without running the backtest again.

import type { ClosedTrade } from '../core/metrics';
import type { TradeRow } from '../tauri-client/commands';

export function tradeToRow(trade: ClosedTrade): TradeRow {
  return {
    entry_time: trade.entryTime,
    exit_time: trade.exitTime,
    side: trade.side,
    entry_price: trade.entryPrice,
    exit_price: trade.exitPrice,
    pnl: trade.pnl,
    pnl_pct: trade.pnlPct,
    reason: trade.reason,
  };
}

export function tradesToRows(trades: ClosedTrade[]): TradeRow[] {
  return trades.map(tradeToRow);
}

//! RAW-SPLIT-GUARD-001: price steps between two bars that no trading produced:
//! a split, a redenominated token, or another coin under the same symbol. A
//! backtest counts such a step as profit or loss.
//!
//! Exact mirror of `src/core/market-data/priceJump.ts`, which says where the two
//! numbers come from. Both read `fixtures/rs-core/price-jump-v1.json`.

use super::types::Candle;

pub const JUMP_FACTOR: f64 = 1.6;
pub const LONGEST_PAUSE_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriceJump {
    /// When the bar after the step opens.
    pub time: i64,
    /// The close before it, and its open.
    pub from: f64,
    pub to: f64,
}

/// Steps between neighbouring bars, which must be in ascending order.
pub fn price_jumps(candles: &[Candle]) -> impl Iterator<Item = PriceJump> + '_ {
    candles.windows(2).filter_map(|pair| {
        let (from, to) = (pair[0].close, pair[1].open);
        let near = pair[1].timestamp - pair[0].timestamp <= LONGEST_PAUSE_MS;
        let step = to >= from * JUMP_FACTOR || from >= to * JUMP_FACTOR;
        (near && step).then_some(PriceJump {
            time: pair[1].timestamp,
            from,
            to,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_shared_case_is_judged_as_in_typescript() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/rs-core/price-jump-v1.json"))
                .unwrap();
        assert_eq!(fixture["constants"]["jumpFactor"], JUMP_FACTOR);
        assert_eq!(fixture["constants"]["longestPauseMs"], LONGEST_PAUSE_MS);
        let cases = fixture["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 11);
        for case in cases {
            let bars: Vec<Candle> = case["bars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|bar| {
                    let (open, close) = (bar[1].as_f64().unwrap(), bar[2].as_f64().unwrap());
                    Candle {
                        timestamp: bar[0].as_i64().unwrap(),
                        open,
                        high: open.max(close),
                        low: open.min(close),
                        close,
                        volume: 1.0,
                    }
                })
                .collect();
            let expected: Vec<PriceJump> = case["jumps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|index| index.as_u64().unwrap() as usize)
                .map(|index| PriceJump {
                    time: bars[index].timestamp,
                    from: bars[index - 1].close,
                    to: bars[index].open,
                })
                .collect();
            assert_eq!(
                price_jumps(&bars).collect::<Vec<_>>(),
                expected,
                "{}",
                case["name"]
            );
        }
    }
}

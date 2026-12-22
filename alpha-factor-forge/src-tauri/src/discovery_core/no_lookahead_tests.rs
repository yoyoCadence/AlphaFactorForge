//! TEST-NO-LOOKAHEAD-001: no Rust signal or indicator may read a bar that has
//! not happened yet. For every bar count `k`, the first `k` results computed
//! from all bars must equal the results computed from only the first `k` bars,
//! and must not change when every later bar is replaced.
//!
//! The parity fixtures pin a few concrete cases; this states the rule itself
//! for every indicator, params signal and DSL node a discovery run can use.
//! The TypeScript twin is `src/services/noLookahead.test.ts`.

use serde_json::{json, Value};

use super::dsl::{build_dsl_signals, STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSION_V2};
use super::indicators::{
    atr, bbands, ema, highest, lowest, macd, roc, rsi, sma, stddev, true_range, wma,
};
use super::prng::Mulberry32;
use super::signals::{build_params_signals, ParamsSignalConfig};
use super::types::Candle;

const BARS: usize = 160;
const SEEDS: [u32; 3] = [1, 2, 3];

/// A volatile walk: strong enough swings that every signal fires.
fn walk(seed: u32) -> Vec<Candle> {
    let mut rand = Mulberry32::new(seed);
    let mut price = 100.0_f64;
    (0..BARS)
        .map(|index| {
            let open = price;
            let drift = (rand.next_f64() - 0.5) * 0.08 + (index as f64 / 9.0).sin() * 0.015;
            let close = (open * (1.0 + drift)).max(1.0);
            let high = open.max(close) * (1.0 + rand.next_f64() * 0.01);
            let low = open.min(close) * (1.0 - rand.next_f64() * 0.01);
            price = close;
            Candle {
                timestamp: index as i64 * 3_600_000,
                open,
                high,
                low,
                close,
                volume: 100.0 + rand.next_f64() * 200.0,
            }
        })
        .collect()
}

/// Every output as bits, so NaN warm-up values compare too.
type Outputs = Vec<Vec<u64>>;

fn bits(series: &[f64]) -> Vec<u64> {
    series.iter().map(|value| value.to_bits()).collect()
}

fn flags(series: &[bool]) -> Vec<u64> {
    series.iter().map(|value| u64::from(*value)).collect()
}

/// The first result that depends on a later bar, if any.
fn first_leak(compute: &dyn Fn(&[Candle]) -> Outputs, candles: &[Candle]) -> Option<String> {
    let full = compute(candles);
    // Prices far outside the walk, so any read of a later bar changes a result.
    let other: Vec<Candle> = walk(99)
        .into_iter()
        .map(|bar| Candle {
            open: bar.open * 7.0,
            high: bar.high * 7.0,
            low: bar.low * 7.0,
            close: bar.close * 7.0,
            volume: bar.volume * 7.0,
            ..bar
        })
        .collect();
    for known in 1..candles.len() {
        let truncated = candles[..known].to_vec();
        let replaced = [&candles[..known], &other[known..]].concat();
        for (name, input) in [("truncated", truncated), ("replaced", replaced)] {
            for (series, (got, want)) in compute(&input).iter().zip(&full).enumerate() {
                if let Some(bar) = (0..known).find(|bar| got[*bar] != want[*bar]) {
                    return Some(format!(
                        "series {series}, bar {bar}, {known} bars known, {name}"
                    ));
                }
            }
        }
    }
    None
}

fn assert_no_leak(name: &str, compute: &dyn Fn(&[Candle]) -> Outputs) {
    for seed in SEEDS {
        assert_eq!(
            first_leak(compute, &walk(seed)),
            None,
            "{name}, seed {seed}"
        );
    }
}

/// Fails when the signals never fire, because the check would then be empty.
fn assert_signals(name: &str, compute: &dyn Fn(&[Candle]) -> Outputs) {
    let fires = |seed: &u32| {
        compute(&walk(*seed))
            .iter()
            .flatten()
            .any(|flag| *flag == 1)
    };
    assert!(SEEDS.iter().any(fires), "{name} never fires");
    assert_no_leak(name, compute);
}

fn column(candles: &[Candle], pick: fn(&Candle) -> f64) -> Vec<f64> {
    candles.iter().map(pick).collect()
}

fn closes(candles: &[Candle]) -> Vec<f64> {
    column(candles, |bar| bar.close)
}

#[test]
fn the_check_detects_a_one_bar_leak_and_a_whole_series_rescale() {
    let next_bar = |candles: &[Candle]| {
        let close = closes(candles);
        let up = |bar: usize| close.get(bar + 1).is_some_and(|next| *next > close[bar]);
        vec![flags(&(0..close.len()).map(up).collect::<Vec<_>>())]
    };
    let rescaled = |candles: &[Candle]| {
        let close = closes(candles);
        let max = close.iter().copied().fold(f64::MIN, f64::max);
        vec![bits(
            &close.iter().map(|value| value / max).collect::<Vec<_>>(),
        )]
    };
    assert!(first_leak(&next_bar, &walk(1)).is_some());
    assert!(first_leak(&rescaled, &walk(1)).is_some());
}

#[test]
fn no_indicator_reads_a_future_bar() {
    type Single = fn(&[f64], usize) -> Vec<f64>;
    let single: [(&str, Single); 8] = [
        ("sma", sma),
        ("ema", ema),
        ("wma", wma),
        ("rsi", rsi),
        ("stddev", stddev),
        ("highest", highest),
        ("lowest", lowest),
        ("roc", roc),
    ];
    for (name, indicator) in single {
        assert_no_leak(name, &|candles| vec![bits(&indicator(&closes(candles), 7))]);
    }
    assert_no_leak("macd", &|candles| {
        let output = macd(&closes(candles), 4, 9, 3);
        vec![bits(&output.macd), bits(&output.signal), bits(&output.hist)]
    });
    assert_no_leak("bbands", &|candles| {
        let output = bbands(&closes(candles), 7, 2.0);
        vec![
            bits(&output.middle),
            bits(&output.upper),
            bits(&output.lower),
        ]
    });
    assert_no_leak("true_range and atr", &|candles| {
        let high = column(candles, |bar| bar.high);
        let low = column(candles, |bar| bar.low);
        let close = closes(candles);
        vec![
            bits(&true_range(&high, &low, &close).unwrap()),
            bits(&atr(&high, &low, &close, 7).unwrap()),
        ]
    });
}

#[test]
fn no_params_signal_reads_a_future_bar() {
    for id in [
        "maCrossUp",
        "maCrossDown",
        "emaCrossUp",
        "emaCrossDown",
        "priceAboveSlow",
        "priceBelowSlow",
        "rsiOversold",
        "rsiOverbought",
        "macdCrossUp",
        "macdCrossDown",
        "bbLowerTouch",
        "bbUpperTouch",
    ] {
        // Short periods, so warm-up ends early and most bars are compared.
        let config: ParamsSignalConfig = serde_json::from_value(json!({
            "fastMA": 3, "slowMA": 8, "emaPeriod": 10,
            "rsiPeriod": 5, "rsiBuy": 40, "rsiSell": 60,
            "macdFast": 4, "macdSlow": 9, "macdSignal": 3,
            "bbPeriod": 8, "bbMult": 1,
            "entrySig": id, "exitSig": id
        }))
        .unwrap();
        assert_signals(id, &|candles| {
            let signals = build_params_signals(candles, &config).unwrap();
            vec![flags(&signals.entry), flags(&signals.exit)]
        });
    }
}

#[test]
fn no_dsl_node_reads_a_future_bar() {
    let close = json!({"ind": "CLOSE"});
    let slow = json!({"ind": "SMA", "src": "CLOSE", "len": 6});
    let num = |value: f64| json!({"op": "CONST", "v": value});
    let op = |name: &str, args: &[&Value]| json!({"op": name, "args": args});

    let mut trees: Vec<(String, Value, Value)> = Vec::new();
    for name in [
        "EMA", "SMA", "WMA", "RSI", "ROC", "ATR", "STDDEV", "HIGHEST", "LOWEST", "CLOSE", "OPEN",
        "HIGH", "LOW", "HLC3",
    ] {
        let leaf = match name {
            "CLOSE" | "OPEN" | "HIGH" | "LOW" | "HLC3" => json!({"ind": name}),
            "ATR" => json!({"ind": name, "len": 5}),
            _ => json!({"ind": name, "src": "CLOSE", "len": 5}),
        };
        // Against its own value two bars ago: needs no knowledge of its scale.
        let past = json!({"op": "SHIFT", "args": [leaf], "n": 2});
        trees.push((
            name.into(),
            op("GT", &[&leaf, &past]),
            op("CROSS_DOWN", &[&leaf, &past]),
        ));
    }
    let weak = op(
        "LT",
        &[&json!({"ind": "RSI", "src": "CLOSE", "len": 5}), &num(45.0)],
    );
    trees.push((
        "logic".into(),
        op("AND", &[&op("GTE", &[&close, &slow]), &op("NOT", &[&weak])]),
        op(
            "OR",
            &[
                &op("LTE", &[&close, &op("MUL", &[&slow, &num(0.97)])]),
                &op("CROSS_UP", &[&close, &slow]),
            ],
        ),
    ));
    trees.push((
        "trend".into(),
        json!({"op": "RISING", "args": [close], "n": 3}),
        json!({"op": "FALLING", "args": [slow], "n": 3}),
    ));
    trees.push((
        "shifted condition".into(),
        json!({"op": "SHIFT", "args": [op("GT", &[&close, &slow])], "n": 2}),
        json!({"op": "SHIFT", "args": [op("LT", &[&close, &slow])], "n": 1}),
    ));
    trees.push((
        "arithmetic".into(),
        op(
            "GT",
            &[
                &op("ABS", &[&op("SUB", &[&close, &slow])]),
                &op("DIV", &[&slow, &num(20.0)]),
            ],
        ),
        op(
            "LT",
            &[
                &op("MIN", &[&close, &slow]),
                &op("MAX", &[&op("ADD", &[&close, &num(-2.0)]), &slow]),
            ],
        ),
    ));
    trees.push((
        "clamp".into(),
        op(
            "GT",
            &[&op("CLAMP", &[&close, &num(50.0), &num(150.0)]), &slow],
        ),
        op("NOT", &[&op("GT", &[&close, &slow])]),
    ));

    for version in [STRATEGY_DSL_VERSION, STRATEGY_DSL_VERSION_V2] {
        for (name, entry, exit) in &trees {
            let dsl = json!({
                "version": version, "name": "no lookahead", "params": {},
                "entry": entry, "exit": exit
            });
            assert_signals(&format!("{version} {name}"), &|candles| {
                let signals = build_dsl_signals(candles, &dsl).unwrap();
                vec![flags(&signals.entry), flags(&signals.exit)]
            });
        }
    }
}

//! The per-candidate split identity: its reserved size before the gate and
//! its construction after warmup, from the warmup's own embargo derivation.
//!
//! Maintainer decision 2026-12-13 (option 1, contract §3 `R(split)`): the exact
//! identity size depends on the embargo, which is warmup analysis that may only
//! run after the joint reservation. So the gate reserves the widest identity the
//! declaration allows (every number the embargo decides takes 20 bytes, every
//! optional part its present form), and the built identity is checked to stay
//! within it.
use alpha_factor_forge::discovery_core::{
    config::ResolvedDiscoveryConfig,
    embargo::EmbargoDerivation,
    split::plan_validation_split,
    walk_forward::{evaluate_walk_forward_plan, WalkForwardPlan, WALK_FORWARD_VERSION},
};
use serde_json::{json, Value};

use super::super::market::measure::{number, text};
use super::{add, mul};
use crate::error::AppResult;

/// The widest decimal integer an unknown `i64`/`u64` field can serialize to.
const NUMBER: usize = 20;

fn object(fields: &[(&str, usize)]) -> AppResult<usize> {
    let mut n = add(2, fields.len().saturating_sub(1))?;
    for (key, value) in fields {
        n = add(add(add(n, text(key)?)?, 1)?, *value)?;
    }
    Ok(n)
}

fn range() -> AppResult<usize> {
    object(&[("count", NUMBER), ("from", NUMBER), ("to", NUMBER)])
}

/// Reserved (canonical bytes, constructed nodes) of one identity document
/// `trial_split_identity` builds, before the `{identity, version}` wrapper.
pub(super) fn reserve(
    config: &ResolvedDiscoveryConfig,
    candle_count: i64,
) -> AppResult<(usize, usize)> {
    let total = number(candle_count)?;
    let contracts = object(&[
        ("embargo", text(&config.contracts.embargo)?),
        ("split", text(&config.contracts.split)?),
    ])?;
    let embargo = object(&[
        ("embargoBars", NUMBER),
        ("holdingAllowanceBars", NUMBER),
        ("maxSignalLookbackBars", NUMBER),
    ])?;
    let r = range()?;
    let split = object(&[
        ("embargoBars", NUMBER),
        ("test", r),
        ("totalBars", NUMBER),
        ("train", r),
        ("trainValidationEmbargo", r),
        ("usableBars", NUMBER),
        ("validation", r),
        ("validationTestEmbargo", r),
    ])?;
    let mut nodes = 1 + 3 + 4 + 1 + 24 + 1;
    let walk_forward = match config.walk_forward {
        None => {
            nodes += 1;
            4
        }
        Some(input) => {
            let declaration = object(&[
                ("foldCount", number(input.fold_count)?),
                ("foldValidationBars", number(input.fold_validation_bars)?),
                ("minimumTrainBars", number(input.minimum_train_bars)?),
            ])?;
            let folds = usize::try_from(input.fold_count).map_err(|_| super::invalid())?;
            let fold = object(&[
                ("embargo", r),
                ("index", NUMBER),
                ("train", r),
                ("validation", r),
            ])?;
            let fold_list = add(add(2, folds.saturating_sub(1))?, mul(folds, fold)?)?;
            let reasons = add(
                add(3, text("insufficient_outer_history")?)?,
                text("insufficient_train_history")?,
            )?;
            let plan = object(&[
                ("embargoBars", NUMBER),
                ("foldCount", number(input.fold_count)?),
                ("foldValidationBars", number(input.fold_validation_bars)?),
                ("minimumTrainBars", number(input.minimum_train_bars)?),
                ("totalBars", total),
            ])?;
            let report = object(&[
                ("availableTrainBars", NUMBER),
                ("contractVersion", text(WALK_FORWARD_VERSION)?),
                ("folds", fold_list),
                ("outerTrain", r),
                ("plan", plan),
                ("reasons", reasons),
                ("requiredTrainBars", NUMBER),
                ("status", text("NOT_ELIGIBLE")?),
            ])?;
            // walkForward object, declaration (1+3), report: object, version,
            // plan (1+5), status, reasons (1+2), outerTrain (4), two counts,
            // folds (1 + 14 per fold).
            nodes = add(nodes, 1 + 4 + 1 + 1 + 6 + 1 + 3 + 4 + 2 + 1)?;
            nodes = add(nodes, mul(14, folds)?)?;
            object(&[("declaration", declaration), ("report", report)])?
        }
    };
    let bytes = object(&[
        ("contracts", contracts),
        ("embargo", embargo),
        (
            "holdingAllowanceBars",
            number(config.embargo.holding_allowance_bars)?,
        ),
        ("split", split),
        ("totalBars", total),
        ("walkForward", walk_forward),
    ])?;
    Ok((bytes, nodes))
}

/// `execution::trial_split_identity`, with the embargo the warmup already
/// derived for this candidate instead of a second strategy parse.
pub(super) fn identity(
    config: &ResolvedDiscoveryConfig,
    embargo: &EmbargoDerivation,
    candle_count: usize,
) -> Value {
    let split = i64::try_from(candle_count)
        .ok()
        .and_then(|total| plan_validation_split(total, embargo.embargo_bars).ok());
    let walk_forward = config.walk_forward.map(|input| {
        let report = (|| {
            evaluate_walk_forward_plan(&WalkForwardPlan {
                total_bars: u64::try_from(candle_count).ok()?,
                embargo_bars: u64::try_from(embargo.embargo_bars).ok()?,
                minimum_train_bars: input.minimum_train_bars,
                fold_validation_bars: input.fold_validation_bars,
                fold_count: input.fold_count,
            })
            .ok()
        })();
        json!({ "declaration": input, "report": report })
    });
    // The walk-forward value is moved in, not serialized a second time, so
    // every node of the returned tree is constructed exactly once.
    let mut identity = json!({
        "contracts": {
            "split": config.contracts.split,
            "embargo": config.contracts.embargo,
        },
        "totalBars": candle_count,
        "holdingAllowanceBars": config.embargo.holding_allowance_bars,
        "embargo": embargo,
        "split": split,
    });
    if let Value::Object(map) = &mut identity {
        map.insert("walkForward".into(), walk_forward.unwrap_or(Value::Null));
    }
    identity
}

//! NUMERIC-JSON-002b-1 (docs/plans/numeric-json-002b-v1.md §4.1): which
//! numbers survive the round trip the runner's own storage performs.
//!
//! The runner writes a document with `serde_json::to_string` and later reads
//! it back with serde_json's default parser, which is not always correctly
//! rounded. A number that comes back as a neighbouring binary64 changes the
//! candidate's identity (the start fails, after writing the candidates before
//! it) or the stored configuration (a paused run can no longer resume). This
//! module performs that exact round trip up front, so it refuses only numbers
//! that would really fail. It changes no identity, contract or stored byte.

use alpha_factor_forge::discovery_core::config::DISCOVERY_ENUMERATION_VERSION_V3;
use alpha_factor_forge::discovery_core::enumerate::EnumeratedCandidate;
use serde_json::{Number, Value};

use super::other;
use crate::error::AppResult;

/// Appended to every refusal of a number the caller wrote.
pub(crate) const STORABLE_NUMBER_ADVICE: &str = "write it with at most 15 significant digits";

/// The first number of a document that its stored form does not preserve.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnstorableNumber {
    /// Relative to the document, e.g. `bases[0].strategy.feePct`.
    pub path: String,
    pub value: Number,
    pub reread: Value,
}

impl std::fmt::Display for UnstorableNumber {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} {} does not survive storage (it is read back as {})",
            self.path, self.value, self.reread
        )
    }
}

/// Write `document` as the runner stores it, read it back as the runner
/// reads it, and return the first number that changed.
pub(crate) fn first_unstorable_number(document: &Value) -> AppResult<Option<UnstorableNumber>> {
    let reread: Value = serde_json::from_str(&serde_json::to_string(document)?)?;
    Ok(first_change(document, &reread, ""))
}

fn first_change(written: &Value, reread: &Value, path: &str) -> Option<UnstorableNumber> {
    match written {
        Value::Number(value) => {
            let same = reread
                .as_number()
                .is_some_and(|reread| same_number(value, reread));
            (!same).then(|| UnstorableNumber {
                path: path.to_owned(),
                value: value.clone(),
                reread: reread.clone(),
            })
        }
        Value::Array(items) => items.iter().enumerate().find_map(|(index, item)| {
            first_change(item, &reread[index], &format!("{path}[{index}]"))
        }),
        Value::Object(members) => members.iter().find_map(|(key, member)| {
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            first_change(member, &reread[key.as_str()], &path)
        }),
        _ => None,
    }
}

/// Same variant and, for a float, the same bits: `-0.0` is not `0.0`.
pub(super) fn same_number(left: &Number, right: &Number) -> bool {
    match (left.is_f64(), right.is_f64()) {
        (true, true) => left.as_f64().map(f64::to_bits) == right.as_f64().map(f64::to_bits),
        (false, false) => left == right,
        _ => false,
    }
}

/// Refuse a NEW run whose configuration or candidates hold such a number.
/// The configuration is checked first because its paths name what the caller
/// wrote; after that a candidate can differ only by a computed axis value.
/// Only the start path calls this: resume continues an existing run as is.
pub(super) fn refuse_unstorable_numbers(
    raw_config: &Value,
    candidates: &[EnumeratedCandidate],
) -> AppResult<()> {
    #[cfg(test)]
    if ADMIT_UNSTORABLE_NUMBERS_FOR_TESTS.with(std::cell::Cell::get) {
        return Ok(());
    }
    if let Some(number) = first_unstorable_number(raw_config)? {
        return Err(other(format!(
            "discoveryConfig.{number}: {STORABLE_NUMBER_ADVICE}"
        )));
    }
    for candidate in candidates {
        let Some(number) = first_unstorable_number(&candidate.strategy)? else {
            continue;
        };
        let (origin, advice) = if candidate.applied_axes.contains_key(&number.path) {
            (
                " (computed from its axis as min + i * step)",
                // v3 already rounds each value to a decimal that survives.
                if raw_config["contracts"]["enumeration"] == DISCOVERY_ENUMERATION_VERSION_V3 {
                    "change that axis's min or step".to_owned()
                } else {
                    format!(
                        "change that axis's min or step, or pin contracts.enumeration \"{DISCOVERY_ENUMERATION_VERSION_V3}\""
                    )
                },
            )
        } else {
            ("", STORABLE_NUMBER_ADVICE.to_owned())
        };
        return Err(other(format!(
            "discoveryConfig base \"{}\" candidate {} strategy.{number}{origin}: {advice}",
            candidate.base_id, candidate.index
        )));
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test seam only: lets a test create the kind of run that existed before
    /// this guard, to prove what it prevents and that resume is untouched.
    pub(super) static ADMIT_UNSTORABLE_NUMBERS_FOR_TESTS: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

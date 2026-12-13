//! Contract §6 on the coupled positive: every frozen lever point, and the
//! copy and analysis ceilings approached with lever batches of its own family.
//!
//! The coupled positive's measured base leaves a remainder the trial levers
//! cannot take (copy moves in steps of 4, analysis in steps of 2), so the
//! exact runs use the market recipes (`market_trial_boundaries.rs`). Here the
//! nearest reachable totals below the ceiling observe the whole run, and the
//! next reachable totals, exactly one over, refuse at the joint gate.
use super::*;
use crate::research::trial_ledger::{
    Admission, TrialBatchInput, TrialEventInput, TrialKind, TrialOrigin,
};

/// The target admission's batch and instrument in the case's workspace.
fn admission(case: &Case) -> (String, String) {
    let conn = case.produced.coupled.db().lock().unwrap();
    conn.query_row(
        "SELECT batch_id,instrument_id FROM campaign_run_admissions WHERE campaign_id=?",
        [&case.campaign_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

/// Appends one complete native Variant batch of `k` events to the target
/// family through the original registry writer. Its request id has `n` ASCII
/// bytes and ends with `tag`, so every lever batch has its own keys; only
/// lengths reach the work.
fn lever(case: &Case, k: usize, n: usize, tag: usize) {
    let (batch, instrument) = admission(case);
    let ledger = case.produced.registry();
    let payload: String = rusqlite::Connection::open(ledger.path())
        .unwrap()
        .query_row(
            "SELECT payload_json FROM trial_events WHERE batch_id=? ORDER BY seq LIMIT 1",
            [&batch],
            |r| r.get(0),
        )
        .unwrap();
    let p: Value = serde_json::from_str(&payload).unwrap();
    let field = |key: &str| p[key].as_str().map(str::to_owned);
    let suffix = format!("{tag:06}");
    assert!(n >= suffix.len());
    let request = "r".repeat(n - suffix.len()) + &suffix;
    let events = (0..k)
        .map(|i| TrialEventInput {
            kind: TrialKind::Variant,
            origin: TrialOrigin::Request {
                request_id: request.clone(),
                candidate_index: i as u64,
            },
            hypothesis_hash: field("hypothesisHash"),
            strategy_hash: field("strategyHash"),
            dataset_hash: field("datasetHash"),
            snapshot_id: field("snapshotId"),
            split_hash: field("splitHash"),
            seeds_hash: field("seedsHash"),
            engine_fingerprint_hash: field("engineFingerprintHash"),
            benchmark_id: None,
            benchmark_params_hash: None,
            reproduction_of: None,
            benchmark_evidence: None,
        })
        .collect();
    let input = TrialBatchInput {
        workspace_id: field("workspaceId").unwrap(),
        instrument_id: Some(instrument),
        tests_per_trial: match ledger.read_admission_count(&batch).unwrap() {
            Admission::Count(count) => count.tests_per_trial(),
            other => panic!("target admission {other:?}"),
        },
        events,
    };
    ledger.register_batch(&input).unwrap();
}

const COPY_LIMIT: usize = 67_108_864;
const ANALYSIS_LIMIT: usize = 268_435_456;
const LIMITS: [usize; 7] = [
    33_554_432,
    262_144,
    33_554_432,
    COPY_LIMIT,
    ANALYSIS_LIMIT,
    262_144,
    4_194_304,
];
const COPY: usize = 3;
const ANALYSIS: usize = 4;
const LONGEST_REQUEST: usize = 4043;
const SHORTEST_REQUEST: usize = 6;

/// One frozen lever's delta of `key` for `k` events and `n` request bytes.
fn frozen(k: usize, key: &str, n: usize) -> usize {
    let lever = design()["boundaryLevers"]["levers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["events"] == k)
        .unwrap()
        .clone();
    let at = |part: &str| lever[part][key].as_u64().unwrap() as usize;
    at("deltaAtRequestBytesZero") + at("deltaPerRequestByte") * n
}

/// Lever batches, as (events, request bytes), whose `key` deltas sum to
/// exactly `target`: batches of four events with `n` bytes, then at most two
/// trailing batches.
fn plan(key: &str, target: usize, n: usize) -> Vec<(usize, usize)> {
    let full = frozen(4, key, n);
    let fits = |k: usize, rest: usize| {
        let (zero, slope) = (frozen(k, key, 0), frozen(k, key, 1) - frozen(k, key, 0));
        (rest >= zero && (rest - zero) % slope == 0)
            .then(|| (rest - zero) / slope)
            .filter(|m| (SHORTEST_REQUEST..=LONGEST_REQUEST).contains(m))
    };
    for q in (0..=target / full).rev().take(4) {
        let rest = target - q * full;
        let mut batches = vec![(4, n); q];
        for k in 1..=4 {
            if let Some(m) = fits(k, rest) {
                batches.push((k, m));
                return batches;
            }
        }
        for k1 in 1..=4 {
            for m1 in SHORTEST_REQUEST..=LONGEST_REQUEST {
                let first = frozen(k1, key, m1);
                for k2 in 1..=4 {
                    if let Some(m2) = rest.checked_sub(first).and_then(|r| fits(k2, r)) {
                        batches.extend([(k1, m1), (k2, m2)]);
                        return batches;
                    }
                }
            }
        }
    }
    panic!("no lever plan for {key} {target}");
}

fn levers(case: &Case, batches: &[(usize, usize)]) {
    for (tag, &(k, n)) in batches.iter().enumerate() {
        lever(case, k, n, tag);
    }
}

fn within(label: &str, r: &Report, q: usize, expected: usize) {
    let joint = r.joint.unwrap_or_else(|| panic!("{label}: unmeasured"));
    assert_eq!(joint[q], expected, "{label}: total");
    for (i, (total, limit)) in joint.iter().zip(LIMITS).enumerate() {
        if i != q {
            assert!(*total <= limit, "{label}: total {i} {total} over {limit}");
        }
    }
}

/// The nearest totals around one ceiling. Under: the whole observation
/// succeeds and the guard holds. Over: exactly one over the ceiling, refused
/// at the joint gate with no trial work counted.
fn approach(key: &str, q: usize, limit: usize, step: usize, n: usize) {
    let corpus = data(CORPUS);
    let base = positive_case(&corpus, "crypto-v3-mixed").observe(None, 0);
    let room = limit - base.joint.unwrap()[q];
    // The frozen levers move this total in steps of `step`; the base leaves
    // a remainder of `step - 1`, so the ceiling itself is out of reach and
    // the next step lands exactly one over.
    assert_eq!(room % step, step - 1, "{key}: remainder");
    let under = positive_case(&corpus, "crypto-v3-mixed");
    levers(&under, &plan(key, room - (step - 1), n));
    let r = under.observe(None, 0);
    within(key, &r, q, limit - (step - 1));
    assert_eq!(outcome(&r), "observed at finish", "{key}: under");
    let failures = guard(&r);
    assert!(failures.is_empty(), "{key}: {failures:?}");

    let over = positive_case(&corpus, "crypto-v3-mixed");
    levers(&over, &plan(key, room + 1, n));
    let r = over.observe(None, 0);
    within(key, &r, q, limit + 1);
    assert!(
        !r.reserved && !r.early && r.observed.is_none(),
        "{key}: over"
    );
    assert_eq!(r.stage, "joint_gate", "{key}: over");
    assert_eq!(r.counts, probe::Counts::default(), "{key}: over");
}

#[test]
fn trial_consumer_lever_points_match_the_frozen_levers() {
    let corpus = data(CORPUS);
    let case = positive_case(&corpus, "crypto-v3-mixed");
    let mut before = work_json(&case.observe(None, 0).planned.unwrap());
    let mut tag = 0;
    for k in 1..=4 {
        for n in [SHORTEST_REQUEST, LONGEST_REQUEST] {
            lever(&case, k, n, tag);
            tag += 1;
            let r = case.observe(None, 0);
            assert_eq!(outcome(&r), "observed at finish", "lever {k}/{n}");
            let failures = guard(&r);
            assert!(failures.is_empty(), "lever {k}/{n}: {failures:?}");
            let after = work_json(&r.planned.unwrap());
            for (key, value) in after.as_object().unwrap() {
                let delta = value.as_u64().unwrap() - before[key].as_u64().unwrap();
                assert_eq!(delta as usize, frozen(k, key, n), "lever {k}/{n} {key}");
            }
            before = after;
        }
    }
}

#[test]
fn trial_consumer_copy_ceiling_nearest_under_observes_and_one_over_refuses() {
    // Moderate request ids keep copy the binding total.
    approach("copyBytes", COPY, COPY_LIMIT, 4, 1000);
}

#[test]
fn trial_consumer_analysis_ceiling_nearest_under_observes_and_one_over_refuses() {
    // The longest request ids make analysis the binding total.
    approach(
        "analysisUnits",
        ANALYSIS,
        ANALYSIS_LIMIT,
        2,
        LONGEST_REQUEST,
    );
}

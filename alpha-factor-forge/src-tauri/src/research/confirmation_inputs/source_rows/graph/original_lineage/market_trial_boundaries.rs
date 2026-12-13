//! Contract §6 of `docs/plans/research-original-trial-consumer-v1.md`: the
//! existing market exact recipes, composed with the trial consumer.
use super::super::super::trial::probe_original_trial_rows;
use super::*;
use crate::research::trial_ledger::{
    probe_original_trial, trial_probe as probe, TrialBatchInput, TrialEventInput, TrialKind,
    TrialLedger, TrialOrigin,
};

/// The original registry for the recipe's workspace, opened by the original
/// registry writer at the application's own location; removed afterwards.
struct Registry {
    dir: std::path::PathBuf,
    ledger: Option<TrialLedger>,
}
impl Registry {
    fn open(f: &Actual) -> Self {
        let dir = crate::research::trial_ledger_workspace::registry_dir(&f.owned.path).unwrap();
        let ledger = TrialLedger::open(&dir, &f.owned.path).unwrap();
        Self {
            dir,
            ledger: Some(ledger),
        }
    }
    /// Appends one complete native Variant batch of `k` events to the recipe's
    /// family through the original registry writer, shaped like the coupled
    /// lever (contract §6): only lengths reach the work.
    fn lever(&self, f: &Actual, k: usize, n: usize, tag: usize) {
        let hex = |c: char| c.to_string().repeat(64);
        let suffix = format!("{tag:06}");
        let request = "r".repeat(n - suffix.len()) + &suffix;
        let events = (0..k)
            .map(|i| TrialEventInput {
                kind: TrialKind::Variant,
                origin: TrialOrigin::Request {
                    request_id: request.clone(),
                    candidate_index: i as u64,
                },
                hypothesis_hash: Some(hex('a')),
                strategy_hash: Some(format!("strategy-v2:{}", hex('b'))),
                dataset_hash: Some(format!("dataset-content-v2:{}", hex('c'))),
                snapshot_id: Some(hex('d')),
                split_hash: Some(format!("trial-split-v1:{}", hex('e'))),
                seeds_hash: Some(hex('f')),
                engine_fingerprint_hash: Some(hex('0')),
                benchmark_id: None,
                benchmark_params_hash: None,
                reproduction_of: None,
                benchmark_evidence: None,
            })
            .collect();
        self.ledger()
            .register_batch(&TrialBatchInput {
                workspace_id: runtime_ledger::workspace_id(f.conn()).unwrap(),
                instrument_id: Some("crypto:binance:BTCUSDT".into()),
                tests_per_trial: 1,
                events,
            })
            .unwrap();
    }
    fn ledger(&self) -> &TrialLedger {
        self.ledger.as_ref().unwrap()
    }
}
impl Drop for Registry {
    fn drop(&mut self) {
        drop(self.ledger.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn observe(f: &mut Actual, ledger: &TrialLedger) -> probe::Report {
    let campaign = f.campaign_id.clone();
    probe_original_trial(f.conn_mut(), ledger, &campaign, 1, None, 0)
}

/// Joint ceilings in the order of the probe's `joint`: scratch bytes, scratch
/// nodes, hash, copy, analysis, clones, output.
const LIMITS: [usize; 7] = [
    33_554_432,
    262_144,
    33_554_432,
    67_108_864,
    268_435_456,
    262_144,
    4_194_304,
];
const SCRATCH_BYTES: usize = 0;
const SCRATCH_NODES: usize = 1;
const HASH: usize = 2;
const COPY: usize = 3;
const ANALYSIS: usize = 4;
const CLONES: usize = 5;
const OUTPUT: usize = 6;

/// The literal lever settings (contract §6): each existing market recipe's
/// lever shortened by the trial work of its own registry, which is the
/// original registry plus one one-event lever batch with a 6-byte request id.
/// `derived_settings()` re-derives them through the actual reservation.
const SETTINGS: &str = r#"{
  "hash": {"storedFirstEntryCodeShortenBytes": 15884},
  "copy": {"storedDslNameBytes": 705659, "tenReplacements": 4},
  "analysis": {"storedDslNameBytes": 2084815, "paramsEntrySigSuffixBytes": 47},
  "output": {"mainIdBytes": 3576, "otherIdBytes": 340},
  "cloneNodes": {"storedFirstEntryCodeShortenBytes": 1015884,
    "exactLevers": {"oneEvent": 100, "twoEvents": 16},
    "overLevers": {"oneEvent": 63, "twoEvents": 37}},
  "preparation": {"trialPreparedBytes": 1185, "trialPreparedNodes": 24}
}"#;

fn settings() -> Value {
    serde_json::from_str(SETTINGS).unwrap()
}
fn recipe_settings(kind: &str) -> Value {
    oracle()["resourceBoundaryRecipes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == kind)
        .unwrap()
        .clone()
}
fn u(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}
/// Sets the length of base `i`'s ID in the original config.
fn base_id(raw: &mut Value, i: usize, len: usize) {
    let id = raw["bases"][i]["id"].as_str().unwrap().to_owned();
    assert!(id.is_ascii() && len <= id.len());
    raw["bases"][i]["id"] = json!(&id[..len]);
}

/// One recipe workspace with its registry: the original registry, the
/// standard one-event lever, then `extra` levers given as (events, count).
fn run(
    kind: &str,
    over: bool,
    r: Value,
    edit: impl FnOnce(&mut Value),
    extra: &[(usize, usize)],
) -> probe::Report {
    let (mut f, _) = boundaries::resource_with(kind, over, r, edit);
    let registry = Registry::open(&f);
    let mut tag = 0;
    for &(k, count) in std::iter::once(&(1, 1)).chain(extra) {
        for _ in 0..count {
            registry.lever(&f, k, 6, tag);
            tag += 1;
        }
    }
    if over {
        // A one-over run never enters market payload or output.
        let _market = boundaries::DenyMarket::new(true, true);
        observe(&mut f, registry.ledger())
    } else {
        observe(&mut f, registry.ledger())
    }
}

/// The settings re-derived through the actual reservation: each recipe at
/// its frozen market settings, its measured excess turned into lever units.
fn derived_settings() -> Value {
    let excess = |kind: &str, q: usize| {
        let rep = run(kind, false, recipe_settings(kind), |_| {}, &[]);
        rep.joint.expect("a measured reservation")[q] - LIMITS[q]
    };
    // One stored entryCode byte is one hash byte.
    let hash = recipe_settings("hash");
    let hash_shorten = u(&hash["storedFirstEntryCodeShortenBytes"]) + excess("hash", HASH);
    // One DSL name byte is 20 copy bytes; one `10` in place of `0` is 17.
    let copy = recipe_settings("copy");
    let e = excess("copy", COPY);
    let ten = (0..=u(&copy["tenReplacements"]))
        .find(|b| (e - 17 * b) % 20 == 0)
        .unwrap();
    let copy_name = u(&copy["storedDslNameBytes"]) - (e - 17 * ten) / 20;
    // One DSL name byte is 128 analysis units; one entrySig byte is one.
    let analysis = recipe_settings("analysis");
    let e = excess("analysis", ANALYSIS);
    // One main base ID byte is 1100 output bytes; one other base ID byte is one.
    let output = recipe_settings("output");
    let e_out = excess("output", OUTPUT);
    // Clone nodes have no market recipe: the hash recipe with its lever
    // shortened 1000000 bytes further, plus one-event levers (38 nodes) and
    // two-event levers (67 nodes) in the same family.
    let clone_shorten = hash_shorten + 1_000_000;
    let mut short = hash;
    short["storedFirstEntryCodeShortenBytes"] = json!(clone_shorten);
    let rest = LIMITS[CLONES] - run("hash", false, short, |_| {}, &[]).joint.unwrap()[CLONES];
    let solve = |target: usize| {
        let b = (0..38).find(|b| (target - 67 * b) % 38 == 0).unwrap();
        json!({"oneEvent": (target - 67 * b) / 38, "twoEvents": b})
    };
    json!({
        "hash": {"storedFirstEntryCodeShortenBytes": hash_shorten},
        "copy": {"storedDslNameBytes": copy_name,
            "tenReplacements": u(&copy["tenReplacements"]) - ten},
        "analysis": {"storedDslNameBytes": u(&analysis["storedDslNameBytes"]) - e / 128,
            "paramsEntrySigSuffixBytes": u(&analysis["paramsEntrySigSuffixBytes"]) - e % 128},
        "output": {"mainIdBytes": u(&output["mainIdBytes"]) - e_out / 1100,
            "otherIdBytes": u(&output["otherIdBytes"]) - e_out % 1100},
        "cloneNodes": {"storedFirstEntryCodeShortenBytes": clone_shorten,
            "exactLevers": solve(rest), "overLevers": solve(rest + 1)},
        "preparation": settings()["preparation"].clone()
    })
}

/// Exact: the binding total is the ceiling, the reservation passes and the
/// run ends at `stage`. One over: the total is the ceiling plus one and the
/// run refuses at the joint gate with no trial work counted.
fn check(label: &str, q: usize, exact: &probe::Report, over: &probe::Report, stage: &str) {
    let joint = exact
        .joint
        .unwrap_or_else(|| panic!("{label}: no reservation"));
    assert_eq!(joint[q], LIMITS[q], "{label}: exact total");
    for (i, (total, limit)) in joint.iter().zip(LIMITS).enumerate() {
        assert!(
            *total <= limit,
            "{label}: exact total {i} {total} over {limit}"
        );
    }
    assert!(exact.reserved, "{label}: exact must reserve");
    assert_eq!(exact.stage, stage, "{label}: exact stage");
    let failures = probe::guard(exact);
    assert!(failures.is_empty(), "{label}: {failures:?}");
    let joint = over
        .joint
        .unwrap_or_else(|| panic!("{label}: one over unmeasured"));
    for (i, (total, limit)) in joint.iter().zip(LIMITS).enumerate() {
        let expected = if i == q { limit + 1 } else { limit };
        assert!(*total <= expected, "{label}: one-over total {i} {total}");
    }
    assert_eq!(joint[q], LIMITS[q] + 1, "{label}: one-over total");
    one_over_refuses(label, over);
}
fn one_over_refuses(label: &str, over: &probe::Report) {
    assert!(!over.reserved, "{label}: one over must not reserve");
    assert_eq!(over.stage, "joint_gate", "{label}: one-over stage");
    assert!(over.observed.is_none() && over.reason.is_none());
    assert!(!over.early, "{label}: one over counted trial work");
    assert_eq!(over.counts, probe::Counts::default(), "{label}: one over");
}

#[test]
fn trial_boundary_settings_are_the_recipe_levers_shortened_by_trial_work() {
    let derived = derived_settings();
    assert_eq!(derived, settings(), "derived {derived}");
}

#[test]
fn trial_boundary_hash_exact_and_one_over_on_the_market_hash_recipe() {
    let mut r = recipe_settings("hash");
    r["storedFirstEntryCodeShortenBytes"] =
        settings()["hash"]["storedFirstEntryCodeShortenBytes"].clone();
    let exact = run("hash", false, r.clone(), |_| {}, &[]);
    let over = run("hash", true, r, |_| {}, &[]);
    check("hash", HASH, &exact, &over, "warmup_market_verify");
}

#[test]
fn trial_boundary_copy_exact_and_one_over_on_the_market_copy_recipe() {
    let mut r = recipe_settings("copy");
    for key in ["storedDslNameBytes", "tenReplacements"] {
        r[key] = settings()["copy"][key].clone();
    }
    let exact = run("copy", false, r.clone(), |_| {}, &[]);
    let over = run("copy", true, r, |_| {}, &[]);
    check("copy", COPY, &exact, &over, "warmup_market_verify");
}

#[test]
fn trial_boundary_analysis_exact_and_one_over_on_the_market_analysis_recipe() {
    let mut r = recipe_settings("analysis");
    for key in ["storedDslNameBytes", "paramsEntrySigSuffixBytes"] {
        r[key] = settings()["analysis"][key].clone();
    }
    let exact = run("analysis", false, r.clone(), |_| {}, &[]);
    let over = run("analysis", true, r, |_| {}, &[]);
    check("analysis", ANALYSIS, &exact, &over, "warmup_market_verify");
}

#[test]
fn trial_boundary_output_exact_and_one_over_on_the_market_output_recipe() {
    let s = settings()["output"].clone();
    let edit = |raw: &mut Value| {
        base_id(raw, 0, u(&s["mainIdBytes"]));
        base_id(raw, 1, u(&s["otherIdBytes"]));
    };
    let r = recipe_settings("output");
    let exact = run("output", false, r.clone(), edit, &[]);
    let over = run("output", true, r, edit, &[]);
    // The market part observes all 1101 candidates; the recipe installs
    // its admission directly, so the trial stages refuse its batch.
    check("output", OUTPUT, &exact, &over, "admission_batch");
    assert_eq!(exact.reason, Some("admission_batch_missing"));
}

#[test]
fn trial_boundary_clone_nodes_exact_and_one_over_on_the_hash_recipe_with_levers() {
    let s = settings()["cloneNodes"].clone();
    let mut r = recipe_settings("hash");
    r["storedFirstEntryCodeShortenBytes"] = s["storedFirstEntryCodeShortenBytes"].clone();
    let levers = |l: &Value| [(1, u(&l["oneEvent"])), (2, u(&l["twoEvents"]))];
    let exact = run("hash", false, r.clone(), |_| {}, &levers(&s["exactLevers"]));
    // The one-over registry differs only in its lever batches; the recipe
    // keeps its exact settings.
    let over = run("hash", false, r, |_| {}, &levers(&s["overLevers"]));
    check("cloneNodes", CLONES, &exact, &over, "warmup_market_verify");
}

/// P and P+E: the existing preparation recipes, their shaped target lowered
/// by the trial part of the joint parse (the registry's documents). Both
/// gates sit inside stage 2, so the parse and enumeration entries tell them
/// apart, as in the market recipes.
fn preparation(nodes: bool, combined: bool) {
    let s = settings()["preparation"].clone();
    let trial = (u(&s["trialPreparedBytes"]), u(&s["trialPreparedNodes"]));
    let (q, part) = if nodes {
        (SCRATCH_NODES, trial.1)
    } else {
        (SCRATCH_BYTES, trial.0)
    };
    let expansion = match (combined, nodes) {
        (false, _) => 0,
        (true, true) => 12390,
        (true, false) => 1662,
    };
    let label = format!("preparation nodes={nodes} combined={combined}");
    for extra in [0, 1] {
        let target = LIMITS[q] - expansion - part + extra;
        let (f, rows) = preparation::captured_shape(target, nodes);
        let registry = Registry::open(&f);
        registry.lever(&f, 1, 6, 0);
        let capture = registry.ledger().capture_original_trial_rows().unwrap();
        let before = entries();
        let rep = if extra == 1 {
            let _market = boundaries::DenyMarket::new(true, true);
            probe_original_trial_rows(&rows, &capture, None, 0)
        } else {
            probe_original_trial_rows(&rows, &capture, None, 0)
        };
        let after = entries();
        // The trial part joins the market part (the shaped target) at the gate.
        assert_eq!(rep.trial_parse, Some(trial), "{label}");
        let entered = (after.0 - before.0, after.1 - before.1);
        let c = usize::from(combined);
        if extra == 0 {
            // Exact: the gate under test passes. Past the P+E gate every
            // original document is materialized (20 entries), as in the
            // market recipes.
            assert_eq!(
                entered,
                if combined { (20, 1) } else { (1, 0) },
                "{label}: exact entries"
            );
            if rep.reserved {
                let failures = probe::guard(&rep);
                assert!(failures.is_empty(), "{label}: {failures:?}");
            } else {
                assert_eq!(rep.stage, "joint_gate", "{label}");
                assert_eq!(rep.counts, probe::Counts::default(), "{label}");
            }
        } else {
            // One over: refused at that gate, before the next entry.
            assert_eq!(entered, (c, 0), "{label}: one-over entries");
            one_over_refuses(&label, &rep);
        }
    }
}

#[test]
fn trial_boundary_parse_bytes_exact_and_one_over() {
    preparation(false, false);
}
#[test]
fn trial_boundary_parse_nodes_exact_and_one_over() {
    preparation(true, false);
}
#[test]
fn trial_boundary_scratch_bytes_exact_and_one_over() {
    preparation(false, true);
}
#[test]
fn trial_boundary_scratch_nodes_exact_and_one_over() {
    preparation(true, true);
}

//! P13c-4b-2c-5b design-2b controls for the bounded trial consumer
//! (`docs/plans/research-original-trial-consumer-v1.md` §5 to §7).
//!
//! Every case is the coupled corpus case or coherent refusal produced by the
//! unchanged original producers above; the consumer runs on the actual
//! workspace graph and the actual registry capture. Its planned work, with the
//! split identity at the exact size the producer builds, must equal the frozen
//! `trialWork`; its stage and reason must equal the frozen ones; and the guard
//! holds the consumer's counted work against what it actually reserved.
use super::*;
use crate::research::trial_ledger::{probe_original_trial, trial_probe as probe};
use probe::{Mutant, Report};

const DESIGN: &str = include_str!("../../../../fixtures/research/original-trial-consumer-v1.json");

fn design() -> Value {
    data(DESIGN)
}

/// One coupled case or refusal, ready to observe any number of times.
struct Case {
    id: String,
    produced: Produced,
    campaign_id: String,
}

impl Case {
    fn observe(&self, mutant: Option<Mutant>, extra_copies: usize) -> Report {
        let mut conn = self.produced.coupled.db().lock().unwrap();
        probe_original_trial(
            &mut conn,
            self.produced.registry(),
            &self.campaign_id,
            1,
            mutant,
            extra_copies,
        )
    }
}

fn campaign(corpus: &Value, case_id: &str) -> String {
    text(&named(&corpus["cases"], case_id)["campaignId"]).into()
}

fn positive_case(corpus: &Value, id: &str) -> Case {
    Case {
        id: id.into(),
        produced: own(positive(corpus, id)),
        campaign_id: campaign(corpus, id),
    }
}

fn refusal_case(corpus: &Value, refusal_design: &Value) -> Case {
    let id = text(&refusal_design["id"]);
    let produced = refusal(corpus, id);
    if id == "wrong-batch-id" {
        // The recipe names the ETF case's batch, recomputed for this workspace.
        let c = named(&corpus["cases"], "etf-v3-declared");
        let (etf, _, _) = instantiate(
            &corpus["exampleInstantiation"],
            &c["workspace"],
            &c["registry"],
            &Ids {
                workspace: produced.coupled.workspace_id.clone(),
                local: produced.registry().registry_id().into(),
                source: None,
                third: None,
            },
            &BTreeMap::new(),
        );
        set_admission(&produced.coupled, text(&etf["admission"]["batch_id"]));
    }
    Case {
        id: id.into(),
        produced,
        campaign_id: campaign(corpus, text(&refusal_design["targetFrom"])),
    }
}

fn work_json(w: &probe::TrialWork) -> Value {
    json!({
        "registryEvents": w.events,
        "registryBatches": w.batches,
        "targetCandidates": w.candidates,
        "retainedTextBytes": w.text,
        "documentCompactBytes": w.document_bytes,
        "documentNodes": w.document_nodes,
        "identityCompactBytes": w.identity_bytes,
        "identityNodes": w.identity_nodes,
        "sortUnits": w.sort,
        "preparedBytes": w.document_bytes,
        "preparedNodes": w.document_nodes,
        "expansionBytes": 0,
        "expansionNodes": 0,
        "hashBytes": w.hash,
        "copyBytes": w.copy,
        "analysisUnits": w.analysis,
        "cloneNodes": w.clones,
        "outputBytes": w.output,
    })
}

/// The design check: the planned reservation equals the frozen
/// `reservedTrialWork`, the plan with the exact split equals the frozen
/// `trialWork`, and the reserved split part covers the exact one.
fn plan_diffs(id: &str, r: &Report, frozen: &Value) -> Vec<String> {
    let (Some(planned), Some(split)) = (r.planned, r.exact_split) else {
        return vec![format!("{id}: no plan or no exact split recorded")];
    };
    let mut diffs = Vec::new();
    if split.0 > planned.split_bytes || split.1 > planned.split_nodes {
        diffs.push(format!(
            "{id}: exact split {split:?} over reserved ({}, {})",
            planned.split_bytes, planned.split_nodes
        ));
    }
    let actual = work_json(&probe::exact_work(planned, split));
    if actual != frozen["trialWork"] {
        diffs.push(format!(
            "{id}: trialWork\n  frozen {}\n  actual {actual}",
            frozen["trialWork"]
        ));
    }
    let reserved = work_json(&planned);
    if reserved != frozen["reservedTrialWork"] {
        diffs.push(format!(
            "{id}: reservedTrialWork\n  frozen {}\n  actual {reserved}",
            frozen["reservedTrialWork"]
        ));
    }
    diffs
}

/// The guard (§7): counted work against what the consumer actually reserved.
/// At most everywhere; exactly for hash (outside the reserved split part),
/// prepared bytes and output once the consumer finishes.
fn guard(r: &Report) -> Vec<String> {
    let mut failures = Vec::new();
    let c = r.counts;
    if r.early {
        failures.push("counted trial work before the reservation".to_owned());
    }
    let Some(g) = r.gate else {
        failures.push("no reservation recorded".to_owned());
        return failures;
    };
    let mut at_most = |name: &str, counted: usize, reserved: usize| {
        if counted > reserved {
            failures.push(format!("{name}: counted {counted} > reserved {reserved}"));
        }
    };
    at_most("preparedBytes", c.prepared_bytes, g.prepared_bytes);
    at_most("preparedNodes", c.prepared_nodes, g.prepared_nodes);
    at_most("hashBytes", c.hash + c.split_hash, g.hash);
    at_most("copyBytes", c.copy, g.copy);
    at_most("analysisUnits", c.analysis, g.analysis);
    at_most("cloneNodes", c.clones, g.clones);
    at_most("outputBytes", c.output, g.output);
    if r.observed.is_some() {
        let planned = r.planned.expect("a finished run has a plan");
        let split = r.exact_split.expect("a finished run has an exact split");
        let mut exactly = |name: &str, counted: usize, reserved: usize| {
            if counted != reserved {
                failures.push(format!("{name}: counted {counted} != reserved {reserved}"));
            }
        };
        exactly(
            "hashBytes",
            c.hash,
            g.hash.saturating_sub(planned.split_bytes),
        );
        exactly("splitHashBytes", c.split_hash, split.0);
        exactly("preparedBytes", c.prepared_bytes, g.prepared_bytes);
        exactly("outputBytes", c.output, g.output);
    }
    failures
}

fn outcome(r: &Report) -> String {
    match (&r.observed, r.reason) {
        (Some(_), None) => format!("observed at {}", r.stage),
        (_, reason) => format!("{} at {}", reason.unwrap_or("unnamed refusal"), r.stage),
    }
}

fn snapshot_line(id: &str, r: &Report) -> String {
    let c = r.counts;
    format!(
        "{id} {} hash={} split={} copy={} analysis={} clones={} output={} prepared={}/{}",
        outcome(r),
        c.hash,
        c.split_hash,
        c.copy,
        c.analysis,
        c.clones,
        c.output,
        c.prepared_bytes,
        c.prepared_nodes
    )
}

/// Measured counts per case, frozen (§7): a change either way fails until it
/// is updated on purpose with the at-most checks still holding.
const SNAPSHOT: &str = "\
crypto-v3-mixed observed at finish hash=8655 split=4812 copy=15636 analysis=21620 clones=437 output=416 prepared=4869/93
etf-v3-declared observed at finish hash=8619 split=4803 copy=15567 analysis=21504 clones=437 output=416 prepared=4833/93
crypto-v3-with-unrelated-history observed at finish hash=23432 split=4812 copy=32208 analysis=45350 clones=714 output=416 prepared=17875/370
crypto-v3-holding-7 observed at finish hash=8775 split=4813 copy=15837 analysis=21971 clones=437 output=416 prepared=4989/93
missing-member missing_member at membership hash=4339 split=0 copy=5112 analysis=7480 clones=70 output=0 prepared=3652/70
extra-batch-event extra_batch_event at membership hash=7059 split=0 copy=8256 analysis=12445 clones=116 output=0 prepared=6086/116
wrong-batch-id admission_batch_missing at admission_batch hash=5630 split=0 copy=6271 analysis=8091 clones=93 output=0 prepared=4869/93
unsupported-kind unsupported_target_kind at kind hash=5642 split=0 copy=6283 analysis=8288 clones=93 output=0 prepared=4881/93
imported-origin unsupported_target_origin at origin hash=5630 split=0 copy=6271 analysis=8124 clones=93 output=0 prepared=4869/93
receipt-conflict conflict_recorded at conflicts hash=5630 split=0 copy=6271 analysis=8011 clones=93 output=0 prepared=4869/93
origin-divergence conflict_recorded at conflicts hash=11324 split=0 copy=12638 analysis=17022 clones=186 output=0 prepared=9858/186
unrelated-history-hidden global_validation_broken at global_validation hash=20407 split=0 copy=22843 analysis=29976 clones=370 output=0 prepared=17875/370
tampered-request-id attempt_event_link_mismatch at attempt_links hash=5771 split=0 copy=6804 analysis=10146 clones=93 output=0 prepared=4941/93
swapped-attempt-links attempt_event_link_mismatch at attempt_links hash=5699 split=0 copy=6684 analysis=9936 clones=93 output=0 prepared=4869/93
snapshot-divergence market_link_mismatch at market_links hash=5699 split=0 copy=6684 analysis=9079 clones=93 output=0 prepared=4869/93
foreign-workspace target_identity_mismatch at identity hash=5630 split=0 copy=6271 analysis=8321 clones=93 output=0 prepared=4869/93";

#[test]
fn trial_consumer_matches_the_design_over_the_original_producers() {
    let corpus = corpus();
    let design = design();
    let mut diffs = Vec::new();
    let mut lines = Vec::new();
    let mut check = |case: &Case, frozen: &Value, expected: String| {
        let r = case.observe(None, 0);
        diffs.extend(plan_diffs(&case.id, &r, frozen));
        if outcome(&r) != expected {
            diffs.push(format!(
                "{}: {} (expected {expected})",
                case.id,
                outcome(&r)
            ));
        }
        for f in guard(&r) {
            diffs.push(format!("{}: guard: {f}", case.id));
        }
        lines.push(snapshot_line(&case.id, &r));
        r
    };
    for frozen in design["cases"].as_array().unwrap() {
        let id = text(&frozen["id"]);
        let case = positive_case(&corpus, id);
        let r = check(&case, frozen, "observed at finish".into());
        if let Some(observed) = &r.observed {
            assert_eq!(
                observed["members"].as_array().unwrap().len(),
                frozen["trialWork"]["targetCandidates"].as_u64().unwrap() as usize,
                "{id}"
            );
        }
    }
    for frozen in design["coherentRefusals"].as_array().unwrap() {
        assert_eq!(frozen["afterReservation"], true);
        let case = refusal_case(&corpus, frozen);
        let expected = format!(
            "{} at {}",
            text(&frozen["expectedReason"]),
            text(&frozen["refusesAtStage"])
        );
        assert_eq!(
            design["refusalStages"][text(&frozen["expectedReason"])],
            frozen["refusesAtStage"]
        );
        check(&case, frozen, expected);
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
    let measured = lines.join("\n");
    assert_eq!(
        measured,
        SNAPSHOT.trim(),
        "measured counts changed; update SNAPSHOT on purpose:\n{measured}"
    );
}

/// Mutation control (§7): repeat the payload copy site on crypto-v3-mixed the
/// smallest number of extra times that takes counted copies past the
/// reservation; the guard must fail there and hold one repeat earlier.
#[test]
fn trial_consumer_guard_catches_the_smallest_copy_overrun() {
    let corpus = corpus();
    let case = positive_case(&corpus, "crypto-v3-mixed");
    let base = case.observe(None, 0);
    assert!(guard(&base).is_empty(), "{:?}", guard(&base));
    let reserved = base.gate.unwrap().copy;
    let payload: usize = registry_rows(case.produced.registry())["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| text(&e["payload_json"]).len())
        .sum();
    // The smallest k with counted + k * payload > reserved.
    let k = (reserved - base.counts.copy) / payload + 1;
    let over = case.observe(None, k);
    assert_eq!(over.counts.copy, base.counts.copy + k * payload);
    assert!(over.observed.is_some(), "the knob only copies");
    assert!(
        guard(&over).iter().any(|f| f.starts_with("copyBytes")),
        "k={k}: {:?}",
        guard(&over)
    );
    let under = case.observe(None, k - 1);
    assert!(
        guard(&under).is_empty(),
        "k-1={}: {:?}",
        k - 1,
        guard(&under)
    );
}

/// Source mutants (§7): each one is caught by the guard or by the outcome.
#[test]
fn trial_consumer_controls_catch_every_source_mutant() {
    let corpus = corpus();
    let design = design();
    let refusal_named = |id: &str| {
        let frozen = named(&design["coherentRefusals"], id).clone();
        let expected = format!(
            "{} at {}",
            text(&frozen["expectedReason"]),
            text(&frozen["refusesAtStage"])
        );
        (refusal_case(&corpus, &frozen), expected)
    };
    let crypto = positive_case(&corpus, "crypto-v3-mixed");
    let unrelated = positive_case(&corpus, "crypto-v3-with-unrelated-history");
    let wrong_batch = refusal_named("wrong-batch-id");
    let imported = refusal_named("imported-origin");
    let kind = refusal_named("unsupported-kind");
    let finished = "observed at finish".to_owned();
    let runs: Vec<(Mutant, &Case, &String)> = vec![
        (Mutant::OmitTrialParse, &crypto, &finished),
        (Mutant::OmitHash, &crypto, &finished),
        (Mutant::OmitCopy, &crypto, &finished),
        (Mutant::OmitAnalysis, &crypto, &finished),
        (Mutant::OmitClones, &crypto, &finished),
        (Mutant::OmitOutput, &crypto, &finished),
        (Mutant::OutputBeforeReserve, &crypto, &finished),
        (Mutant::SkipChain, &crypto, &finished),
        (Mutant::SkipBatchIdentity, &crypto, &finished),
        (Mutant::FilterUnrelated, &unrelated, &finished),
        (Mutant::SelectByAttemptLink, &wrong_batch.0, &wrong_batch.1),
        (Mutant::AcceptImportedOrigin, &imported.0, &imported.1),
        (Mutant::AcceptNonVariant, &kind.0, &kind.1),
    ];
    let mut missed = Vec::new();
    for (mutant, case, expected) in runs {
        let clean = case.observe(None, 0);
        assert!(guard(&clean).is_empty() && &outcome(&clean) == expected);
        let r = case.observe(Some(mutant), 0);
        if guard(&r).is_empty() && &outcome(&r) == expected {
            missed.push(format!("{mutant:?} on {}: {}", case.id, outcome(&r)));
        }
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
}

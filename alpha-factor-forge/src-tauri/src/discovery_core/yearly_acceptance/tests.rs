use serde_json::{json, Value};

use super::*;

const DECLARATION: &str = include_str!("../../../../fixtures/research/yearly-acceptance-v1.json");
/// The runner's output for it.
const REPORT: &str = include_str!("../../../../fixtures/research/yearly-acceptance-v1-output.json");

/// The frozen declaration with one cheap cell and few resamples.
fn small(cell: Value) -> AcceptanceDeclaration {
    let mut declaration: Value = serde_json::from_str(DECLARATION).unwrap();
    declaration["seed"] = json!(7);
    declaration["bootstrapSamples"] = json!(99);
    declaration["levelsPpm"] = json!([50_000]);
    declaration["cells"] = json!([cell]);
    AcceptanceDeclaration::parse(&declaration.to_string()).unwrap()
}

fn cell(procedure: &str, entries: &str, hold: Option<u64>) -> Value {
    json!({
        "id": "small", "procedure": procedure, "returns": "garch", "entries": entries,
        "sessions": 1000, "years": 5, "hold": hold, "ratioPpm": 0, "simulations": 200,
        "expectation": "at-most", "boundMultiplierPpm": 1_200_000,
    })
}

fn passed(declaration: &AcceptanceDeclaration) -> u64 {
    let cell = &declaration.cells[0];
    simulate_cell(declaration, cell, 0..cell.simulations)
        .unwrap()
        .passed[0]
}

/// What the settled rules ask for (docs/plans/tw-etf-validation-v1.md §8).
#[test]
fn the_frozen_declaration_covers_the_settled_conditions() {
    let declaration = AcceptanceDeclaration::parse(DECLARATION).unwrap();
    assert_eq!(declaration.levels_ppm, [12_500, 6_250, 3_125]);
    // Every level is a whole number of resamples, so none is rounded.
    for level in &declaration.levels_ppm {
        assert_eq!(level * (declaration.bootstrap_samples + 1) % 1_000_000, 0);
    }
    let covers = |procedure, entries, sessions, hold| {
        declaration.cells.iter().any(|cell| {
            cell.procedure == procedure
                && cell.entries == entries
                && cell.returns == Returns::Garch
                && cell.sessions == sessions
                && cell.hold == hold
                && cell.expectation == Expectation::AtMost
                && cell.bound_multiplier_ppm == 1_200_000
                && cell.simulations == 100_000
        })
    };
    for sessions in [2_940, 3_645] {
        for entries in [Entries::Random, Entries::AfterWildDays] {
            for hold in [5, 20, 60] {
                assert!(covers(Procedure::Fixed, entries, sessions, Some(hold)));
            }
            assert!(covers(Procedure::Yearly, entries, sessions, None));
        }
    }
}

#[test]
fn a_loose_declaration_is_refused() {
    let base: Value = serde_json::from_str(DECLARATION).unwrap();
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut declaration = base.clone();
        change(&mut declaration);
        AcceptanceDeclaration::parse(&declaration.to_string()).is_err()
    };
    assert!(!refused(&|_| {}));
    assert!(refused(&|d| d["note"] = json!("extra")));
    assert!(refused(&|d| d["cells"][0]["note"] = json!("extra")));
    assert!(refused(&|d| d["seed"] = json!(1.5)));
    assert!(refused(
        &|d| d["statistic"] = json!("research-confirmation-statistics-v1")
    ));
    assert!(refused(&|d| d["levelsPpm"] = json!([])));
    assert!(refused(&|d| d["cells"] = json!([])));
    assert!(refused(
        &|d| d["cells"][1]["id"] = d["cells"][0]["id"].clone()
    ));
    assert!(refused(&|d| d["cells"][0]["hold"] = Value::Null));
    assert!(refused(&|d| d["cells"][0]["years"] = json!(7)));
    // A gain can only be added where the entries do not see the returns.
    assert!(refused(&|d| {
        d["cells"][0]["entries"] = json!("after-falls");
        d["cells"][0]["ratioPpm"] = json!(1);
    }));
}

/// Two-sided 10%, 1% and 0.1% points of Student's t with 5 degrees of freedom.
#[test]
fn the_noise_has_the_tails_of_student_t() {
    let mut rng = stream(3, &[1]);
    let count = 200_000;
    let draws: Vec<f64> = (0..count).map(|_| fat_tailed(&mut rng).abs()).collect();
    for (point, share) in [(2.015, 0.10), (4.032, 0.01), (6.869, 0.001)] {
        let limit = point * 0.6f64.sqrt();
        let beyond = draws.iter().filter(|draw| **draw > limit).count() as f64 / f64::from(count);
        assert!((beyond / share - 1.0).abs() < 0.15, "{point}: {beyond}");
    }
}

#[test]
fn falls_make_the_next_days_wilder_only_in_that_model() {
    let ratio = |model| {
        let series = waves(&mut stream(4, &[2]), model, 60_000);
        let mean = |fall: bool| {
            let next: Vec<f64> = series
                .windows(2)
                .filter(|pair| (pair[0] < 0.0) == fall)
                .map(|pair| pair[1] * pair[1])
                .collect();
            next.iter().sum::<f64>() / next.len() as f64
        };
        mean(true) / mean(false)
    };
    assert!((ratio(Returns::Garch) - 1.0).abs() < 0.08);
    assert!(ratio(Returns::GarchWilderFalls) > 1.1);
}

#[test]
fn totals_do_not_depend_on_how_the_work_is_split() {
    for (procedure, hold) in [("fixed", Some(20)), ("yearly", None), ("hindsight", None)] {
        let declaration = small(cell(procedure, "after-wild-days", hold));
        let cell = &declaration.cells[0];
        let whole = simulate_cell(&declaration, cell, 0..12).unwrap();
        let mut parts = simulate_cell(&declaration, cell, 5..12).unwrap();
        parts.add(&simulate_cell(&declaration, cell, 0..5).unwrap());
        assert_eq!(parts, whole);
        assert!(whole.events > 0 && whole.held > 0);
    }
}

/// The best of 20 rules fixed beforehand, picked on the sessions it is then
/// tested on, passes far more often than the level. Picking before every year
/// from earlier sessions does not.
#[test]
fn picking_the_best_afterwards_passes_far_too_often() {
    let hindsight = passed(&small(cell("hindsight", "random", None)));
    let yearly = passed(&small(cell("yearly", "random", None)));
    let fixed = passed(&small(cell("fixed", "random", Some(20))));
    // 5% of 200 are 10.
    assert!(hindsight >= 40, "hindsight {hindsight}");
    assert!(yearly <= 20, "yearly {yearly}");
    assert!(fixed <= 20, "fixed {fixed}");
}

#[test]
fn a_rule_with_skill_is_found() {
    let mut cell = cell("fixed", "random", Some(20));
    cell["ratioPpm"] = json!(2_000_000);
    let found = passed(&small(cell));
    assert!(found >= 160, "{found} of 200");
}

#[test]
fn the_verdict_follows_the_wilson_bound() {
    let declaration = AcceptanceDeclaration::parse(DECLARATION).unwrap();
    let cell = &declaration.cells[0];
    let report = |passed: [u64; 3]| {
        let tally = Tally {
            simulations: cell.simulations,
            passed: passed.to_vec(),
            ..Tally::default()
        };
        cell_report(&declaration, cell, &tally).unwrap()
    };
    // The most passes of 100,000 whose upper bound is within 1.2 times the level.
    let most = [1_424, 696, 337];
    assert_eq!(report(most).accepted, Some(true));
    for level in 0..3 {
        let mut one_more = most;
        one_more[level] += 1;
        let report = report(one_more);
        assert_eq!(report.accepted, Some(false));
        assert_eq!(report.levels[level].accepted, Some(false));
    }
    assert!(cell_report(&declaration, cell, &Tally::default()).is_err());
}

/// The committed report has every declared cell, and each verdict follows from
/// its number of passes.
#[test]
fn the_committed_report_follows_from_its_counts() {
    let declaration = AcceptanceDeclaration::parse(DECLARATION).unwrap();
    let report: Value = serde_json::from_str(REPORT).unwrap();
    let cells = report["cells"].as_array().unwrap();
    assert_eq!(cells.len(), declaration.cells.len());
    for (cell, reported) in declaration.cells.iter().zip(cells) {
        let levels = reported["levels"].as_array().unwrap();
        let tally = Tally {
            simulations: reported["simulations"].as_u64().unwrap(),
            passed: levels
                .iter()
                .map(|level| level["passed"].as_u64().unwrap())
                .collect(),
            ..Tally::default()
        };
        let again = json!(cell_report(&declaration, cell, &tally).unwrap());
        for field in ["id", "core", "simulations", "levels", "accepted"] {
            assert_eq!(reported[field], again[field], "{} {field}", cell.id);
        }
        assert_eq!(again["accepted"], json!(true), "{}", cell.id);
    }
    assert_eq!(report["accepted"], json!(true));
}

/// The first simulation of every cell, as in the official run. If this changes,
/// the committed report no longer belongs to the code and must be made again.
#[test]
fn the_simulations_are_those_of_the_committed_report() {
    let declaration = AcceptanceDeclaration::parse(DECLARATION).unwrap();
    let mut total = Tally {
        passed: vec![0; declaration.levels_ppm.len()],
        ..Tally::default()
    };
    for cell in &declaration.cells {
        total.add(&simulate_cell(&declaration, cell, 0..1).unwrap());
    }
    let expected = Tally {
        simulations: 26,
        passed: vec![1, 1, 0],
        events: 960,
        held: 29_657,
        empty_folds: 0,
        changed_folds: 26,
    };
    assert_eq!(total, expected);
}

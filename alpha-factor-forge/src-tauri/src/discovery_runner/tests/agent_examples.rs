//! AGENT-API-8: every example of the agent catalog runs as documented, in one
//! workspace, in the order an agent would use them. Only the values marked
//! `<…>` are filled in, from the results that the marks name.
use super::agent_cli::{call, call_from, import_payload};
use super::agent_market::published_day;
use super::*;
use crate::runtime::agent_cli::{catalog, EXIT_OK, EXIT_REFUSED};
use crate::runtime::agent_examples::{CAMPAIGN_ID, DATASET_HASH, SNAPSHOT_ID};
use crate::test_dir::TestDir;

const HOUR: i64 = 3_600_000;

/// Hourly bars with waves long and short enough for the example averages to
/// cross many times.
fn hourly_candles(count: usize) -> Vec<Candle> {
    let price = |index: usize| {
        let x = index as f64;
        100.0 + 8.0 * (x / 23.0).sin() + 5.0 * (x / 71.0).sin()
    };
    (0..count)
        .map(|index| {
            let (open, close) = (price(index), price(index + 1));
            Candle {
                timestamp: 1_704_067_200_000 + index as i64 * HOUR,
                open,
                high: open.max(close) + 0.5,
                low: open.min(close) - 0.5,
                close,
                volume: 1_000.0,
            }
        })
        .collect()
}

pub(super) fn fill(value: &Value, marks: &[(&str, String)]) -> Value {
    match value {
        Value::String(text) => match marks.iter().find(|(mark, _)| mark == text) {
            Some((_, known)) => json!(known),
            None => {
                assert!(!text.starts_with('<'), "unfilled mark {text}");
                value.clone()
            }
        },
        Value::Array(items) => items.iter().map(|item| fill(item, marks)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, item)| (key.clone(), fill(item, marks)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        _ => value.clone(),
    }
}

#[test]
fn every_documented_example_runs() {
    let guard = TestDir::new("agent-examples");
    let dir = guard.to_path_buf();
    // The caller's own candles: dataset 1, which the examples use.
    let mut own = import_payload(&hourly_candles(1_500));
    own["dataset"]["interval"] = json!("1h");
    let (imported, _) = call(&dir, "dataset.import", own, None);
    assert_eq!(imported.exit_code, EXIT_OK, "{}", imported.document);
    let hash = imported.document["result"]["datasetHash"].as_str().unwrap();
    let mut marks = vec![
        (DATASET_HASH, hash.to_owned()),
        // The fixture for market.fetch has one day, too little for the example's
        // sample lengths; tests/agent_market.rs previews one with shorter ones.
        (SNAPSHOT_ID, "a".repeat(64)),
    ];

    // Setup first, then the reads of what it left, each with the result field
    // that must not be empty. `!`: refused, for this reason and not for the
    // payload's shape: a finished run can no longer be paused, resumed or
    // cancelled, and 1,500 bars are too few for the example's folds.
    let order = [
        ("commands.list", ""),
        ("system.info", ""),
        ("dataset.import", ""),
        ("dataset.list", "datasets"),
        ("dataset.splitPlan", "plan"),
        ("dataset.candles", "candles"),
        ("market.instrument.list", "instruments"),
        ("market.fetch", "snapshotId"),
        ("market.snapshot.list", "snapshots"),
        ("strategy.validate", ""),
        ("strategy.save", ""),
        ("strategy.list", "strategies"),
        ("strategy.get", ""),
        ("strategy.setHidden", ""),
        ("evaluation.run", "outcome"),
        ("validation.list", "records"),
        ("validation.get", ""),
        ("evaluation.searchCost", ""),
        ("result.list", "summaries"),
        ("result.get", ""),
        ("research.attempt.list", "attempts"),
        ("research.attempt.get", ""),
        ("research.hypothesis.list", "hypotheses"),
        ("report.build", ""),
        ("discovery.start", ""),
        ("discovery.active", ""),
        ("discovery.progress", "run"),
        ("discovery.pause", "!no active coordinator"),
        ("discovery.resume", "!completed -> running"),
        ("discovery.cancel", "!is completed"),
        ("campaign.preview", "instruments"),
        ("campaign.freeze", ""),
        ("campaign.list", "campaigns"),
        ("campaign.start", "!NOT_ELIGIBLE"),
        ("campaign.admission", ""),
        ("ownership.read", ""),
        ("events.read", ""),
    ];
    let archive = published_day();
    let entries = catalog();
    let mut left: Vec<&str> = entries.iter().map(|entry| entry.name).collect();
    for (name, filled) in order {
        let position = left.iter().position(|known| *known == name);
        left.remove(position.unwrap_or_else(|| panic!("{name} is not in the catalog")));
        let entry = entries.iter().find(|entry| entry.name == name).unwrap();
        let payload = fill(&entry.example_payload, &marks);
        let (output, _) = call_from(&archive, &dir, name, payload, None);
        let document = &output.document;
        if let Some(reason) = filled.strip_prefix('!') {
            assert_eq!(output.exit_code, EXIT_REFUSED, "{name}: {document}");
            let message = document["error"]["message"].as_str().unwrap();
            assert!(message.contains(reason), "{name}: {message}");
            continue;
        }
        assert_eq!(output.exit_code, EXIT_OK, "{name}: {document}");
        let result = &document["result"];
        if !filled.is_empty() {
            let shown = &result[filled];
            let empty = shown.is_null() || shown.as_array().is_some_and(Vec::is_empty);
            assert!(!empty, "{name} shows nothing in {filled}: {result}");
        }
        match name {
            "strategy.validate" => assert_eq!(result["valid"], true, "{result}"),
            "evaluation.run" => assert_eq!(result["status"], "completed", "{result}"),
            "discovery.start" => {
                assert_eq!(document["finalRun"]["status"], "completed", "{document}")
            }
            "campaign.freeze" => marks.push((
                CAMPAIGN_ID,
                result["campaignId"].as_str().unwrap().to_owned(),
            )),
            _ => {}
        }
    }
    assert!(left.is_empty(), "no example run for {left:?}");
}

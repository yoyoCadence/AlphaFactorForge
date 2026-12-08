//! AGENT-API-2: `call` over a REAL file-based workspace, in process — own the
//! workspace, dispatch one envelope through the shared `Dispatcher`, wait in
//! the foreground for a started run to stop, replay by request id, refuse with
//! structured errors, enforce the agent profile (B5), and release.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::db::ownership::HolderKind;
use crate::error::AppError;
use crate::runtime::agent_cli::{self, CallOutput, EXIT_OK, EXIT_REFUSED};
use crate::runtime::open_workspace;

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        if self.0.exists() {
            if let Err(error) = std::fs::remove_dir_all(&self.0) {
                if !std::thread::panicking() {
                    panic!("temp dir {} not removed: {error}", self.0.display());
                }
            }
        }
    }
}

fn workspace_with_dataset() -> (TempDir, PathBuf, i64, String) {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("aff-agent-cli-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let guard = TempDir(dir.clone());
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    let db: SharedDb = Arc::new(Mutex::new(conn));
    let (dataset_id, dataset_hash) =
        import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    drop(db);
    (guard, dir, dataset_id, dataset_hash)
}

fn call(
    dir: &std::path::Path,
    command: &str,
    payload: Value,
    request_id: Option<&str>,
) -> (CallOutput, String) {
    let mut progress = Vec::new();
    let output = agent_cli::call(
        dir,
        command,
        payload,
        request_id.map(str::to_owned),
        &mut progress,
    )
    .unwrap_or_else(|error| panic!("{command}: {error}"));
    (output, String::from_utf8(progress).unwrap())
}

fn ok(dir: &std::path::Path, command: &str, payload: Value) -> Value {
    let (output, _) = call(dir, command, payload, None);
    assert_eq!(output.exit_code, EXIT_OK, "{command}: {}", output.document);
    output.document["result"].clone()
}

#[test]
fn call_runs_a_discovery_in_the_foreground_and_replays_by_request_id() {
    let (_guard, dir, dataset_id, dataset_hash) = workspace_with_dataset();
    let config = runner_config(dataset_id, &dataset_hash, 1);

    let (started, progress) = call(
        &dir,
        "discovery.start",
        config.clone(),
        Some("agent-request-1"),
    );
    assert_eq!(started.exit_code, EXIT_OK, "{}", started.document);
    let run_id = started.document["result"]["runId"].as_i64().unwrap();
    assert!(run_id > 0);
    assert_eq!(started.document["requestId"], "agent-request-1");
    assert_eq!(
        started.document["finalRun"]["status"], "completed",
        "the call waited for the run"
    );
    assert!(
        progress.contains(&format!("run {run_id}: completed")),
        "{progress}"
    );

    // Same request id: the first outcome is replayed, no second run exists.
    let (again, _) = call(&dir, "discovery.start", config, Some("agent-request-1"));
    assert_eq!(again.exit_code, EXIT_OK, "{}", again.document);
    assert_eq!(again.document["result"]["runId"], run_id);
    assert_eq!(again.document["finalRun"]["status"], "completed");

    let progress = ok(&dir, "discovery.progress", json!({ "runId": run_id }));
    assert_eq!(progress["run"]["status"], "completed");
    assert!(ok(&dir, "discovery.active", json!({}))["run"].is_null());
    let events = ok(&dir, "events.read", json!({ "afterEventId": 0 }));
    assert!(
        !events["events"].as_array().unwrap().is_empty(),
        "the run's events were ledgered"
    );
    let ownership = ok(&dir, "ownership.read", json!({}));
    let info = ok(&dir, "system.info", json!({}));
    assert_eq!(info["workspaceId"], ownership["workspaceId"]);
    assert_eq!(info["holderKind"], "service");
    assert_eq!(info["catalogVersion"], agent_cli::CATALOG_VERSION);
    assert!(
        info["epoch"].as_i64().unwrap() >= 7,
        "each call owned the workspace anew"
    );
    // Every call released the workspace: another owner can take it now.
    drop(open_workspace(&dir.join(crate::db::DB_FILE_NAME), HolderKind::Service).unwrap());
}

#[test]
fn refusals_are_structured_and_create_nothing() {
    let (_guard, dir, dataset_id, dataset_hash) = workspace_with_dataset();
    let refused = |command: &str, payload: Value| {
        let (output, _) = call(&dir, command, payload, None);
        assert_eq!(
            output.exit_code, EXIT_REFUSED,
            "{command}: {}",
            output.document
        );
        output.document
    };
    assert_eq!(
        refused("shell.exec", json!({}))["error"]["code"],
        "Validation"
    );
    assert_eq!(
        refused("discovery.active", json!([]))["error"]["code"],
        "Validation"
    );
    let missing = refused("discovery.cancel", json!({ "runId": 99_999 }));
    assert_eq!(missing["error"]["code"], "NotFound");
    assert!(
        missing["requestId"].is_string(),
        "a mutating refusal names its request id"
    );

    // B5: agents cannot loosen the gate or reweight the score, including when
    // the config would fail a parse that assumed a single core.
    let mut gate = runner_config(dataset_id, &dataset_hash, 1);
    gate["gateConfig"]["minTrades"] = json!(1);
    let mut wide = gate.clone();
    wide["maxConcurrency"] = json!(4096);
    let mut score = runner_config(dataset_id, &dataset_hash, 1);
    let weights = score["scoreConfig"]["weights"].as_object_mut().unwrap();
    let key = weights.keys().next().unwrap().clone();
    let weight = weights[&key].as_f64().unwrap();
    weights.insert(key, json!(weight * 2.0));
    for config in [gate, wide, score] {
        let document = refused("discovery.start", config.clone());
        assert_eq!(document["error"]["code"], "Validation");
        assert!(
            document["error"]["message"]
                .as_str()
                .unwrap()
                .contains("B5"),
            "{document}"
        );
        let campaign = refused(
            "campaign.start",
            json!({ "config": config, "campaignId": "c".repeat(64), "instrumentId": "crypto:binance:BTCUSDT" }),
        );
        assert!(
            campaign["error"]["message"]
                .as_str()
                .unwrap()
                .contains("B5"),
            "{campaign}"
        );
    }
    assert!(
        ok(&dir, "discovery.active", json!({}))["run"].is_null(),
        "no refused start created a run"
    );
    let events = ok(&dir, "events.read", json!({}));
    assert!(events["events"].as_array().unwrap().is_empty());

    // The catalog needs no workspace and creates none.
    let nowhere = dir.join("never-created");
    let (catalog, _) = call(&nowhere, "commands.list", json!({}), None);
    assert_eq!(catalog.exit_code, EXIT_OK);
    assert_eq!(
        catalog.document["result"]["catalogVersion"],
        agent_cli::CATALOG_VERSION
    );
    assert!(!nowhere.exists());
}

#[test]
fn a_workspace_owned_elsewhere_is_refused_before_any_dispatch() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let held = open_workspace(
        &dir.join(crate::db::DB_FILE_NAME),
        HolderKind::DesktopEmbedded,
    )
    .unwrap();
    let mut progress = Vec::new();
    let result = agent_cli::call(&dir, "ownership.read", json!({}), None, &mut progress);
    assert!(
        matches!(result, Err(AppError::NotOwner(_))),
        "the desktop keeps the workspace"
    );
    drop(held);
    assert_eq!(
        ok(&dir, "ownership.read", json!({}))["ownership"]["holderKind"],
        "service"
    );
}

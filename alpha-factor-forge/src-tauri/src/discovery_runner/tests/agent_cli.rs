//! AGENT-API-2: `call` over a REAL file-based workspace, in process — own the
//! workspace, dispatch one envelope through the shared `Dispatcher`, wait in
//! the foreground for a started run to stop, replay by request id, refuse with
//! structured errors, enforce the agent profile (B5), and release.
use std::path::PathBuf;

use super::*;
use crate::db::ownership::HolderKind;
use crate::error::AppError;
use crate::market::http::{testing::FakeFetcher, HttpFetcher};
use crate::runtime::agent_cli::{self, CallOutput, EXIT_OK, EXIT_REFUSED};
use crate::runtime::open_workspace;
use crate::test_dir::TestDir;

pub(super) fn workspace_with_dataset() -> (TestDir, PathBuf, i64, String) {
    let guard = TestDir::new("agent-cli-test");
    let dir = guard.to_path_buf();
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    let db: SharedDb = Arc::new(Mutex::new(conn));
    let (dataset_id, dataset_hash) =
        import_dataset(&db, &alternating_candles(240, 1_577_836_800_000));
    drop(db);
    (guard, dir, dataset_id, dataset_hash)
}

pub(super) fn call(
    dir: &std::path::Path,
    command: &str,
    payload: Value,
    request_id: Option<&str>,
) -> (CallOutput, String) {
    call_from(&FakeFetcher::new(), dir, command, payload, request_id)
}

pub(super) fn call_from(
    fetcher: &dyn HttpFetcher,
    dir: &std::path::Path,
    command: &str,
    payload: Value,
    request_id: Option<&str>,
) -> (CallOutput, String) {
    let mut progress = Vec::new();
    let output = agent_cli::call_with(
        dir,
        command,
        &payload.to_string(),
        request_id.map(str::to_owned),
        &mut progress,
        fetcher,
    )
    .unwrap_or_else(|error| panic!("{command}: {error}"));
    (output, String::from_utf8(progress).unwrap())
}

/// `runner_config` with the Gate that a new agent run must pin.
fn agent_config(dataset_id: i64, dataset_hash: &str) -> Value {
    let mut config = runner_config(dataset_id, dataset_hash, 1);
    config["contracts"]["gate"] = json!("gate-v2");
    config["contracts"]["randomEntry"] = json!("random-entry-v2");
    config
}

pub(super) fn ok(dir: &std::path::Path, command: &str, payload: Value) -> Value {
    let (output, _) = call(dir, command, payload, None);
    assert_eq!(output.exit_code, EXIT_OK, "{command}: {}", output.document);
    output.document["result"].clone()
}

#[test]
fn call_runs_a_discovery_in_the_foreground_and_replays_by_request_id() {
    let (_guard, dir, dataset_id, dataset_hash) = workspace_with_dataset();
    let config = agent_config(dataset_id, &dataset_hash);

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

    // B5: agents cannot loosen the gate, choose the weaker one of old runs or
    // reweight the score, including when the config would fail a parse that
    // assumed a single core.
    let old_gate = runner_config(dataset_id, &dataset_hash, 1);
    assert_eq!(old_gate["contracts"]["gate"], "gate-v1");
    let mut gate = agent_config(dataset_id, &dataset_hash);
    gate["gateConfig"]["minTrades"] = json!(1);
    let mut wide = gate.clone();
    wide["maxConcurrency"] = json!(4096);
    let mut score = agent_config(dataset_id, &dataset_hash);
    let weights = score["scoreConfig"]["weights"].as_object_mut().unwrap();
    let key = weights.keys().next().unwrap().clone();
    let weight = weights[&key].as_f64().unwrap();
    weights.insert(key, json!(weight * 2.0));
    for config in [old_gate, gate, wide, score] {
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
    let result = agent_cli::call(&dir, "ownership.read", "{}", None, &mut progress);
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

pub(super) fn import_payload(candles: &[Candle]) -> Value {
    json!({
        "dataset": { "exchange": "binance", "symbol": "BTCUSDT", "interval": "1d", "source": "agent-test" },
        "candles": candles,
    })
}

#[test]
fn an_agent_imports_a_dataset_reads_only_its_visible_prefix_and_runs_discovery_on_it() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let candles = alternating_candles(240, 1_600_000_000_000);
    let imported = ok(&dir, "dataset.import", import_payload(&candles));
    let id = imported["datasetId"].as_i64().unwrap();
    let hash = imported["datasetHash"].as_str().unwrap().to_owned();
    assert_eq!(imported["candleCount"], 240);
    assert_eq!(
        imported["agentVisibleBars"], 192,
        "240 bars: Test is the last 48"
    );
    // Content idempotency: the same content is the same dataset.
    let mut shuffled = candles.clone();
    shuffled.reverse();
    let again = ok(&dir, "dataset.import", import_payload(&shuffled));
    assert_eq!(
        (again["datasetId"].as_i64(), again["datasetHash"].as_str()),
        (Some(id), Some(hash.as_str()))
    );
    let mut changed = candles.clone();
    changed[7].close += 1.0;
    let other = ok(&dir, "dataset.import", import_payload(&changed));
    assert_ne!(other["datasetHash"], json!(hash));
    let listed = ok(&dir, "dataset.list", json!({}));
    assert!(listed["datasets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["datasetId"] == id && d["datasetHash"] == json!(hash)));

    // B2 boundary: exactly the 192 bars before any possible Test bar.
    let all = ok(&dir, "dataset.candles", json!({ "datasetId": id }));
    let page = all["candles"].as_array().unwrap();
    assert_eq!(
        (
            page.len(),
            all["nextFrom"].is_null(),
            all["totalBars"].as_i64()
        ),
        (192, true, Some(240))
    );
    for (index, candle) in page.iter().enumerate() {
        assert_eq!(
            candle["timestamp"], candles[index].timestamp,
            "bar {index} in timestamp order"
        );
    }
    let last = ok(
        &dir,
        "dataset.candles",
        json!({ "datasetId": id, "from": 191, "limit": 5 }),
    );
    assert_eq!(
        last["candles"].as_array().unwrap().len(),
        1,
        "the last visible bar (exact)"
    );
    let beyond = ok(
        &dir,
        "dataset.candles",
        json!({ "datasetId": id, "from": 192 }),
    );
    assert!(
        beyond["candles"].as_array().unwrap().is_empty(),
        "the first Test-capable bar (+1) is never returned"
    );
    let paged = ok(
        &dir,
        "dataset.candles",
        json!({ "datasetId": id, "from": 0, "limit": 100 }),
    );
    assert_eq!(paged["nextFrom"], 100);
    let plan = ok(
        &dir,
        "dataset.splitPlan",
        json!({ "datasetId": id, "embargoBars": 10 }),
    );
    assert!(plan["plan"]["test"]["from"].as_i64().unwrap() >= 192);
    assert_eq!(plan["agentVisibleBars"], 192);

    // The agent's own dataset feeds discovery through the same command line.
    let (run, _) = call(&dir, "discovery.start", agent_config(id, &hash), None);
    assert_eq!(run.exit_code, EXIT_OK, "{}", run.document);
    assert_eq!(run.document["finalRun"]["status"], "completed");
}

#[test]
fn invalid_imports_and_reads_are_refused_without_writes() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let before = ok(&dir, "dataset.list", json!({}))["datasets"]
        .as_array()
        .unwrap()
        .len();
    let candles = alternating_candles(20, 1_600_000_000_000);
    let mut duplicate = candles.clone();
    duplicate[3].timestamp = duplicate[2].timestamp;
    let mut bad_bar = candles.clone();
    bad_bar[4].high = bad_bar[4].low - 1.0;
    for (case, payload) in [
        ("empty", import_payload(&[])),
        ("duplicate timestamp", import_payload(&duplicate)),
        ("quality rule", import_payload(&bad_bar)),
        (
            "unknown key",
            json!({ "dataset": { "exchange": "b", "symbol": "s", "interval": "1d", "source": "x" }, "candles": candles, "datasetHash": "forged" }),
        ),
        (
            "missing metadata",
            json!({ "dataset": { "exchange": "b" }, "candles": candles }),
        ),
        (
            "blank exchange",
            json!({ "dataset": { "exchange": "", "symbol": "s", "interval": "1d", "source": "x" }, "candles": candles }),
        ),
    ] {
        let (output, _) = call(&dir, "dataset.import", payload, None);
        assert_eq!(
            output.exit_code, EXIT_REFUSED,
            "{case}: {}",
            output.document
        );
    }
    assert_eq!(
        ok(&dir, "dataset.list", json!({}))["datasets"]
            .as_array()
            .unwrap()
            .len(),
        before
    );
    // Daily bars filed under any other interval would be annualised wrongly.
    for (interval, reason) in [
        ("1h", "the bars are 86400000 ms apart (1d)"),
        ("1w", "must be one of 1m, 3m, 5m, 15m, 1h, 4h, 1d"),
        ("1D", "must be one of"),
    ] {
        let mut payload = import_payload(&candles);
        payload["dataset"]["interval"] = json!(interval);
        let (output, _) = call(&dir, "dataset.import", payload, None);
        assert_eq!(output.document["error"]["code"], "Validation", "{interval}");
        let message = output.document["error"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{interval}: {message}");
    }
    assert_eq!(
        ok(&dir, "dataset.list", json!({}))["datasets"]
            .as_array()
            .unwrap()
            .len(),
        before
    );
    let (missing, _) = call(
        &dir,
        "dataset.candles",
        json!({ "datasetId": 99_999 }),
        None,
    );
    assert_eq!(missing.document["error"]["code"], "NotFound");
    for payload in [
        json!({ "datasetId": 1, "limit": 0 }),
        json!({ "datasetId": 1, "limit": 5001 }),
        json!({ "datasetId": 0 }),
        json!({ "datasetId": 1, "to": 9 }),
    ] {
        let (output, _) = call(&dir, "dataset.candles", payload.clone(), None);
        assert_eq!(output.document["error"]["code"], "Validation", "{payload}");
    }
}

pub(super) fn params_strategy() -> Value {
    runner_config(1, "unused", 1)["bases"][0]["strategy"].clone()
}

#[test]
fn strategies_are_validated_by_the_engine_and_saved_as_agent_candidates_only() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let strategy = params_strategy();

    let valid = ok(&dir, "strategy.validate", json!({ "strategy": strategy }));
    assert_eq!(
        (valid["valid"].as_bool(), valid["mode"].as_str()),
        (Some(true), Some("params"))
    );
    let hash = valid["strategyHash"].as_str().unwrap().to_owned();
    let dsl = dsl_runner_config(1, "unused")["bases"][0]["strategy"].clone();
    let dsl_checked = ok(&dir, "strategy.validate", json!({ "strategy": dsl }));
    assert_eq!(
        (
            dsl_checked["valid"].as_bool(),
            dsl_checked["strategyHash"].is_null()
        ),
        (Some(true), true)
    );
    let mut broken = strategy.clone();
    broken["fastMA"] = json!(0);
    let invalid = ok(&dir, "strategy.validate", json!({ "strategy": broken }));
    assert_eq!(invalid["valid"], false);
    assert!(
        invalid["errors"][0].as_str().unwrap().contains("fastMA"),
        "{invalid}"
    );
    let mut code = strategy.clone();
    code["mode"] = json!("code");
    let refused_mode = ok(
        &dir,
        "strategy.validate",
        json!({ "strategy": code.clone() }),
    );
    assert!(
        refused_mode["errors"][0].as_str().unwrap().contains("B6"),
        "{refused_mode}"
    );

    // Save: a new agent candidate, then content idempotency without renaming.
    let saved = ok(
        &dir,
        "strategy.save",
        json!({ "name": "agent candidate", "strategy": strategy }),
    );
    assert_eq!(
        (saved["created"].as_bool(), saved["strategyHash"].as_str()),
        (Some(true), Some(hash.as_str()))
    );
    let id = saved["strategyId"].as_i64().unwrap();
    let again = ok(
        &dir,
        "strategy.save",
        json!({ "name": "renamed", "strategy": strategy }),
    );
    assert_eq!(
        (again["created"].as_bool(), again["strategyId"].as_i64()),
        (Some(false), Some(id))
    );
    let stored = ok(&dir, "strategy.get", json!({ "strategyId": id }));
    assert_eq!(
        (
            stored["name"].as_str(),
            stored["source"].as_str(),
            stored["lifecycle"].as_str(),
            stored["type"].as_str()
        ),
        (
            Some("agent candidate"),
            Some("ai"),
            Some("candidate"),
            Some("params")
        )
    );
    assert_eq!(stored["definition"]["fastMA"], strategy["fastMA"]);
    assert_eq!(
        stored["definition"]["numericPolicy"],
        "json-f64-roundtrip-v1"
    );
    let listed = ok(&dir, "strategy.list", json!({}));
    assert!(listed["strategies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["strategyId"] == id
            && s["strategyHash"] == json!(hash)
            && s["hidden"] == json!(false)));

    // Hidden: marked in the list, still readable, and not listed again by a save.
    let hide = |hidden: bool| json!({ "strategyId": id, "hidden": hidden });
    assert_eq!(ok(&dir, "strategy.setHidden", hide(true)), hide(true));
    ok(
        &dir,
        "strategy.save",
        json!({ "name": "agent candidate", "strategy": strategy }),
    );
    ok(&dir, "strategy.get", json!({ "strategyId": id }));
    let is_hidden = || {
        ok(&dir, "strategy.list", json!({}))["strategies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["strategyId"] == id)
            .unwrap()["hidden"]
            .clone()
    };
    assert_eq!(is_hidden(), json!(true));
    ok(&dir, "strategy.setHidden", hide(false));
    assert_eq!(is_hidden(), json!(false));

    // B6 refusals write nothing.
    let count = listed["strategies"].as_array().unwrap().len();
    for (case, payload) in [
        ("code mode", json!({ "name": "x", "strategy": code })),
        ("dsl library save", json!({ "name": "x", "strategy": dsl })),
        ("invalid params", json!({ "name": "x", "strategy": broken })),
        ("blank name", json!({ "name": "  ", "strategy": strategy })),
        (
            "unknown key",
            json!({ "name": "x", "strategy": strategy, "lifecycle": "validated" }),
        ),
    ] {
        let (output, _) = call(&dir, "strategy.save", payload, None);
        assert_eq!(
            output.exit_code, EXIT_REFUSED,
            "{case}: {}",
            output.document
        );
    }
    assert_eq!(
        ok(&dir, "strategy.list", json!({}))["strategies"]
            .as_array()
            .unwrap()
            .len(),
        count
    );
    let (missing, _) = call(&dir, "strategy.get", json!({ "strategyId": 99_999 }), None);
    assert_eq!(missing.document["error"]["code"], "NotFound");
}

#[test]
fn an_agent_save_never_relabels_a_persons_identical_strategy() {
    let (_guard, dir, _, _) = workspace_with_dataset();
    let strategy = params_strategy();
    let mut document = strategy.as_object().unwrap().clone();
    document.insert(
        "definitionVersion".into(),
        json!("manual-strategy-definition-v1"),
    );
    document.insert("numericPolicy".into(), json!("json-f64-roundtrip-v1"));
    let text = serde_json::to_string(&Value::Object(document)).unwrap();
    let human_id = {
        let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
        repositories::insert_verified_strategy(
            &conn,
            &crate::db::repositories::StrategyDef {
                id: None,
                name: "my hand-built strategy".into(),
                kind: "params".into(),
                dsl_json: None,
                original_definition_json: text.clone(),
                param_schema_json: None,
                source: "manual".into(),
                ai_prompt_hash: None,
                strategy_hash: crate::identity::strategy_hash_from_definition_json(&text).unwrap(),
                lifecycle: "candidate".into(),
                parent_strategy_id: None,
            },
        )
        .unwrap()
    };
    let saved = ok(
        &dir,
        "strategy.save",
        json!({ "name": "agent copy", "strategy": strategy }),
    );
    assert_eq!(
        (saved["created"].as_bool(), saved["strategyId"].as_i64()),
        (Some(false), Some(human_id))
    );
    let (refused, _) = call(
        &dir,
        "strategy.setHidden",
        json!({ "strategyId": human_id, "hidden": true }),
        None,
    );
    assert_eq!(refused.document["error"]["code"], "Validation");
    let stored = ok(&dir, "strategy.get", json!({ "strategyId": human_id }));
    assert_eq!(
        (stored["name"].as_str(), stored["source"].as_str()),
        (Some("my hand-built strategy"), Some("manual"))
    );
}

/// Review finding on #251: serde_json's default float parse is not always
/// correctly rounded, so a strategy re-serialized from it could store a
/// neighbouring binary64 and get a different identity than the desktop's.
#[test]
fn strategy_numbers_keep_the_callers_tokens_under_the_rounded_policy() {
    // The default parse misreads this token, but the rounded value survives
    // the runner's storage, so NUMERIC-JSON-002b admits it.
    const LITERAL: &str = "0.00369444444444000169";
    let correctly_rounded: f64 = LITERAL.parse().unwrap();
    let default_parse: f64 = serde_json::from_str(LITERAL).unwrap();
    assert_ne!(
        correctly_rounded.to_bits(),
        default_parse.to_bits(),
        "premise: the default parse differs for this token"
    );

    let (_guard, dir, _, _) = workspace_with_dataset();
    let mut strategy = params_strategy();
    strategy["feePct"] = json!("__FEE__");
    let strategy_text = strategy.to_string().replace("\"__FEE__\"", LITERAL);
    let payload = format!(r#"{{"name":"token test","strategy":{strategy_text}}}"#);
    let mut progress = Vec::new();
    let saved = agent_cli::call(&dir, "strategy.save", &payload, None, &mut progress).unwrap();
    assert_eq!(saved.exit_code, EXIT_OK, "{}", saved.document);
    let id = saved.document["result"]["strategyId"].as_i64().unwrap();

    // The identity the desktop computes for the same document text.
    let inner = strategy_text.trim().strip_prefix('{').unwrap();
    let document = format!(
        r#"{{"definitionVersion":"manual-strategy-definition-v1","numericPolicy":"json-f64-roundtrip-v1",{inner}"#
    );
    assert_eq!(
        saved.document["result"]["strategyHash"],
        json!(crate::identity::strategy_hash_from_definition_json(&document).unwrap())
    );
    let validated = agent_cli::call(
        &dir,
        "strategy.validate",
        &format!(r#"{{"strategy":{strategy_text}}}"#),
        None,
        &mut progress,
    )
    .unwrap();
    assert_eq!(
        validated.document["result"]["strategyHash"],
        saved.document["result"]["strategyHash"]
    );
    // The stored definition reads back as the correctly rounded value.
    let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
    let row = repositories::get_strategy_by_id(&conn, id).unwrap();
    let (_, definition) = crate::identity::verified_strategy_definition(&row).unwrap();
    assert_eq!(
        definition["feePct"].as_f64().unwrap().to_bits(),
        correctly_rounded.to_bits()
    );
    // A strategy that declares its own policy markers is refused.
    let marked = format!(
        r#"{{"name":"x","strategy":{{"numericPolicy":"serde-json-default-v1",{}}}"#,
        strategy_text.trim().strip_prefix('{').unwrap()
    );
    let refused = agent_cli::call(&dir, "strategy.save", &marked, None, &mut progress).unwrap();
    assert_eq!(refused.exit_code, EXIT_REFUSED, "{}", refused.document);
}

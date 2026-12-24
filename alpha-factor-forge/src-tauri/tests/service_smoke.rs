//! P04a — the REAL `alpha-factor-forge-service` binary, spawned as a
//! process on an isolated workspace: it publishes its endpoint, answers the
//! control API with the bearer token and refuses without it, refuses a
//! second service on the same workspace with the documented exit code, and
//! `stop` drains it, withdraws the endpoint, and lets the next host in.
//!
//! An integration test sees only the package's library (the pure core), so
//! the few lines of HTTP it needs are here; the unit tests inside the
//! binary cover the protocol itself. The binary path comes from Cargo
//! (`CARGO_BIN_EXE_alpha-factor-forge-service`), so this runs wherever
//! `cargo test` does — including the CI cargo-check lane on Windows.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const SERVICE: &str = env!("CARGO_BIN_EXE_alpha-factor-forge-service");
const TIMEOUT: Duration = Duration::from_secs(60);

/// The isolated workspace; removed afterwards. Nothing here touches the
/// user's data directory: every invocation passes `--data-dir`. Declared
/// before any `Spawned` so it is dropped after them (services killed first).
struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.0.exists() {
            std::fs::remove_dir_all(&self.0).unwrap_or_else(|error| {
                panic!("workspace {} not removed: {error}", self.0.display())
            });
        }
        let registry = self.0.with_extension("registry");
        if registry.exists() {
            std::fs::remove_dir_all(&registry).unwrap_or_else(|error| {
                panic!("registry {} not removed: {error}", registry.display())
            });
        }
    }
}

/// Kills the service if the test fails before `stop` did.
struct Spawned {
    child: Child,
}

impl Drop for Spawned {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn fresh_dir(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aff-service-smoke-{}-{label}", std::process::id()))
}

fn service(args: &[&str], dir: &Path) -> Command {
    let mut command = Command::new(SERVICE);
    command.env(
        "AFF_TEST_TRIAL_REGISTRY_DIR",
        dir.with_extension("registry"),
    );
    command.args(args).arg("--data-dir").arg(dir);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn wait_for_manifest(dir: &Path) -> (Value, String) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let (Ok(manifest), Ok(token)) = (
            std::fs::read_to_string(dir.join("control-endpoint.json")),
            std::fs::read_to_string(dir.join("control-token")),
        ) {
            if let Ok(manifest) = serde_json::from_str::<Value>(&manifest) {
                if manifest["port"].as_u64().is_some() && token.trim().len() == 64 {
                    return (manifest, token.trim().to_string());
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "the service never published an endpoint in {}",
            dir.display()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// One HTTP/1.1 request; returns (status, JSON body).
fn http(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(value).unwrap())
        .unwrap_or_default();
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if let Some(token) = token {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if method == "POST" {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    head.push_str("\r\n");
    let mut stream =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(5))
            .unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&payload).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").expect("a complete response");
    let status: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn port_answers(port: u16) -> bool {
    TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1)).is_ok()
}

#[test]
fn the_service_binary_owns_a_workspace_serves_the_control_api_and_stops_cleanly() {
    let workspace = Workspace(fresh_dir("lifecycle"));
    let dir = workspace.0.clone();
    let child = service(&["run"], &dir)
        .spawn()
        .expect("spawn the service binary");
    let mut spawned = Spawned { child };

    let (manifest, token) = wait_for_manifest(&dir);
    let port = manifest["port"].as_u64().unwrap() as u16;
    assert_eq!(manifest["manifestVersion"], "control-endpoint-v1");
    assert_eq!(manifest["holderKind"], "service");
    assert_eq!(manifest["pid"], spawned.child.id());
    assert!(
        dir.join("alphafactorforge.sqlite3").is_file(),
        "the workspace database was created"
    );
    assert!(dir.join("ownership.lock").is_file());

    // The token gates every route.
    let (status, body) = http(port, "GET", "/v1/info", None, None);
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (401, Some("Unauthorized"))
    );
    let (status, info) = http(port, "GET", "/v1/info", Some(&token), None);
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["workspaceId"], manifest["workspaceId"]);
    assert_eq!(info["instanceId"], manifest["instanceId"]);
    assert_eq!(info["pid"], spawned.child.id());
    assert_eq!(info["commandProtocolVersion"], "research-command-v1");

    // A real envelope through the same dispatcher the desktop uses.
    let envelope = json!({
        "protocolVersion": "research-command-v1",
        "workspaceId": manifest["workspaceId"],
        "requestId": "smoke-ownership",
        "command": "ownership.read",
        "payload": {},
    });
    let (status, answer) = http(port, "POST", "/v1/commands", Some(&token), Some(&envelope));
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["result"]["workspaceId"], manifest["workspaceId"]);
    assert_eq!(answer["result"]["ownership"]["holderKind"], "service");
    let mut foreign = envelope.clone();
    foreign["workspaceId"] = json!("0".repeat(32));
    let (status, answer) = http(port, "POST", "/v1/commands", Some(&token), Some(&foreign));
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (400, Some("WorkspaceMismatch"))
    );
    let (status, page) = http(
        port,
        "GET",
        "/v1/events?afterEventId=0&waitMs=0",
        Some(&token),
        None,
    );
    assert_eq!(status, 200);
    assert_eq!(page["events"], json!([]));

    // 雙啟: a second service on the same workspace exits with code 2 and
    // leaves the first untouched.
    let second = service(&["run"], &dir)
        .output()
        .expect("run a second service");
    assert_eq!(
        second.status.code(),
        Some(2),
        "stderr: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(String::from_utf8_lossy(&second.stderr).contains("owns this workspace"));
    assert_eq!(
        http(port, "GET", "/v1/info", Some(&token), None).0,
        200,
        "the first still answers"
    );

    // `status` sees it live; `stop` drains it and waits for it to be gone.
    let status_output = service(&["status"], &dir).output().unwrap();
    assert_eq!(status_output.status.code(), Some(0));
    let printed: Value = serde_json::from_slice(&status_output.stdout).unwrap();
    assert_eq!(printed["live"]["pid"], spawned.child.id());

    let stop = service(&["stop"], &dir).output().unwrap();
    assert_eq!(
        stop.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&stop.stderr)
    );
    assert!(String::from_utf8_lossy(&stop.stdout).contains("service stopped"));
    let exit = spawned.child.wait().expect("the service exits after stop");
    assert_eq!(exit.code(), Some(0));
    assert!(
        !dir.join("control-endpoint.json").exists(),
        "endpoint withdrawn"
    );
    assert!(!dir.join("control-token").exists());
    assert!(!port_answers(port));
    let mut log = String::new();
    spawned
        .child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut log)
        .unwrap();
    assert!(log.contains("listening on 127.0.0.1:"), "{log}");
    assert!(log.contains("shutdown requested"), "{log}");
    assert!(log.contains("stopped"), "{log}");
    assert!(!log.contains(&token), "the token is never logged");

    // With the lock released, the next host gets in; without a service,
    // `stop` and `status` say so with exit code 4.
    assert_eq!(
        service(&["stop"], &dir).output().unwrap().status.code(),
        Some(4)
    );
    assert_eq!(
        service(&["status"], &dir).output().unwrap().status.code(),
        Some(4)
    );
    let mut again = Spawned {
        child: service(&["run"], &dir).spawn().unwrap(),
    };
    let (manifest, _) = wait_for_manifest(&dir);
    assert_eq!(manifest["epoch"], 2, "the next owner bumped the epoch");
    assert_eq!(
        service(&["stop"], &dir).output().unwrap().status.code(),
        Some(0)
    );
    assert_eq!(again.child.wait().unwrap().code(), Some(0));
    drop(again);
    drop(spawned);
    drop(workspace);
}

#[test]
fn usage_errors_and_help_have_their_exit_codes() {
    let help = Command::new(SERVICE).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("USAGE"));
    let bad = Command::new(SERVICE).arg("serve").output().unwrap();
    assert_eq!(bad.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unexpected argument"));
}

/// AGENT-API-2: the real binary's agent command line. `commands --json` needs
/// no workspace; each `call` prints exactly one JSON document and exits with
/// the fixed code: 0 ok, 1 refused, 2 owned elsewhere, 64 usage.
#[test]
fn the_agent_command_line_prints_one_json_document_with_fixed_exit_codes() {
    let catalog = Command::new(SERVICE)
        .args(["commands", "--json"])
        .output()
        .unwrap();
    assert_eq!(catalog.status.code(), Some(0));
    let catalog: Value = serde_json::from_slice(&catalog.stdout).expect("one JSON document");
    assert_eq!(catalog["catalogVersion"], "command-catalog-v1");
    let names: Vec<&str> = catalog["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for name in [
        "commands.list",
        "system.info",
        "discovery.start",
        "events.read",
        "campaign.start",
    ] {
        assert!(names.contains(&name), "{name}");
    }

    let workspace = Workspace(fresh_dir("agent-call"));
    let dir = workspace.0.clone();
    let run = |args: &[&str]| {
        let output = service(args, &dir).output().unwrap();
        let document: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
            panic!(
                "{args:?}: stdout is not one JSON document ({e}): {}",
                String::from_utf8_lossy(&output.stdout)
            )
        });
        (output.status.code(), document)
    };
    let (code, info) = run(&["call", "system.info"]);
    assert_eq!(code, Some(0), "{info}");
    assert_eq!(info["result"]["holderKind"], "service");
    let (code, ownership) = run(&["call", "ownership.read"]);
    assert_eq!(code, Some(0), "{ownership}");
    assert_eq!(
        ownership["result"]["workspaceId"],
        info["result"]["workspaceId"]
    );
    let (code, missing) = run(&[
        "call",
        "discovery.cancel",
        "--payload",
        r#"{"runId":99}"#,
        "--request-id",
        "smoke-cancel",
    ]);
    assert_eq!(
        (code, missing["error"]["code"].as_str()),
        (Some(1), Some("NotFound")),
        "{missing}"
    );
    assert_eq!(missing["requestId"], "smoke-cancel");
    let (code, usage) = run(&["call", "discovery.progress", "--payload", "{not json"]);
    assert_eq!(
        (code, usage["error"]["code"].as_str()),
        (Some(64), Some("Validation")),
        "{usage}"
    );
    // Argument errors also print one JSON document (no --data-dir appended
    // here: the missing value must be the parse failure itself).
    for args in [
        &["call", "discovery.progress", "--payload"][..],
        &["call", "x", "--payload", "{}", "--payload-file", "f"],
    ] {
        let output = Command::new(SERVICE).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        let document: Value =
            serde_json::from_slice(&output.stdout).expect("one JSON document on an argument error");
        assert_eq!(document["error"]["code"], "Validation", "{args:?}");
    }
    // The catalog never resolves or creates a workspace, even an unusable one.
    let unusable = dir.join("blocked");
    std::fs::write(&unusable, b"a file, not a directory").unwrap();
    let nested = unusable.join("workspace");
    let output = Command::new(SERVICE)
        .args(["call", "commands.list", "--data-dir"])
        .arg(&nested)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let listed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(listed["result"]["catalogVersion"], "command-catalog-v1");
    assert!(!nested.exists());

    // AGENT-API-3a: import from a payload file, then read only the B2 prefix.
    let candles: Vec<Value> = (0..10)
        .map(|i| json!({ "timestamp": 1_600_000_000_000_i64 + i * 3_600_000, "open": 10.0, "high": 11.0, "low": 9.0, "close": 10.5, "volume": 1.0 }))
        .collect();
    let payload_file = dir.with_extension("payload.json");
    std::fs::write(&payload_file, json!({ "dataset": { "exchange": "binance", "symbol": "BTCUSDT", "interval": "1h", "source": "smoke" }, "candles": candles }).to_string()).unwrap();
    let (code, imported) = run(&[
        "call",
        "dataset.import",
        "--payload-file",
        payload_file.to_str().unwrap(),
    ]);
    std::fs::remove_file(&payload_file).unwrap();
    assert_eq!(code, Some(0), "{imported}");
    assert_eq!(
        imported["result"]["agentVisibleBars"], 8,
        "10 bars: the last 2 can be Test"
    );
    let id = imported["result"]["datasetId"].as_i64().unwrap();
    let (code, read) = run(&[
        "call",
        "dataset.candles",
        "--payload",
        &json!({ "datasetId": id }).to_string(),
    ]);
    assert_eq!(
        (code, read["result"]["candles"].as_array().map(Vec::len)),
        (Some(0), Some(8)),
        "{read}"
    );

    // While a service owns the workspace, `call` is refused with exit 2.
    let child = service(&["run"], &dir)
        .spawn()
        .expect("spawn the service binary");
    let _spawned = Spawned { child };
    wait_for_manifest(&dir);
    let held = service(&["call", "ownership.read"], &dir).output().unwrap();
    assert_eq!(
        held.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&held.stderr)
    );
    let held: Value =
        serde_json::from_slice(&held.stdout).expect("one JSON document even when refused");
    assert_eq!(
        (
            held["error"]["code"].as_str(),
            held["error"]["retryable"].as_bool()
        ),
        (Some("NotOwner"), Some(true))
    );
    assert_eq!(
        service(&["stop"], &dir).output().unwrap().status.code(),
        Some(0)
    );
}

/// AGENT-API-5: the real binary evaluates an agent's strategy on an agent's
/// dataset and `--record-out` writes `result.record` byte-for-byte as pretty
/// JSON with LF endings, creating the record's directories.
#[test]
fn the_agent_command_line_evaluates_a_strategy_and_writes_its_record() {
    let workspace = Workspace(fresh_dir("agent-evaluation"));
    let dir = workspace.0.clone();
    let run = |args: &[&str]| run_json(args, &dir);
    let (dataset_id, strategy_id) = dataset_and_strategy(&dir);

    let record_path = dir
        .with_extension("records")
        .join("research-runs/agent/x/record.json");
    let payload = json!({ "strategyId": strategy_id, "datasetId": dataset_id }).to_string();
    let (code, evaluated, progress) = run(&[
        "call",
        "evaluation.run",
        "--payload",
        &payload,
        "--request-id",
        "smoke-eval",
        "--record-out",
        record_path.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(0), "{evaluated}\n{progress}");
    assert_eq!(evaluated["requestId"], "smoke-eval");
    let result = &evaluated["result"];
    assert_eq!(result["status"], "completed", "{progress}");
    assert!(progress.contains("completed"), "{progress}");
    assert_eq!(result["trials"]["datasetTrialCount"], 1);
    let record = &result["record"];
    assert_eq!(record["recordVersion"], "agent-evaluation-record-v1");
    let written = std::fs::read(&record_path).expect("--record-out wrote the record");
    // Byte format: pretty JSON, LF, trailing newline. Content: the file and
    // stdout carry the same number tokens, so the same reader gives the same
    // value (re-serializing a default-parsed value could move an ulp).
    let expected = String::from_utf8(written).unwrap();
    assert!(
        expected.starts_with("{\n  \"") && expected.ends_with("}\n") && !expected.contains('\r'),
        "{expected}"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&expected).unwrap(),
        *record,
        "the file is result.record"
    );

    // A replay by request id answers with the same run and rewrites the same bytes.
    std::fs::remove_file(&record_path).unwrap();
    let (code, replayed, _) = run(&[
        "call",
        "evaluation.run",
        "--payload",
        &payload,
        "--request-id",
        "smoke-eval",
        "--record-out",
        record_path.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(0), "{replayed}");
    assert_eq!(replayed["result"]["runId"], result["runId"]);
    assert_eq!(std::fs::read_to_string(&record_path).unwrap(), expected);
    std::fs::remove_dir_all(dir.with_extension("records")).unwrap();

    // The query commands answer over the same workspace.
    let (code, listed, _) = run(&[
        "call",
        "result.list",
        "--payload",
        &json!({ "datasetId": dataset_id }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{listed}");
    let segments: Vec<&str> = listed["result"]["summaries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["segment"].as_str().unwrap())
        .collect();
    assert!(
        !segments.is_empty()
            && segments
                .iter()
                .all(|segment| ["train", "validation"].contains(segment)),
        "{segments:?}"
    );
    let record_id = result["outcome"]["validationRecordId"].as_i64().unwrap();
    let (code, fetched, _) = run(&[
        "call",
        "validation.get",
        "--payload",
        &json!({ "validationRecordId": record_id }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{fetched}");
    assert_eq!(
        fetched["result"]["record"]["validationMetrics"],
        result["outcome"]["validation"]
    );
    // AGENT-API-6a: the run's research history through the same binary.
    let (code, attempts, _) = run(&[
        "call",
        "research.attempt.list",
        "--payload",
        &json!({ "discoveryRunId": result["runId"] }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{attempts}");
    let attempt_id = attempts["result"]["attempts"][0]["id"]
        .as_i64()
        .expect("one attempt");
    let (code, detail, _) = run(&[
        "call",
        "research.attempt.get",
        "--payload",
        &json!({ "attemptId": attempt_id }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{detail}");
    assert_eq!(detail["result"]["result"]["version"], "candidate-result-v1");
    assert!(detail["result"]["resultError"].is_null(), "{detail}");
    // AGENT-API-6b: a validation trades CSV through the same binary.
    let (code, built, _) = run(&[
        "call",
        "report.build",
        "--payload",
        &json!({ "attemptId": attempt_id, "segment": "validation", "format": "csv" }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{built}");
    let text = built["result"]["text"].as_str().unwrap();
    assert!(text.starts_with("entry_time,entry_time_iso,exit_time,exit_time_iso,side,entry_price,exit_price,pnl,pnl_pct,reason\n"), "{text}");
    let (code, test_segment, _) = run(&[
        "call",
        "report.build",
        "--payload",
        &json!({ "attemptId": attempt_id, "segment": "test" }).to_string(),
    ]);
    assert_eq!(
        (code, test_segment["error"]["code"].as_str()),
        (Some(1), Some("Validation")),
        "{test_segment}"
    );

    // --record-out belongs to evaluation.run only: a usage error, as JSON.
    let output = service(&["call", "result.list", "--record-out", "r.json"], &dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(64));
    let document: Value =
        serde_json::from_slice(&output.stdout).expect("one JSON document on an argument error");
    assert_eq!(document["error"]["code"], "Validation");
}

/// One command of the real binary: exit code, its JSON document, and stderr.
fn run_json(args: &[&str], dir: &Path) -> (Option<i32>, Value, String) {
    let output = service(args, dir).output().unwrap();
    let document: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: stdout is not one JSON document ({e}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    (
        output.status.code(),
        document,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A dataset and a strategy to evaluate; returns their ids.
fn dataset_and_strategy(dir: &Path) -> (i64, i64) {
    let run = |args: &[&str]| run_json(args, dir);
    let candles: Vec<Value> = (0..240_i64)
        .map(|i| {
            let close = if i % 2 == 0 { 110.0 } else { 90.0 };
            json!({ "timestamp": 1_600_000_000_000_i64 + i * 86_400_000, "open": close, "high": close + 1.0, "low": close - 1.0, "close": close, "volume": 1_000.0 })
        })
        .collect();
    let payload_file = dir.with_extension("candles.json");
    std::fs::write(&payload_file, json!({ "dataset": { "exchange": "binance", "symbol": "BTCUSDT", "interval": "1d", "source": "smoke" }, "candles": candles }).to_string()).unwrap();
    let (code, imported, _) = run(&[
        "call",
        "dataset.import",
        "--payload-file",
        payload_file.to_str().unwrap(),
    ]);
    std::fs::remove_file(&payload_file).unwrap();
    assert_eq!(code, Some(0), "{imported}");
    let dataset_id = imported["result"]["datasetId"].as_i64().unwrap();

    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/rs-core/runner-config-v1.json")).unwrap();
    let mut strategy = fixture["enumerationCases"][0]["input"]["bases"][0]["strategy"].clone();
    for (key, value) in [
        ("fastMA", 1),
        ("slowMA", 3),
        ("emaPeriod", 2),
        ("rsiPeriod", 2),
        ("macdFast", 1),
        ("macdSlow", 2),
        ("macdSignal", 1),
        ("bbPeriod", 2),
    ] {
        strategy[key] = json!(value);
    }
    let (code, saved, _) = run(&[
        "call",
        "strategy.save",
        "--payload",
        &json!({ "name": "smoke", "strategy": strategy }).to_string(),
    ]);
    assert_eq!(code, Some(0), "{saved}");
    let strategy_id = saved["result"]["strategyId"].as_i64().unwrap();
    (dataset_id, strategy_id)
}

/// P14: while the service holds the workspace open, a copy of the database file
/// alone is empty, and a backup is complete.
#[test]
fn a_running_workspace_is_backed_up_and_the_backup_is_checked() {
    let workspace = Workspace(fresh_dir("backup"));
    let dir = workspace.0.clone();
    let outside = Workspace(fresh_dir("backup-out"));
    std::fs::create_dir_all(&outside.0).unwrap();
    let child = service(&["run"], &dir).spawn().unwrap();
    let mut spawned = Spawned { child };
    let (_, token) = wait_for_manifest(&dir);
    let database = std::fs::read(dir.join("alphafactorforge.sqlite3")).unwrap();
    assert!(!database.windows(8).any(|part| part == b"datasets"));

    let out = outside.0.join("first");
    let backup = || {
        service(&["backup", "--out", out.to_str().unwrap()], &dir)
            .output()
            .unwrap()
    };
    let verify = || {
        Command::new(SERVICE)
            .args(["verify-backup", "--from", out.to_str().unwrap()])
            .output()
            .unwrap()
    };
    let made = backup();
    let printed = String::from_utf8_lossy(&made.stdout);
    assert_eq!(made.status.code(), Some(0), "{made:?}");
    assert!(printed.contains("trial ledger: included"), "{printed}");
    assert!(!printed.contains("left out"), "{printed}");
    let snapshot = std::fs::read(out.join("workspace.sqlite3")).unwrap();
    assert!(snapshot.windows(8).any(|part| part == b"datasets"));
    assert!(!out.join("control-token").exists());
    assert!(!snapshot.windows(64).any(|part| part == token.as_bytes()));
    assert_eq!(verify().status.code(), Some(0));

    // The service noticed nothing, and the same name is not used twice.
    let stop = service(&["stop"], &dir).output().unwrap();
    assert_eq!(stop.status.code(), Some(0));
    assert_eq!(spawned.child.wait().unwrap().code(), Some(0));
    let again = backup();
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));

    std::fs::remove_file(out.join("trial-ledger.jsonl")).unwrap();
    let broken = verify();
    assert_eq!(broken.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("trial-ledger.jsonl is missing"));
    for args in [&["backup"][..], &["verify-backup", "--to", "x"]] {
        let usage = Command::new(SERVICE).args(args).output().unwrap();
        assert_eq!(usage.status.code(), Some(64), "{args:?}");
    }
}

/// P14: without the trial ledger a workspace cannot be opened, whether the ledger
/// was deleted or only the workspace was carried to another computer. A backup
/// brings both back, and the count of trials goes on.
#[test]
fn a_lost_ledger_and_another_computer_are_no_dead_end_with_a_backup() {
    let first = Workspace(fresh_dir("restore-first"));
    let second = Workspace(fresh_dir("restore-second"));
    let outside = Workspace(fresh_dir("restore-out"));
    std::fs::create_dir_all(&outside.0).unwrap();
    let backup = outside.0.join("backup");
    let backup = backup.to_str().unwrap();
    let (dataset_id, strategy_id) = dataset_and_strategy(&first.0);
    let payload = json!({ "strategyId": strategy_id, "datasetId": dataset_id }).to_string();
    let evaluate = |dir: &Path| {
        let args = ["call", "evaluation.run", "--payload", &payload];
        let (code, document, stderr) = run_json(&args, dir);
        assert_eq!(code, Some(0), "{document}\n{stderr}");
        document["result"]["trials"]["datasetTrialCount"].clone()
    };
    assert_eq!(evaluate(&first.0), 1);
    let made = service(&["backup", "--out", backup], &first.0).output();
    assert_eq!(made.unwrap().status.code(), Some(0));

    std::fs::remove_dir_all(first.0.with_extension("registry")).unwrap();
    let (code, lost, _) = run_json(&["call", "dataset.list"], &first.0);
    let message = lost["error"]["message"].as_str().unwrap();
    assert_eq!(code, Some(1), "{lost}");
    assert!(
        message.contains("registry_missing") && message.contains("restore"),
        "{message}"
    );

    let restore = |dir: &Path| {
        service(&["restore", "--from", backup], dir)
            .output()
            .unwrap()
    };
    let restored = restore(&second.0);
    let printed = String::from_utf8_lossy(&restored.stdout);
    assert_eq!(restored.status.code(), Some(0), "{restored:?}");
    assert!(
        printed.contains("trials added to the ledger of this computer: 1"),
        "{printed}"
    );
    let (code, listed, _) = run_json(&["call", "dataset.list"], &second.0);
    assert_eq!(code, Some(0), "{listed}");
    assert_eq!(listed["result"]["datasets"].as_array().unwrap().len(), 1);
    assert_eq!(evaluate(&second.0), 2);
    let again = restore(&second.0);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("is not empty"));
}

/// AGENT-API-7: the real binary serves the catalog as MCP tools over stdio:
/// one JSON-RPC message per line on stdout (nothing else), each tool call
/// owns the workspace only for that call, and EOF on stdin ends the server.
#[test]
fn the_mcp_server_answers_json_rpc_over_stdio_and_exits_on_eof() {
    let workspace = Workspace(fresh_dir("agent-mcp"));
    let dir = workspace.0.clone();
    let mut child = Command::new(SERVICE)
        .env(
            "AFF_TEST_TRIAL_REGISTRY_DIR",
            dir.with_extension("registry"),
        )
        .args(["mcp", "--data-dir"])
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn the mcp server");
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"system_info","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"report_build","arguments":{"attemptId":1,"segment":"test"}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"nope"}"#,
    ];
    {
        let mut stdin = child.stdin.take().unwrap();
        for request in requests {
            writeln!(stdin, "{request}").unwrap();
        }
    } // EOF
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let responses: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("stdout line is not JSON-RPC ({e}): {line}"))
        })
        .collect();
    let ids: Vec<i64> = responses
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(
        ids,
        [1, 2, 3, 4, 5],
        "one response per request, none for the notification"
    );
    assert_eq!(
        responses[0]["result"]["serverInfo"]["name"],
        "alpha-factor-forge"
    );
    let tools = responses[1]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "evaluation_run"));
    assert!(tools
        .iter()
        .all(|t| !t["name"].as_str().unwrap().contains('.')));
    assert_eq!(responses[2]["result"]["isError"], false, "{}", responses[2]);
    assert_eq!(
        responses[2]["result"]["structuredContent"]["result"]["holderKind"],
        "service"
    );
    assert_eq!(responses[3]["result"]["isError"], true, "{}", responses[3]);
    assert_eq!(
        responses[3]["result"]["structuredContent"]["error"]["code"],
        "Validation"
    );
    assert_eq!(responses[4]["error"]["code"], -32601);
    // Each call released the workspace: another owner can take it now.
    let released = service(&["call", "ownership.read"], &dir).output().unwrap();
    assert_eq!(released.status.code(), Some(0));
}

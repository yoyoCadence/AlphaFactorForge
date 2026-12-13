//! P13c-4b-2c-5b design-2a producer controls for the coupled original
//! market+trial corpus (`docs/plans/research-original-coupled-trial-corpus-v2.md`
//! §4). Each case runs the unchanged original producers in a migrated,
//! file-backed, owned workspace with its sibling registry: the market rows come
//! from the original market producers, the workspace and registry rows from the
//! original campaign start, and the refusal registries from the original
//! `register_batch`, export and import. The only non-producer steps are the
//! declared tampers a recipe names (an admission or attempt link, one unrelated
//! batch); each one drops and restores exactly the append-only trigger it needs.
//!
//! Expected rows are the corpus rows with the actual workspace and registry IDs
//! substituted and every payload, event ID, member list, batch ID and chain
//! value recomputed here with the frozen framing, never with the producers'
//! own helpers. No candidate executes: the executor refuses every candidate, so
//! no protected worker, benchmark attestation or Test-seed activity runs.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::db::{self, ownership};
use crate::market::{
    provenance, registry,
    snapshot::{self as snapshots, SnapshotOutcome, SnapshotRequest},
};
use crate::research::trial_ledger::projection_controls::{self as controls, Harness};
use crate::research::trial_ledger::{TrialBatchInput, TrialEventInput, TrialKind, TrialOrigin};
use crate::runtime::lease::{self, OsLock};

const CORPUS: &str =
    include_str!("../../../fixtures/research/original-coupled-trial-corpus-v2.json");
const MARKET: &str = include_str!("../../../fixtures/research/original-market-consumer-v2.json");
const SOURCE: &str =
    include_str!("../../../fixtures/research/original-market-source-projections-v1.json");
const REGISTRY: &str =
    include_str!("../../../fixtures/research/original-market-registry-projections-v1.json");
const PROJECTIONS: &str =
    include_str!("../../../fixtures/research/original-trial-projections-v1.json");
const TIMEOUT: Duration = Duration::from_secs(60);

fn data(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn lf_sha(text: &str) -> String {
    sha256_hex(text.replace("\r\n", "\n").as_bytes())
}

fn corpus() -> Value {
    assert_eq!(
        lf_sha(CORPUS),
        "7ebdbb7f68d7c0a6c5a3c72cf766b65f3fce81aa6ce6f4689715a78f41aa0456"
    );
    let v = data(CORPUS);
    assert_eq!(v["version"], "original-coupled-trial-corpus-v2");
    assert_eq!(v["cases"].as_array().unwrap().len(), 4);
    assert_eq!(v["startRefusals"].as_array().unwrap().len(), 1);
    assert_eq!(v["coherentRefusals"].as_array().unwrap().len(), 12);
    v
}

fn named<'a>(values: &'a Value, id: &str) -> &'a Value {
    values
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("{id}"))
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

// ------------------------------------------------------------ framing

fn genesis(registry_id: &str) -> String {
    sha256_hex(format!("trial-ledger-v1:genesis:{registry_id}").as_bytes())
}

fn event_id(payload_json: &str) -> String {
    format!("trial-event-v1:{}", sha256_hex(payload_json.as_bytes()))
}

fn batch_id(family_id: &Value, members: &Value) -> String {
    let raw = serde_json::to_string(
        &json!({"version":"trial-batch-v1", "familyId":family_id, "members":members}),
    )
    .unwrap();
    format!("trial-batch-v1:{}", sha256_hex(raw.as_bytes()))
}

fn real_bits(value: f64) -> Value {
    json!({ "realBits": format!("{:016x}", value.to_bits()) })
}

// ------------------------------------------------------------ substitution

/// The actual dynamic originals a case instantiates.
struct Ids {
    workspace: String,
    local: String,
    source: Option<String>,
    /// The third registry a divergence recipe imports from.
    third: Option<String>,
}

/// Substitute the actual IDs into one corpus workspace/registry pair and
/// recompute every derived value with the frozen framing. `foreign` carries
/// batch IDs that other cases' substitutions produced (the wrong-batch case
/// names the ETF case's batch).
fn instantiate(
    example: &Value,
    workspace: &Value,
    registry: &Value,
    ids: &Ids,
    foreign: &BTreeMap<String, String>,
) -> (Value, Value, BTreeMap<String, String>) {
    let example_workspace = text(&example["workspaceId"]);
    let prefix = format!("{example_workspace}:");
    let actual_prefix = format!("{}:", ids.workspace);
    let key = |k: &str| match k.strip_prefix(&prefix) {
        Some(rest) => format!("{actual_prefix}{rest}"),
        None => k.to_owned(),
    };
    let origin = |id: &str| {
        if id == example["localRegistryId"] {
            ids.local.clone()
        } else if id == example["sourceRegistryId"] {
            ids.source
                .clone()
                .expect("a source registry for this recipe")
        } else if id == example["otherRegistryId"] {
            ids.third.clone().expect("a third registry for this recipe")
        } else {
            panic!("unknown example registry {id}")
        }
    };
    let mut events_map = BTreeMap::new();
    let mut events = registry["events"].as_array().unwrap().clone();
    for row in &mut events {
        let mut payload: Value = data(text(&row["payload_json"]));
        if payload["workspaceId"] == example_workspace {
            payload["workspaceId"] = json!(ids.workspace);
        }
        payload["idempotencyKey"] = json!(key(text(&payload["idempotencyKey"])));
        let raw = serde_json::to_string(&payload).unwrap();
        let id = event_id(&raw);
        events_map.insert(text(&row["event_id"]).to_owned(), id.clone());
        row["payload_json"] = json!(raw);
        row["event_id"] = json!(id);
        row["idempotency_key"] = payload["idempotencyKey"].clone();
        row["origin_registry_id"] = json!(origin(text(&row["origin_registry_id"])));
    }
    let mut batches_map = BTreeMap::new();
    let mut batches = registry["batches"].as_array().unwrap().clone();
    for row in &mut batches {
        let old: Value = data(text(&row["members_json"]));
        assert_eq!(
            batch_id(&row["family_id"], &old),
            row["batch_id"],
            "corpus batch framing"
        );
        let members: Value = old
            .as_array()
            .unwrap()
            .iter()
            .map(|m| json!([key(text(&m[0])), events_map[text(&m[1])]]))
            .collect();
        let id = batch_id(&row["family_id"], &members);
        batches_map.insert(text(&row["batch_id"]).to_owned(), id.clone());
        row["batch_id"] = json!(id);
        row["members_json"] = json!(serde_json::to_string(&members).unwrap());
        row["origin_registry_id"] = json!(origin(text(&row["origin_registry_id"])));
    }
    let mut chain = genesis(&ids.local);
    for row in &mut events {
        row["batch_id"] = json!(batches_map[text(&row["batch_id"])]);
        chain = sha256_hex(format!("{chain}{}", text(&row["event_id"])).as_bytes());
        row["chain"] = json!(chain);
    }
    let mut receipts = registry["receipts"].as_array().unwrap().clone();
    for row in &mut receipts {
        row["batch_id"] = json!(batches_map[text(&row["batch_id"])]);
        row["receipt_registry_id"] = json!(origin(text(&row["receipt_registry_id"])));
    }
    let mut registry_conflicts = registry["registryConflicts"].as_array().unwrap().clone();
    for row in &mut registry_conflicts {
        row["origin_registry_id"] = json!(origin(text(&row["origin_registry_id"])));
    }
    let expected_registry = json!({
        "localRegistryId": ids.local,
        "families": registry["families"],
        "batches": batches,
        "events": events,
        "receipts": receipts,
        "familyConflicts": registry["familyConflicts"],
        "registryConflicts": registry_conflicts,
    });
    let mut ws = workspace.clone();
    assert_eq!(ws["workspaceId"], example_workspace);
    ws["workspaceId"] = json!(ids.workspace);
    let admitted = text(&ws["admission"]["batch_id"]).to_owned();
    ws["admission"]["batch_id"] = json!(batches_map
        .get(&admitted)
        .or_else(|| foreign.get(&admitted))
        .unwrap_or_else(|| panic!("unmapped admission batch {admitted}")));
    for attempt in ws["attempts"].as_array_mut().unwrap() {
        let old = text(&attempt["trial_event_id"]).to_owned();
        attempt["trial_event_id"] = json!(events_map
            .get(&old)
            .or_else(|| foreign.get(&old))
            .unwrap_or_else(|| panic!("unmapped attempt event {old}")));
    }
    // Every example event and batch ID with its actual instantiation.
    let mut ids_map = events_map;
    ids_map.extend(batches_map);
    (ws, expected_registry, ids_map)
}

// ------------------------------------------------------------ actual rows

fn registry_rows(ledger: &TrialLedger) -> Value {
    let conn = rusqlite::Connection::open(ledger.path()).unwrap();
    let query = |sql: &str, f: &dyn Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Value>| {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt
            .query_map([], |r| f(r))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        Value::Array(rows)
    };
    let s = |r: &rusqlite::Row<'_>, i: usize| -> rusqlite::Result<Value> {
        Ok(match r.get::<_, Option<String>>(i)? {
            Some(v) => json!(v),
            None => Value::Null,
        })
    };
    json!({
        "localRegistryId": ledger.registry_id(),
        "families": query("SELECT family_id,family_key,protocol_json FROM trial_families ORDER BY rowid",
            &|r| Ok(json!({"family_id":s(r,0)?,"family_key":s(r,1)?,"protocol_json":s(r,2)?}))),
        "batches": query("SELECT batch_id,family_id,members_json,origin_registry_id FROM trial_batches ORDER BY rowid",
            &|r| Ok(json!({"batch_id":s(r,0)?,"family_id":s(r,1)?,"members_json":s(r,2)?,"origin_registry_id":s(r,3)?}))),
        "events": query("SELECT event_id,family_id,idempotency_key,kind,effective,payload_json,origin_registry_id,seq,batch_id,chain FROM trial_events ORDER BY seq",
            &|r| Ok(json!({"event_id":s(r,0)?,"family_id":s(r,1)?,"idempotency_key":s(r,2)?,"kind":s(r,3)?,
                "effective":r.get::<_,i64>(4)?,"payload_json":s(r,5)?,"origin_registry_id":s(r,6)?,
                "seq":r.get::<_,i64>(7)?,"batch_id":s(r,8)?,"chain":s(r,9)?}))),
        "receipts": query("SELECT batch_id,receipt_registry_id FROM batch_receipts ORDER BY rowid",
            &|r| Ok(json!({"batch_id":s(r,0)?,"receipt_registry_id":s(r,1)?}))),
        "familyConflicts": query("SELECT family_id,kind,detail_json FROM family_conflicts ORDER BY conflict_id",
            &|r| Ok(json!({"family_id":s(r,0)?,"kind":s(r,1)?,"detail_json":s(r,2)?}))),
        "registryConflicts": query("SELECT origin_registry_id,detail_json FROM registry_conflicts ORDER BY conflict_id",
            &|r| Ok(json!({"origin_registry_id":s(r,0)?,"detail_json":s(r,1)?}))),
    })
}

/// Conflict details beyond the recipe are dynamic originals (corpus §5): only
/// that they are canonical JSON documents is fixed.
fn without_dynamic_detail(mut rows: Value, expected: &Value) -> Value {
    for (i, row) in rows["familyConflicts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let detail = text(&row["detail_json"]);
        assert!(serde_json::from_str::<Value>(detail).is_ok(), "{detail}");
        if expected["familyConflicts"][i]["detail_json"] == "dynamic original detail" {
            row["detail_json"] = json!("dynamic original detail");
        }
    }
    rows
}

// ------------------------------------------------------------ workspace

struct NullSink;

impl DiscoveryEventSink for NullSink {
    fn emit(&self, _event: &DiscoveryEvent) -> Result<(), String> {
        Ok(())
    }
}

/// The controls execute no candidate (corpus §6).
struct NoCandidate;

impl CandidateExecutor for NoCandidate {
    fn execute(&self, _work: &CandidateWork) -> Result<CandidateExecutionOutput, String> {
        Err("coupled corpus controls execute no candidate".into())
    }
}

struct Coupled {
    root: PathBuf,
    registry_dir: PathBuf,
    db: Option<SharedDb>,
    ledger: Option<Arc<TrialLedger>>,
    runner: Option<DiscoveryRunner>,
    lease: Option<OsLock>,
    workspace_id: String,
}

impl Drop for Coupled {
    fn drop(&mut self) {
        drop(self.runner.take());
        drop(self.ledger.take());
        drop(self.db.take());
        drop(self.lease.take());
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::remove_dir_all(&self.registry_dir);
    }
}

use std::fs;

impl Coupled {
    /// The original market (corpus §1) in a fresh migrated owned workspace,
    /// then the original registry adoption.
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "aff-coupled-corpus-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        let lease = lease::try_lock_workspace(&root).unwrap();
        let mut conn = db::open_at(&root.join(db::DB_FILE_NAME)).unwrap();
        let epoch = ownership::acquire(
            &mut conn,
            ownership::HolderKind::DesktopEmbedded,
            std::process::id(),
        )
        .unwrap()
        .epoch;
        let workspace_id = crate::db::runtime_ledger::workspace_id(&conn).unwrap();
        assert_eq!(workspace_id.len(), 32);
        assert!(workspace_id.chars().all(|c| c.is_ascii_hexdigit()));
        let store = ArtifactStore::in_data_dir(&root);
        original_market(&mut conn, &store);
        market_extension(&mut conn, &corpus());
        let registry_dir = trial_ledger_workspace::registry_dir(&root).unwrap();
        let bound =
            trial_ledger_workspace::adopt(&mut conn, &root, &workspace_id, Some(epoch)).unwrap();
        let runner = DiscoveryRunner {
            executor: Arc::new(NoCandidate),
            ..DiscoveryRunner::with_epoch(epoch)
        }
        .with_artifact_store(store)
        .with_trial_ledger(bound.ledger.clone(), &workspace_id);
        Self {
            root,
            registry_dir,
            db: Some(Arc::new(Mutex::new(conn))),
            ledger: Some(bound.ledger),
            runner: Some(runner),
            lease: Some(lease),
            workspace_id,
        }
    }

    fn db(&self) -> &SharedDb {
        self.db.as_ref().unwrap()
    }

    fn ledger(&self) -> &TrialLedger {
        self.ledger.as_ref().unwrap()
    }

    fn runner(&self) -> &DiscoveryRunner {
        self.runner.as_ref().unwrap()
    }

    /// The original campaign start (`start_campaign_for_request`) for one
    /// positive corpus case. Returns the run ID once its coordinator exited.
    fn start(&self, case: &Value) -> i64 {
        let declaration: Value = data(text(&case["campaignDocumentJson"]));
        assert_eq!(
            freeze_campaign(&declaration).unwrap().campaign_id(),
            case["campaignId"]
        );
        let config: Value = data(text(&case["configJson"]));
        assert_eq!(
            sha256_hex(text(&case["configJson"]).as_bytes()),
            case["configHash"]
        );
        let run_id = self
            .runner()
            .start_campaign_for_request(
                self.db().clone(),
                Arc::new(NullSink),
                config,
                &CampaignStart {
                    declaration,
                    instrument_id: text(&case["market"]["instrumentId"]).into(),
                },
                Some(text(&case["requestId"])),
            )
            .unwrap_or_else(|e| panic!("{}: original campaign start refused: {e}", case["id"]));
        let deadline = Instant::now() + TIMEOUT;
        while self.runner().control(run_id).unwrap().is_some() {
            assert!(
                Instant::now() < deadline,
                "coordinator {run_id} kept running"
            );
            thread::sleep(Duration::from_millis(5));
        }
        run_id
    }

    fn workspace_rows(&self) -> Value {
        let conn = self.db().lock().unwrap();
        let (run, campaign, instrument, batch, status, fee, slip): (
            i64,
            String,
            String,
            String,
            String,
            f64,
            f64,
        ) = conn
            .query_row(
                "SELECT discovery_run_id,campaign_id,instrument_id,batch_id,status,fee_pct,slip_pct FROM campaign_run_admissions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .unwrap();
        // The admission status and report are dynamic originals the corpus
        // does not author; only the row and its link fields are compared.
        assert!(
            ["ELIGIBLE", "NOT_ELIGIBLE"].contains(&status.as_str()),
            "{status}"
        );
        let mut stmt = conn
            .prepare("SELECT attempt_key,discovery_run_id,candidate_index,trial_event_id FROM research_attempts ORDER BY candidate_index")
            .unwrap();
        let attempts = stmt
            .query_map([], |r| {
                Ok(json!({"attempt_key":r.get::<_,String>(0)?,"discovery_run_id":r.get::<_,i64>(1)?,
                    "candidate_index":r.get::<_,i64>(2)?,"trial_event_id":r.get::<_,String>(3)?}))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        json!({
            "workspaceId": crate::db::runtime_ledger::workspace_id(&conn).unwrap(),
            "admission": {"discovery_run_id":run, "campaign_id":campaign, "instrument_id":instrument,
                "batch_id":batch, "fee_pct":real_bits(fee), "slip_pct":real_bits(slip)},
            "attempts": attempts,
        })
    }

    /// A declared raw-SQL tamper of the workspace graph (never a producer).
    fn tamper_workspace(&self, triggers: &[&str], sql: &str) {
        tamper(&self.db().lock().unwrap(), triggers, sql);
    }

    fn batch_input(&self, edit: impl Fn(&mut Value)) -> TrialBatchInput {
        batch_input_from(self.ledger(), edit)
    }
}

/// Drop exactly the named append-only triggers, run the declared tamper and
/// restore the same trigger SQL in one transaction; the schema is unchanged.
fn tamper(conn: &rusqlite::Connection, triggers: &[&str], sql: &str) {
    let schema = dump(conn, "sqlite_master");
    let mut restore = String::new();
    let mut drop_sql = String::new();
    for name in triggers {
        let create: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?",
                [name],
                |r| r.get(0),
            )
            .unwrap();
        drop_sql.push_str(&format!("DROP TRIGGER {name};"));
        restore.push_str(&create);
        restore.push(';');
    }
    conn.execute_batch(&format!(
        "BEGIN IMMEDIATE; PRAGMA defer_foreign_keys=ON; {drop_sql} {sql} {restore} COMMIT;"
    ))
    .unwrap();
    assert_eq!(
        dump(conn, "sqlite_master"),
        schema,
        "a tamper restores the schema"
    );
}

/// Every row of one table, as sorted debug text (an independent read).
fn dump(conn: &rusqlite::Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM \"{}\"", table.replace('"', "\"\"")))
        .unwrap();
    let n = stmt.column_count();
    let mut rows = stmt
        .query_map([], |r| {
            (0..n)
                .map(|i| Ok(format!("{:?}", r.get_ref(i)?)))
                .collect::<rusqlite::Result<Vec<_>>>()
                .map(|cells| cells.join("|"))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    rows.sort();
    rows
}

fn tables(conn: &rusqlite::Connection) -> BTreeMap<String, Vec<String>> {
    let names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    names
        .into_iter()
        .map(|n| {
            let rows = dump(conn, &n);
            (n, rows)
        })
        .collect()
}

/// The registered target batch as an original `register_batch` input, read
/// back from its stored payloads (seq order), with one declared edit.
fn batch_input_from(ledger: &TrialLedger, edit: impl Fn(&mut Value)) -> TrialBatchInput {
    let rows = registry_rows(ledger);
    let mut payloads: Vec<Value> = rows["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| data(text(&e["payload_json"])))
        .collect();
    let workspace = text(&payloads[0]["workspaceId"]).to_owned();
    let protocol: Value = data(text(&rows["families"][0]["protocol_json"]));
    for p in &mut payloads {
        edit(p);
    }
    let workspace_id = payloads
        .first()
        .map(|p| text(&p["workspaceId"]).to_owned())
        .unwrap_or(workspace);
    let opt = |v: &Value| v.as_str().map(str::to_owned);
    TrialBatchInput {
        workspace_id,
        instrument_id: Some(
            text(&data(text(&rows["families"][0]["family_key"]))["instrumentId"]).into(),
        ),
        tests_per_trial: protocol["testsPerTrial"].as_u64().unwrap(),
        events: payloads
            .iter()
            .map(|p| TrialEventInput {
                kind: match text(&p["kind"]) {
                    "variant" => TrialKind::Variant,
                    "diagnostic" => TrialKind::Diagnostic,
                    other => panic!("recipe kind {other}"),
                },
                origin: TrialOrigin::Request {
                    request_id: text(&p["requestId"]).into(),
                    candidate_index: p["candidateIndex"].as_u64().unwrap(),
                },
                hypothesis_hash: opt(&p["hypothesisHash"]),
                strategy_hash: opt(&p["strategyHash"]),
                dataset_hash: opt(&p["datasetHash"]),
                snapshot_id: opt(&p["snapshotId"]),
                split_hash: opt(&p["splitHash"]),
                seeds_hash: opt(&p["seedsHash"]),
                engine_fingerprint_hash: opt(&p["engineFingerprintHash"]),
                benchmark_id: opt(&p["benchmarkId"]),
                benchmark_params_hash: opt(&p["benchmarkParamsHash"]),
                reproduction_of: opt(&p["reproductionOf"]),
                benchmark_evidence: None,
            })
            .collect(),
    }
}

/// The original market producers in the market consumer v2 order: calendars,
/// instruments, datasets, provenance, then every snapshot with the later
/// instrument revisions registered where that corpus registers them.
fn original_market(conn: &mut rusqlite::Connection, store: &ArtifactStore) {
    let registry_data = data(REGISTRY);
    let source = data(SOURCE);
    for (row, id) in [(1, "calendar-0"), (2, "calendar-1")] {
        let c = named(&registry_data["calendars"], id);
        let spec = serde_json::from_str(text(&c["inputJson"])).unwrap();
        assert_eq!(
            registry::register_calendar(conn, &spec).unwrap(),
            (row, true)
        );
    }
    let instrument = |conn: &rusqlite::Connection, id: &str, row: i64| {
        let c = named(&registry_data["instruments"], id);
        let spec = serde_json::from_str(text(&c["inputJson"])).unwrap();
        assert_eq!(
            registry::register_instrument(conn, &spec).unwrap(),
            (row, true)
        );
    };
    instrument(conn, "instrument-0", 1);
    for c in source["datasets"].as_array().unwrap() {
        let m = &c["metadata"];
        let dataset = repositories::Dataset {
            id: None,
            exchange: text(&m["exchange"]).into(),
            symbol: text(&m["symbol"]).into(),
            interval: text(&m["interval"]).into(),
            start_time: m["startTime"].as_i64().unwrap(),
            end_time: m["endTime"].as_i64().unwrap(),
            candle_count: m["candleCount"].as_i64().unwrap(),
            source: text(&m["source"]).into(),
            dataset_hash: text(&m["datasetHash"]).into(),
        };
        let candles =
            serde_json::from_value::<Vec<repositories::Candle>>(c["candles"].clone()).unwrap();
        assert_eq!(
            json!(repositories::import_dataset_with_candles(conn, &dataset, &candles).unwrap()),
            c["rowId"]
        );
    }
    for step in source["provenanceSequence"].as_array().unwrap() {
        let c = named(&source["provenance"], text(&step["input"]));
        let input = serde_json::from_str(text(&c["inputJson"])).unwrap();
        let raw = hex::decode(text(&c["rawHex"])).unwrap();
        assert_eq!(
            provenance::record_raw(conn, store, &input, &raw).unwrap(),
            (
                step["expectedRow"].as_i64().unwrap(),
                step["created"].as_bool().unwrap()
            )
        );
    }
    for (i, c) in source["snapshots"].as_array().unwrap().iter().enumerate() {
        if i == 2 {
            instrument(conn, "instrument-1", 2);
        }
        if i == 6 {
            instrument(conn, "instrument-2", 3);
        }
        let request: SnapshotRequest = serde_json::from_str(text(&c["requestJson"])).unwrap();
        let built = match snapshots::build_snapshot(conn, &request).unwrap() {
            SnapshotOutcome::Created(s) if c["expected"]["outcome"] == "created" => s,
            SnapshotOutcome::Existing(s) if c["expected"]["outcome"] == "existing" => s,
            other => panic!("{}: {other:?}", c["id"]),
        };
        assert_eq!(built.snapshot_id, c["expected"]["snapshotId"]);
    }
}

/// The corpus market extension, appended after the frozen market setup:
/// the original dataset import and snapshot build for each longer dataset.
fn market_extension(conn: &mut rusqlite::Connection, corpus: &Value) {
    let extension = &corpus["marketExtension"];
    let i = &extension["instrument"];
    let spec = serde_json::from_str(text(&i["inputJson"])).unwrap();
    assert_eq!(
        json!(registry::register_instrument(conn, &spec).unwrap()),
        json!([i["expectedRow"], i["created"]])
    );
    for c in extension["datasets"].as_array().unwrap() {
        let m = &c["metadata"];
        let dataset = repositories::Dataset {
            id: None,
            exchange: text(&m["exchange"]).into(),
            symbol: text(&m["symbol"]).into(),
            interval: text(&m["interval"]).into(),
            start_time: m["startTime"].as_i64().unwrap(),
            end_time: m["endTime"].as_i64().unwrap(),
            candle_count: m["candleCount"].as_i64().unwrap(),
            source: text(&m["source"]).into(),
            dataset_hash: text(&m["datasetHash"]).into(),
        };
        let t = &c["candleTemplate"];
        let candles: Vec<repositories::Candle> = c["timestamps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ts| repositories::Candle {
                timestamp: ts.as_i64().unwrap(),
                open: t["open"].as_f64().unwrap(),
                high: t["high"].as_f64().unwrap(),
                low: t["low"].as_f64().unwrap(),
                close: t["close"].as_f64().unwrap(),
                volume: t["volume"].as_f64().unwrap(),
            })
            .collect();
        assert_eq!(
            json!(repositories::import_dataset_with_candles(conn, &dataset, &candles).unwrap()),
            c["rowId"]
        );
    }
    for c in extension["snapshots"].as_array().unwrap() {
        let request: SnapshotRequest = serde_json::from_str(text(&c["requestJson"])).unwrap();
        let built = match snapshots::build_snapshot(conn, &request).unwrap() {
            SnapshotOutcome::Created(s) => s,
            other => panic!("{}: {other:?}", c["id"]),
        };
        let e = &c["expected"];
        assert_eq!(json!(built.id), e["rowId"], "{}", c["id"]);
        assert_eq!(built.snapshot_id, e["snapshotId"], "{}", c["id"]);
        assert_eq!(json!(built.status), e["status"], "{}", c["id"]);
        assert_eq!(built.coverage, e["coverage"], "{}", c["id"]);
    }
}

// ------------------------------------------------------------ recipes

struct Produced {
    coupled: Coupled,
    /// The registry the corpus case describes: the workspace's own, or a
    /// fresh receiver/rebuild registry.
    other: Vec<Harness>,
    captured: Captured,
    source: Option<String>,
    third: Option<String>,
}

enum Captured {
    Own,
    Other(usize),
}

impl Produced {
    fn registry(&self) -> &TrialLedger {
        match self.captured {
            Captured::Own => self.coupled.ledger(),
            Captured::Other(i) => self.other[i].ledger(),
        }
    }
}

fn register(ledger: &TrialLedger, input: &TrialBatchInput) {
    let saved = input.clone();
    ledger
        .register_batch(input)
        .unwrap_or_else(|e| panic!("original register_batch refused the recipe: {e}"));
    assert_eq!(input, &saved);
}

fn positive(corpus: &Value, id: &str) -> Coupled {
    let case = named(&corpus["cases"], id);
    let f = Coupled::new();
    let before = tables(&f.db().lock().unwrap());
    let registry_before = registry_rows(f.ledger());
    let run = f.start(case);
    assert_eq!(run, 1);
    let after = tables(&f.db().lock().unwrap());
    assert_prior_rows_kept(&before, &after);
    for (name, rows) in registry_before.as_object().unwrap() {
        if let Some(rows) = rows.as_array() {
            for row in rows {
                assert!(
                    registry_rows(f.ledger())[name]
                        .as_array()
                        .unwrap()
                        .contains(row),
                    "registry {name} lost {row}"
                );
            }
        }
    }
    if case.get("unrelatedHistory").is_some() {
        let projections = data(PROJECTIONS);
        let unrelated = &named(&projections["batchControls"], "diagnostic-kind")["batchInput"];
        register(f.ledger(), &controls::input(unrelated));
    }
    f
}

/// The market, ownership and settings tables the setup wrote.
const PRIOR_TABLES: &[&str] = &[
    "app_settings",
    "candles",
    "datasets",
    "market_calendars",
    "market_instruments",
    "market_provenance",
    "market_quality_events",
    "market_snapshot_sources",
    "market_snapshots",
    "research_artifacts",
    "workspace_ownership",
];

/// Every row that existed before the original start is still present
/// unchanged (the market, ownership and registry-binding rows).
fn assert_prior_rows_kept(
    before: &BTreeMap<String, Vec<String>>,
    after: &BTreeMap<String, Vec<String>>,
) {
    // The registry binding records the registry chain head, which the
    // original start's registration advances; the binding itself stays.
    let binding = format!(
        "{:?}|",
        rusqlite::types::ValueRef::Text(b"trial_ledger_binding")
    );
    for (table, rows) in before {
        // Runtime machinery (runtime_state, runtime_events, queue rows) is
        // the producer's own bookkeeping, not a row the corpus authored.
        if !PRIOR_TABLES.contains(&table.as_str()) {
            continue;
        }
        for row in rows {
            if table == "app_settings" && row.starts_with(&binding) {
                assert!(after[table].iter().any(|r| r.starts_with(&binding)));
                continue;
            }
            assert!(
                after[table].contains(row),
                "prior {table} row changed: {row}"
            );
        }
    }
}

fn rebuild(f: Coupled, edit: impl Fn(&mut Value)) -> Produced {
    let input = f.batch_input(edit);
    let r = Harness::new();
    register(r.ledger(), &input);
    Produced {
        coupled: f,
        other: vec![r],
        captured: Captured::Other(0),
        source: None,
        third: None,
    }
}

const ADMISSION_TRIGGER: &[&str] = &["campaign_run_admissions_no_update"];
const ATTEMPT_TRIGGER: &[&str] = &[
    "research_attempts_are_frozen",
    "research_attempt_trial_event_frozen",
];

fn set_admission(f: &Coupled, batch: &str) {
    f.tamper_workspace(
        ADMISSION_TRIGGER,
        &format!("UPDATE campaign_run_admissions SET batch_id='{batch}';"),
    );
}

fn relink(f: &Coupled, registry: &TrialLedger) {
    let rows = registry_rows(registry);
    let mut sql = String::new();
    for e in rows["events"].as_array().unwrap() {
        let p = data(text(&e["payload_json"]));
        sql.push_str(&format!(
            "UPDATE research_attempts SET trial_event_id='{}' WHERE candidate_index={};",
            text(&e["event_id"]),
            p["candidateIndex"]
        ));
    }
    f.tamper_workspace(ATTEMPT_TRIGGER, &sql);
    set_admission(f, text(&rows["batches"][0]["batch_id"]));
}

fn forge_receipt(bytes: &[u8]) -> Vec<u8> {
    let mut lines: Vec<Value> = std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|l| data(l))
        .collect();
    let mut header = lines.remove(0);
    let mut body = String::new();
    for mut row in lines {
        if row["type"] == "receipt" {
            row["familyEffectiveBefore"] = json!(99);
        }
        body.push_str(&serde_json::to_string(&row).unwrap());
        body.push('\n');
    }
    header["bodySha256"] = json!(sha256_hex(body.as_bytes()));
    format!("{}\n{body}", serde_json::to_string(&header).unwrap()).into_bytes()
}

fn forge_divergent(bytes: &[u8], first_registry_id: &str) -> Vec<u8> {
    let rows: Vec<Value> = std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|l| data(l))
        .collect();
    let mut header = rows[0].clone();
    header["registryId"] = json!(first_registry_id);
    let mut chain = genesis(first_registry_id);
    let mut body = String::new();
    for mut row in rows.into_iter().skip(1) {
        if row["type"] == "event" {
            chain = sha256_hex(format!("{chain}{}", text(&row["eventId"])).as_bytes());
            row["chain"] = json!(chain);
        }
        body.push_str(&serde_json::to_string(&row).unwrap());
        body.push('\n');
    }
    header["headChain"] = json!(chain);
    header["bodySha256"] = json!(sha256_hex(body.as_bytes()));
    format!("{}\n{body}", serde_json::to_string(&header).unwrap()).into_bytes()
}

fn own(f: Coupled) -> Produced {
    Produced {
        coupled: f,
        other: Vec::new(),
        captured: Captured::Own,
        source: None,
        third: None,
    }
}

/// Run one coherent refusal recipe through the original producers.
fn refusal(corpus: &Value, id: &str) -> Produced {
    let crypto = || positive(corpus, "crypto-v3-mixed");
    match id {
        "missing-member" => {
            let f = crypto();
            let input = f.batch_input(|_| {});
            let mut input = input;
            input.events.retain(|e| {
                !matches!(
                    e.origin,
                    TrialOrigin::Request {
                        candidate_index: 3,
                        ..
                    }
                )
            });
            let r = Harness::new();
            register(r.ledger(), &input);
            relink(&f, r.ledger());
            Produced {
                coupled: f,
                other: vec![r],
                captured: Captured::Other(0),
                source: None,
                third: None,
            }
        }
        "extra-batch-event" => {
            let f = crypto();
            let mut input = f.batch_input(|_| {});
            let mut more = input.events[0].clone();
            if let TrialOrigin::Request {
                candidate_index, ..
            } = &mut more.origin
            {
                *candidate_index = 4;
            }
            input.events.push(more);
            let r = Harness::new();
            register(r.ledger(), &input);
            relink(&f, r.ledger());
            Produced {
                coupled: f,
                other: vec![r],
                captured: Captured::Other(0),
                source: None,
                third: None,
            }
        }
        // The admission is pointed at the ETF batch by the caller, which
        // derives that batch ID under this recipe's own workspace ID.
        "wrong-batch-id" => own(crypto()),
        "unsupported-kind" => {
            let f = crypto();
            let p = rebuild(f, |p| p["kind"] = json!("diagnostic"));
            relink(&p.coupled, p.registry());
            p
        }
        "imported-origin" => {
            let f = crypto();
            let input = f.batch_input(|_| {});
            let s = Harness::new();
            register(s.ledger(), &input);
            let bytes = s.ledger().export_json_lines().unwrap();
            let r = Harness::new();
            let summary = r.ledger().import_json_lines(&bytes).unwrap();
            assert_eq!(
                (
                    summary.added_events,
                    summary.skipped_events,
                    summary.conflicts
                ),
                (4, 0, 0)
            );
            let source = s.ledger().registry_id().to_owned();
            Produced {
                coupled: f,
                other: vec![s, r],
                captured: Captured::Other(1),
                source: Some(source),
                third: None,
            }
        }
        "receipt-conflict" => {
            let f = crypto();
            let input = f.batch_input(|_| {});
            let s = Harness::new();
            register(s.ledger(), &input);
            let bytes = s.ledger().export_json_lines().unwrap();
            f.ledger().import_json_lines(&bytes).unwrap();
            let summary = f
                .ledger()
                .import_json_lines(&forge_receipt(&bytes))
                .unwrap();
            assert!(summary.conflicts >= 1);
            let source = s.ledger().registry_id().to_owned();
            Produced {
                coupled: f,
                other: vec![s],
                captured: Captured::Own,
                source: Some(source),
                third: None,
            }
        }
        "origin-divergence" => {
            let f = crypto();
            let input = f.batch_input(|_| {});
            let first = Harness::new();
            register(first.ledger(), &input);
            f.ledger()
                .import_json_lines(&first.ledger().export_json_lines().unwrap())
                .unwrap();
            let other = Harness::new();
            let divergent = f.batch_input(|p| {
                let request = format!("{}-divergent", text(&p["requestId"]));
                p["requestId"] = json!(request);
            });
            register(other.ledger(), &divergent);
            let forged = forge_divergent(
                &other.ledger().export_json_lines().unwrap(),
                first.ledger().registry_id(),
            );
            let summary = f.ledger().import_json_lines(&forged).unwrap();
            assert!(summary.conflicts >= 1);
            let source = first.ledger().registry_id().to_owned();
            let third = other.ledger().registry_id().to_owned();
            Produced {
                coupled: f,
                other: vec![first, other],
                captured: Captured::Own,
                source: Some(source),
                third: Some(third),
            }
        }
        "unrelated-history-hidden" => {
            let f = positive(corpus, "crypto-v3-with-unrelated-history");
            let rows = registry_rows(f.ledger());
            let target = text(&f.workspace_rows()["admission"]["batch_id"]).to_owned();
            let other = rows["batches"]
                .as_array()
                .unwrap()
                .iter()
                .find(|b| b["batch_id"] != target.as_str())
                .unwrap();
            let mut members: Value = data(text(&other["members_json"]));
            members[0][1] = members[1][1].clone();
            let new_id = batch_id(&other["family_id"], &members);
            let old_id = text(&other["batch_id"]);
            let conn = rusqlite::Connection::open(f.ledger().path()).unwrap();
            tamper(
                &conn,
                &[
                    "trial_batches_no_update",
                    "trial_events_no_update",
                    "batch_receipts_no_update",
                ],
                &format!(
                    "UPDATE trial_batches SET batch_id='{new_id}', members_json='{}' WHERE batch_id='{old_id}';
                     UPDATE trial_events SET batch_id='{new_id}' WHERE batch_id='{old_id}';
                     UPDATE batch_receipts SET batch_id='{new_id}' WHERE batch_id='{old_id}';",
                    serde_json::to_string(&members).unwrap()
                ),
            );
            own(f)
        }
        "tampered-request-id" => {
            let f = crypto();
            let p = rebuild(f, |p| p["requestId"] = json!("coupled-crypto-v3-other"));
            let batch = text(&registry_rows(p.registry())["batches"][0]["batch_id"]).to_owned();
            set_admission(&p.coupled, &batch);
            p
        }
        "swapped-attempt-links" => {
            let f = crypto();
            let links = f.workspace_rows()["attempts"].clone();
            let (a, b) = (
                text(&links[0]["trial_event_id"]).to_owned(),
                text(&links[1]["trial_event_id"]).to_owned(),
            );
            f.tamper_workspace(
                ATTEMPT_TRIGGER,
                &format!(
                    "UPDATE research_attempts SET trial_event_id='{b}' WHERE candidate_index=0;
                     UPDATE research_attempts SET trial_event_id='{a}' WHERE candidate_index=1;"
                ),
            );
            own(f)
        }
        "snapshot-divergence" => {
            let etf = named(&corpus["cases"], "etf-v3-declared");
            let snapshot = etf["market"]["snapshotId"].clone();
            let f = crypto();
            let p = rebuild(f, |p| p["snapshotId"] = snapshot.clone());
            relink(&p.coupled, p.registry());
            p
        }
        "foreign-workspace" => {
            let f = crypto();
            let p = rebuild(f, |p| {
                p["workspaceId"] = json!("fedcba9876543210fedcba9876543210")
            });
            relink(&p.coupled, p.registry());
            p
        }
        other => panic!("unknown refusal {other}"),
    }
}

// ------------------------------------------------------------ controls

fn compare(id: &str, expected_ws: &Value, expected_reg: &Value, p: &Produced) -> Vec<String> {
    let mut diffs = Vec::new();
    let ws = p.coupled.workspace_rows();
    if &ws != expected_ws {
        diffs.push(format!(
            "{id}: workspace\n  expected {expected_ws}\n  actual   {ws}"
        ));
    }
    let actual = without_dynamic_detail(registry_rows(p.registry()), expected_reg);
    for key in [
        "localRegistryId",
        "families",
        "batches",
        "events",
        "receipts",
        "familyConflicts",
        "registryConflicts",
    ] {
        if actual[key] != expected_reg[key] {
            diffs.push(format!(
                "{id}: registry {key}\n  expected {}\n  actual   {}",
                expected_reg[key], actual[key]
            ));
        }
    }
    diffs
}

#[test]
fn coupled_corpus_pins_its_frozen_packages() {
    let v = corpus();
    for (name, body) in [
        ("original-trial-projections-v1.json", PROJECTIONS),
        ("original-market-consumer-v2.json", MARKET),
        ("original-market-source-projections-v1.json", SOURCE),
        ("original-market-registry-projections-v1.json", REGISTRY),
    ] {
        let pin = v["sourceFixtures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["path"] == name)
            .unwrap();
        assert_eq!(lf_sha(body), pin["lfSha256"], "{name}");
    }
    let order: BTreeSet<&str> = v["linkCheckOrder"]
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect();
    let refused: BTreeSet<&str> = v["coherentRefusals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| text(&r["expected"]))
        .collect();
    assert_eq!(order, refused);
}

#[test]
fn coupled_corpus_cases_and_refusals_match_the_original_producers() {
    let v = corpus();
    let example = &v["exampleInstantiation"];
    let mut diffs = Vec::new();
    for case in v["cases"].as_array().unwrap() {
        let id = text(&case["id"]);
        let f = positive(&v, id);
        let ids = Ids {
            workspace: f.workspace_id.clone(),
            local: f.ledger().registry_id().into(),
            source: None,
            third: None,
        };
        let (ws, reg, _) = instantiate(
            example,
            &case["workspace"],
            &case["registry"],
            &ids,
            &BTreeMap::new(),
        );
        let p = own(f);
        diffs.extend(compare(id, &ws, &reg, &p));
    }
    for refusal_case in v["coherentRefusals"].as_array().unwrap() {
        let id = text(&refusal_case["id"]);
        let p = refusal(&v, id);
        let ids = Ids {
            workspace: p.coupled.workspace_id.clone(),
            local: p.registry().registry_id().into(),
            source: p.source.clone(),
            third: p.third.clone(),
        };
        // IDs a refusal names from another case (the run's own attempt links,
        // the ETF batch) are that case recomputed under this workspace's ID.
        let other = |case_id: &str| {
            let c = named(&v["cases"], case_id);
            instantiate(
                example,
                &c["workspace"],
                &c["registry"],
                &Ids {
                    workspace: ids.workspace.clone(),
                    local: ids.local.clone(),
                    source: None,
                    third: None,
                },
                &BTreeMap::new(),
            )
        };
        let (_, _, mut foreign) = other(text(&refusal_case["baseCase"]));
        if id == "wrong-batch-id" {
            let (etf_ws, _, etf_ids) = other("etf-v3-declared");
            set_admission(&p.coupled, text(&etf_ws["admission"]["batch_id"]));
            foreign.extend(etf_ids);
        }
        let (ws, reg, _) = instantiate(
            example,
            &refusal_case["workspace"],
            &refusal_case["registry"],
            &ids,
            &foreign,
        );
        diffs.extend(compare(id, &ws, &reg, &p));
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n\n"));
}

/// The start refusals keep the frozen holding allowance where the verified
/// bars cannot hold it: the original campaign start's walk-forward preflight
/// refuses the first NOT_ELIGIBLE candidate before any write, so every
/// workspace row (runtime bookkeeping included) and every registry row is
/// unchanged.
#[test]
fn coupled_corpus_start_refusals_write_nothing() {
    let v = corpus();
    let refusals = v["startRefusals"].as_array().unwrap();
    assert!(!refusals.is_empty());
    for case in refusals {
        assert_eq!(case["expected"], "start_refused");
        let f = Coupled::new();
        let declaration: Value = data(text(&case["campaignDocumentJson"]));
        assert_eq!(
            freeze_campaign(&declaration).unwrap().campaign_id(),
            case["campaignId"]
        );
        assert_eq!(
            sha256_hex(text(&case["configJson"]).as_bytes()),
            case["configHash"]
        );
        let before = tables(&f.db().lock().unwrap());
        let registry_before = registry_rows(f.ledger());
        let error = f
            .runner()
            .start_campaign_for_request(
                f.db().clone(),
                Arc::new(NullSink),
                data(text(&case["configJson"])),
                &CampaignStart {
                    declaration,
                    instrument_id: text(&case["instrumentId"]).into(),
                },
                Some(text(&case["requestId"])),
            )
            .err()
            .unwrap_or_else(|| panic!("{}: the original start accepted it", case["id"]))
            .to_string();
        assert!(
            error.contains(text(&case["expectedError"])),
            "{}: {error}",
            case["id"]
        );
        assert_eq!(tables(&f.db().lock().unwrap()), before, "{}", case["id"]);
        assert_eq!(registry_rows(f.ledger()), registry_before, "{}", case["id"]);
    }
}

/// P13c-4b-2c-5b design-2b: the bounded trial consumer over these producers.
mod trial_consumer;

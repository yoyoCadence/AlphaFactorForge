//! P13c-4b-2c-5b-1 actual capture controls. Real file-backed registries are
//! populated only by the unchanged original producers (register, export,
//! import) or by declared raw SQL negatives; every captured cell is compared
//! with an independent SQL read whose column/order list comes from the frozen
//! catalog, not from the capture's own specification.

use std::collections::BTreeMap;
use std::rc::Rc;

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::{json, Value};

use super::super::projection_controls::{image, input, ledger_image, oracle, Harness};
use super::super::{
    canonical_text, genesis, next_chain, sha256_hex, LedgerError, TrialLedger, REGISTRY_FILE_NAME,
};
use super::{
    test_hooks, Cell, OriginalTrialRegistryRowsCapture, CAPTURE_REFUSED, KNOWN_MIGRATIONS,
    MAX_AGGREGATE_JSON_NODES, MAX_INDEXES_PER_TABLE, MAX_JSON_UTF8_BYTES, MAX_RECORDS,
    MAX_RETAINED_UTF8_BYTES, MAX_SCHEMA_CELL_UTF8_BYTES, MAX_SCHEMA_RECORDS, MAX_SCHEMA_UTF8_BYTES,
    MAX_TEXT_UTF8_BYTES, TABLES,
};
use crate::research::confirmation_inputs::original_json::{owned_copy_count, OriginalJson};

const CATALOG: &str =
    include_str!("../../../fixtures/research/original-trial-registry-capture-v1.json");

fn catalog() -> Value {
    assert_eq!(
        sha256_hex(CATALOG.replace("\r\n", "\n").as_bytes()),
        "985d4ed5f81ce867a168f25463b3fc940ec97bfbf7c0422bb6f6b1a7ef1586dd",
        "frozen capture catalog"
    );
    serde_json::from_str(CATALOG).unwrap()
}

// ------------------------------------------------------------ helpers

#[derive(Clone, Debug, PartialEq, Eq)]
enum Raw {
    Null,
    Integer(i64),
    Text(Vec<u8>),
}

type Tables = BTreeMap<String, Vec<Vec<Raw>>>;

/// Independent read: catalog column list and complete unique order, main only.
fn sql_tables(conn: &Connection) -> Tables {
    let catalog = catalog();
    let mut output = Tables::new();
    for table in catalog["tables"].as_array().unwrap() {
        let name = table["name"].as_str().unwrap();
        let columns: Vec<&str> = table["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        let order: Vec<String> = table["orderBy"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| match o["comparison"].as_str().unwrap() {
                "numeric" => o["column"].as_str().unwrap().to_owned(),
                "utf8_binary" => format!("{} COLLATE BINARY", o["column"].as_str().unwrap()),
                other => panic!("unknown comparison {other}"),
            })
            .collect();
        let sql = format!(
            "SELECT {} FROM main.{name} ORDER BY {}",
            columns.join(", "),
            order.join(", ")
        );
        let mut statement = conn.prepare(&sql).unwrap();
        let rows = statement
            .query_map([], |row| {
                (0..columns.len())
                    .map(|i| {
                        Ok(match row.get_ref(i)? {
                            ValueRef::Null => Raw::Null,
                            ValueRef::Integer(v) => Raw::Integer(v),
                            ValueRef::Text(v) => Raw::Text(v.to_vec()),
                            other => panic!("{name}: unexpected storage {other:?}"),
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        output.insert(name.to_owned(), rows);
    }
    output
}

fn t(value: &str) -> Raw {
    Raw::Text(value.as_bytes().to_vec())
}
fn nt(value: Option<&str>) -> Raw {
    value.map_or(Raw::Null, t)
}
fn j(value: &OriginalJson) -> Raw {
    Raw::Text(value.as_bytes().to_vec())
}
fn nj(value: Option<&OriginalJson>) -> Raw {
    value.map_or(Raw::Null, j)
}
fn i(value: i64) -> Raw {
    Raw::Integer(value)
}

/// Every one of the 56 cells, through the capture's own typed getters.
fn captured_tables(c: &OriginalTrialRegistryRowsCapture) -> Tables {
    let mut out = Tables::new();
    let mut put = |name: &str, rows: Vec<Vec<Raw>>| {
        out.insert(name.to_owned(), rows);
    };
    put(
        "registry_migrations",
        c.registry_migrations()
            .iter()
            .map(|r| vec![t(r.version()), t(r.applied_at())])
            .collect(),
    );
    put(
        "registry_meta",
        c.registry_meta()
            .iter()
            .map(|r| vec![t(r.key()), t(r.value())])
            .collect(),
    );
    put(
        "trial_families",
        c.trial_families()
            .iter()
            .map(|r| {
                vec![
                    t(r.family_id()),
                    j(r.family_key()),
                    nj(r.protocol_json()),
                    t(r.created_at()),
                ]
            })
            .collect(),
    );
    put(
        "trial_batches",
        c.trial_batches()
            .iter()
            .map(|r| {
                vec![
                    t(r.batch_id()),
                    nt(r.family_id()),
                    j(r.members_json()),
                    t(r.origin_registry_id()),
                    t(r.created_at()),
                ]
            })
            .collect(),
    );
    put(
        "trial_events",
        c.trial_events()
            .iter()
            .map(|r| {
                vec![
                    t(r.event_id()),
                    i(r.seq()),
                    t(r.chain()),
                    nt(r.family_id()),
                    t(r.idempotency_key()),
                    t(r.kind()),
                    i(r.effective()),
                    t(r.batch_id()),
                    j(r.payload_json()),
                    t(r.origin_registry_id()),
                    t(r.registered_at()),
                ]
            })
            .collect(),
    );
    put(
        "batch_receipts",
        c.batch_receipts()
            .iter()
            .map(|r| {
                vec![
                    t(r.batch_id()),
                    t(r.receipt_registry_id()),
                    i(r.family_effective_before()),
                    i(r.batch_effective_trials()),
                ]
            })
            .collect(),
    );
    put(
        "family_protocol_upgrades",
        c.family_protocol_upgrades()
            .iter()
            .map(|r| {
                vec![
                    t(r.family_id()),
                    i(r.tests_per_trial()),
                    j(r.protocol_json()),
                    t(r.recorded_at()),
                ]
            })
            .collect(),
    );
    put(
        "origin_genesis",
        c.origin_genesis()
            .iter()
            .map(|r| vec![t(r.origin_registry_id()), t(r.recorded_at())])
            .collect(),
    );
    put(
        "origin_checkpoints",
        c.origin_checkpoints()
            .iter()
            .map(|r| {
                vec![
                    t(r.origin_registry_id()),
                    i(r.origin_seq()),
                    t(r.event_id()),
                    t(r.origin_chain()),
                ]
            })
            .collect(),
    );
    put(
        "registry_imports",
        c.registry_imports()
            .iter()
            .map(|r| {
                vec![
                    i(r.import_id()),
                    t(r.source_registry_id()),
                    t(r.file_sha256()),
                    i(r.head_seq()),
                    t(r.head_chain()),
                    i(r.added_events()),
                    i(r.skipped_events()),
                    i(r.conflicts()),
                    t(r.imported_at()),
                ]
            })
            .collect(),
    );
    put(
        "family_conflicts",
        c.family_conflicts()
            .iter()
            .map(|r| {
                vec![
                    i(r.conflict_id()),
                    t(r.family_id()),
                    t(r.kind()),
                    j(r.detail_json()),
                    t(r.recorded_at()),
                ]
            })
            .collect(),
    );
    put(
        "registry_conflicts",
        c.registry_conflicts()
            .iter()
            .map(|r| {
                vec![
                    i(r.conflict_id()),
                    t(r.origin_registry_id()),
                    j(r.detail_json()),
                    t(r.recorded_at()),
                ]
            })
            .collect(),
    );
    out
}

/// Independent structural usage of a SQL image: R, B and serde-counted J.
fn independent_usage(tables: &Tables) -> (usize, usize, usize) {
    let catalog = catalog();
    let mut records = 0;
    let mut bytes = 0;
    let mut nodes = 0;
    fn count(value: &Value) -> usize {
        match value {
            Value::Array(items) => 1 + items.iter().map(count).sum::<usize>(),
            Value::Object(map) => 1 + map.values().map(count).sum::<usize>(),
            _ => 1,
        }
    }
    for table in catalog["tables"].as_array().unwrap() {
        let rows = &tables[table["name"].as_str().unwrap()];
        records += rows.len();
        for row in rows {
            for (cell, column) in row.iter().zip(table["columns"].as_array().unwrap()) {
                if let Raw::Text(raw) = cell {
                    bytes += raw.len();
                    if column["valuePolicy"] == "json_syntax_only" {
                        nodes += count(&serde_json::from_slice(raw).unwrap());
                    }
                }
            }
        }
    }
    (records, bytes, nodes)
}

fn exec(f: &Harness, sql: &str) {
    f.ledger().lock().unwrap().execute_batch(sql).unwrap();
}

fn assert_refused(result: Result<OriginalTrialRegistryRowsCapture, LedgerError>, case: &str) {
    match result {
        Err(LedgerError::StateInvalid(message)) => assert_eq!(message, CAPTURE_REFUSED, "{case}"),
        Err(other) => panic!("{case}: unexpected error {other}"),
        Ok(_) => panic!("{case}: capture must refuse"),
    }
}

/// After any outcome the actual connection is unlocked, in autocommit and
/// usable for a further read.
fn assert_reusable(f: &Harness) {
    let conn = f.ledger().lock().unwrap();
    assert!(conn.is_autocommit());
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM main.registry_meta", [], |r| r.get(0))
        .unwrap();
    assert!(count >= 2);
}

/// Capture through the actual handle and prove it changed nothing: complete
/// registry image (schema, every table, total_changes, pragmas, autocommit),
/// the caller's pending workspace savepoint, artifacts and lease.
fn capture_unchanged(f: &Harness) -> Result<OriginalTrialRegistryRowsCapture, LedgerError> {
    let registry = ledger_image(f.ledger());
    let workspace = image(f.conn());
    let artifacts = f.artifacts();
    let result = f.ledger().capture_original_trial_rows();
    assert_eq!(ledger_image(f.ledger()), registry, "capture never writes");
    f.assert_workspace(&workspace, &artifacts);
    assert_reusable(f);
    result
}

fn fixture(collection: &str, id: &str) -> Value {
    oracle()[collection]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("{collection}/{id}"))
        .clone()
}

fn register(f: &Harness, collection: &str, id: &str) {
    let case = fixture(collection, id);
    f.ledger()
        .register_batch(&input(&case["batchInput"]))
        .unwrap();
}

fn baseline() -> Harness {
    let f = Harness::new();
    register(&f, "cases", "v1-market-small");
    f.conn()
        .execute_batch("SAVEPOINT caller_pending; INSERT INTO app_settings(key,value_json) VALUES('capture-pending','{\"kept\":true}')")
        .unwrap();
    f
}

fn import_summary(f: &Harness, bytes: &[u8]) -> (u64, u64, u64) {
    let s = f.ledger().import_json_lines(bytes).unwrap();
    (s.added_events, s.skipped_events, s.conflicts)
}

/// The original transfer test's receipt forgery: only the receipt count
/// changes and the body hash is resealed.
fn forge_receipt(bytes: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(bytes).unwrap();
    let mut lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut header = lines.remove(0);
    let mut body = String::new();
    for mut row in lines {
        if row["type"] == "receipt" {
            row["familyEffectiveBefore"] = json!(99);
        }
        body.push_str(&canonical_text(&row).unwrap());
        body.push('\n');
    }
    header["bodySha256"] = json!(sha256_hex(body.as_bytes()));
    format!("{}\n{body}", canonical_text(&header).unwrap()).into_bytes()
}

/// The original divergence forgery: another registry's history presented
/// under the first source's registry ID with a rebuilt chain/head/body hash.
fn forge_divergent(bytes: &[u8], first_registry_id: &str) -> Vec<u8> {
    let rows: Vec<Value> = std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut header = rows[0].clone();
    header["registryId"] = json!(first_registry_id);
    let mut chain = genesis(first_registry_id);
    let mut body = String::new();
    for mut row in rows.into_iter().skip(1) {
        if row["type"] == "event" {
            chain = next_chain(&chain, row["eventId"].as_str().unwrap());
            row["chain"] = json!(chain);
        }
        body.push_str(&canonical_text(&row).unwrap());
        body.push('\n');
    }
    header["headChain"] = json!(chain);
    header["bodySha256"] = json!(sha256_hex(body.as_bytes()));
    format!("{}\n{body}", canonical_text(&header).unwrap()).into_bytes()
}

// ------------------------------------------------------------ catalog

#[test]
fn capture_specification_matches_the_frozen_catalog() {
    let c = catalog();
    assert_eq!(c["version"], "original-trial-registry-capture-v1");
    assert_eq!(c["knownMigrations"], json!(KNOWN_MIGRATIONS));
    let limits = &c["fixedLimits"];
    for (key, value) in [
        ("schemaRecords", MAX_SCHEMA_RECORDS),
        ("schemaUtf8Bytes", MAX_SCHEMA_UTF8_BYTES),
        ("schemaCellUtf8Bytes", MAX_SCHEMA_CELL_UTF8_BYTES),
        ("indexesPerTable", MAX_INDEXES_PER_TABLE),
        ("dataRecords", MAX_RECORDS),
        ("textUtf8Bytes", MAX_TEXT_UTF8_BYTES),
        ("jsonUtf8Bytes", MAX_JSON_UTF8_BYTES),
        ("jsonNodes", 65_536),
        ("jsonValueDepth", 64),
        ("decodedKeyUtf8Bytes", 1024),
        ("retainedUtf8Bytes", MAX_RETAINED_UTF8_BYTES),
        ("aggregateJsonNodes", MAX_AGGREGATE_JSON_NODES),
    ] {
        assert_eq!(limits[key], json!(value), "{key}");
    }
    let tables = c["tables"].as_array().unwrap();
    assert_eq!(tables.len(), TABLES.len());
    let mut columns = 0;
    for (spec, table) in TABLES.iter().zip(tables) {
        assert_eq!(table["name"], spec.name);
        let flags = &table["tableFlags"];
        assert_eq!(
            flags,
            &json!({"schema":"main","type":"table","columnCount":spec.columns.len(),"withoutRowid":0,"strict":0})
        );
        for (column, literal) in spec
            .columns
            .iter()
            .zip(table["columns"].as_array().unwrap())
        {
            columns += 1;
            assert_eq!(literal["name"], column.name);
            assert_eq!(literal["sqliteType"], column.declared_type);
            assert_eq!(literal["notNullMetadata"], column.not_null);
            assert_eq!(literal["defaultSql"], json!(column.default_sql));
            assert_eq!(literal["primaryKeyOrdinal"], column.primary_key_ordinal);
            assert_eq!(literal["hidden"], 0);
            let (policy, nullable) = match column.cell {
                Cell::Text => ("opaque_utf8_text", false),
                Cell::NullableText => ("opaque_utf8_text", true),
                Cell::Json => ("json_syntax_only", false),
                Cell::NullableJson => ("json_syntax_only", true),
                Cell::TrialKind => ("six_original_trial_kinds", false),
                Cell::Integer(1, i64::MAX) => ("integer_one_to_i64_max", false),
                Cell::Integer(0, i64::MAX) => ("integer_zero_to_i64_max", false),
                Cell::Integer(2, i64::MAX) => ("integer_two_to_i64_max", false),
                Cell::Integer(0, 1) => ("integer_zero_or_one", false),
                Cell::Integer(..) => panic!("undeclared integer domain"),
            };
            assert_eq!(
                literal["valuePolicy"], policy,
                "{}.{}",
                spec.name, column.name
            );
            assert_eq!(
                literal["nullableValue"], nullable,
                "{}.{}",
                spec.name, column.name
            );
        }
        assert_eq!(
            table["columns"].as_array().unwrap().len(),
            spec.columns.len()
        );
        let order: Vec<&str> = spec.order.iter().map(|&p| spec.columns[p].name).collect();
        let literal: Vec<&str> = table["orderBy"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["column"].as_str().unwrap())
            .collect();
        assert_eq!(order, literal, "{}", spec.name);
        for key in table["additionalUniqueKeys"].as_array().unwrap() {
            let key: Vec<&str> = key
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                .collect();
            assert!(
                spec.unique_keys.contains(&key.as_slice()),
                "{} {key:?}",
                spec.name
            );
        }
    }
    assert_eq!(columns, 56);
    assert_eq!(c["totalColumns"], 56);
}

// ------------------------------------------------------------ producers

struct Recipe {
    harnesses: Vec<Harness>,
}

impl Recipe {
    fn target(&self) -> &Harness {
        self.harnesses.last().unwrap()
    }
}

/// Execute one frozen producer recipe with the unchanged original writers.
fn produce(recipe: &Value) -> Recipe {
    let sources = recipe["sources"].as_array().unwrap();
    let source = |n: usize| {
        (
            sources[n]["collection"].as_str().unwrap(),
            sources[n]["id"].as_str().unwrap(),
        )
    };
    for s in sources {
        let case = fixture(s["collection"].as_str().unwrap(), s["id"].as_str().unwrap());
        assert_eq!(
            sha256_hex(canonical_text(&case["batchInput"]).unwrap().as_bytes()),
            s["batchInputSha256"],
            "source binding {}",
            s["id"]
        );
    }
    let actions: Vec<&str> = recipe["producerActions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let id = recipe["id"].as_str().unwrap();
    match actions.as_slice() {
        ["fresh_register"] => {
            let f = Harness::new();
            let (collection, name) = source(0);
            register(&f, collection, name);
            Recipe { harnesses: vec![f] }
        }
        ["fresh_register", "replay_same_batch_tests_per_trial_3"] => {
            let f = Harness::new();
            let case = fixture(source(0).0, source(0).1);
            let mut batch = input(&case["batchInput"]);
            f.ledger().register_batch(&batch).unwrap();
            batch.tests_per_trial = 3;
            assert!(f.ledger().register_batch(&batch).unwrap().replayed);
            Recipe { harnesses: vec![f] }
        }
        ["fresh_register", "register_unrelated_complete_mixed_kind_batch"] => {
            let f = Harness::new();
            register(&f, source(0).0, source(0).1);
            register(&f, source(1).0, source(1).1);
            Recipe { harnesses: vec![f] }
        }
        ["source_fresh_register", "source_original_trial_export", "fresh_receiver_original_import"] =>
        {
            let (a, b, bytes) = import_recipe(source(0));
            assert_eq!(import_summary_of(&b), Some((3, 0, 0)));
            let file_sha: String = b
                .ledger()
                .lock()
                .unwrap()
                .query_row("SELECT file_sha256 FROM registry_imports", [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                file_sha,
                sha256_hex(&bytes),
                "file_sha256_is_actual_export_bytes_SHA256"
            );
            Recipe {
                harnesses: vec![a, b],
            }
        }
        ["original_import_recipe", "rewrite_only_receipt_family_effective_before_99_reseal_body_SHA", "original_import_conflicting_export"] =>
        {
            let (a, b, bytes) = import_recipe(source(0));
            assert_eq!(import_summary(&b, &forge_receipt(&bytes)), (0, 3, 1));
            Recipe {
                harnesses: vec![a, b],
            }
        }
        ["original_import_recipe", "other_source_fresh_register_different_request", "rewrite_export_header_registry_id_to_first_source_rebuild_event_chain_head_and_body_SHA", "original_import_divergent_history"] =>
        {
            let (a, b, _) = import_recipe(source(0));
            let other = Harness::new();
            register(&other, source(1).0, source(1).1);
            let forged = forge_divergent(
                &other.ledger().export_json_lines().unwrap(),
                a.ledger().registry_id(),
            );
            assert_eq!(import_summary(&b, &forged), (3, 0, 1));
            Recipe {
                harnesses: vec![a, other, b],
            }
        }
        other => panic!("{id}: unknown producer actions {other:?}"),
    }
}

fn import_recipe(source: (&str, &str)) -> (Harness, Harness, Vec<u8>) {
    let a = Harness::new();
    register(&a, source.0, source.1);
    let bytes = a.ledger().export_json_lines().unwrap();
    let b = Harness::new();
    b.ledger().import_json_lines(&bytes).unwrap();
    (a, b, bytes)
}

fn import_summary_of(f: &Harness) -> Option<(u64, u64, u64)> {
    f.ledger()
        .lock()
        .unwrap()
        .query_row(
            "SELECT added_events, skipped_events, conflicts FROM registry_imports ORDER BY import_id LIMIT 1",
            [],
            |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)? as u64)),
        )
        .ok()
}

#[test]
fn capture_executes_all_22_producer_recipes_against_actual_original_sql() {
    let catalog = catalog();
    let recipes = catalog["producerRecipes"].as_array().unwrap();
    assert_eq!(recipes.len(), 22);
    for recipe in recipes {
        let id = recipe["id"].as_str().unwrap();
        let produced = produce(recipe);
        let f = produced.target();
        f.conn().execute_batch("SAVEPOINT caller_pending").unwrap();
        let capture = capture_unchanged(f).unwrap_or_else(|e| panic!("{id}: {e}"));
        let sql = sql_tables(&f.ledger().lock().unwrap());
        assert_eq!(
            captured_tables(&capture),
            sql,
            "{id}: all 56 cells, order and nulls"
        );
        for (table, count) in recipe["expectedRecords"].as_object().unwrap() {
            assert_eq!(json!(sql[table].len()), *count, "{id}: {table}");
        }
        let (records, bytes, nodes) = independent_usage(&sql);
        let usage = capture.usage();
        assert_eq!(usage.records(), records, "{id}");
        assert_eq!(json!(records), recipe["totalRecords"], "{id}");
        assert_eq!(usage.retained_utf8_bytes(), bytes, "{id}");
        assert_eq!(usage.json_nodes(), nodes, "{id}");
        assert_eq!(json!(nodes), recipe["jsonNodes"], "{id}");
        // Exact original JSON documents: role, bytes, nodes, and every
        // non-dynamic document's SHA-256, as a multiset.
        let mut expected: Vec<(String, u64, u64, Option<String>)> = recipe["originalJsonDocuments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                (
                    d["role"].as_str().unwrap().to_owned(),
                    d["utf8Bytes"].as_u64().unwrap(),
                    d["nodes"].as_u64().unwrap(),
                    (!d["dynamicExample"].as_bool().unwrap())
                        .then(|| d["exampleSha256"].as_str().unwrap().to_owned()),
                )
            })
            .collect();
        let mut actual = Vec::new();
        let dynamic: Vec<&str> = recipe["originalJsonDocuments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["dynamicExample"] == true)
            .map(|d| d["role"].as_str().unwrap())
            .collect();
        let mut doc = |role: &str, json: &OriginalJson| {
            let sha = (!dynamic.contains(&role)).then(|| sha256_hex(json.as_bytes()));
            actual.push((
                role.to_owned(),
                json.as_bytes().len() as u64,
                json.node_count() as u64,
                sha,
            ));
        };
        for r in capture.trial_events() {
            doc("trial_events.payload_json", r.payload_json());
        }
        for r in capture.trial_batches() {
            doc("trial_batches.members_json", r.members_json());
        }
        for r in capture.trial_families() {
            doc("trial_families.family_key", r.family_key());
            if let Some(p) = r.protocol_json() {
                doc("trial_families.protocol_json", p);
            }
        }
        for r in capture.family_protocol_upgrades() {
            doc("family_protocol_upgrades.protocol_json", r.protocol_json());
        }
        for r in capture.family_conflicts() {
            doc("family_conflicts.detail_json", r.detail_json());
        }
        for r in capture.registry_conflicts() {
            doc("registry_conflicts.detail_json", r.detail_json());
        }
        expected.sort();
        actual.sort();
        assert_eq!(actual, expected, "{id}: original JSON documents");
        let total: u64 = actual.iter().map(|d| d.1).sum();
        assert_eq!(json!(total), recipe["jsonBytes"], "{id}");
        assert_eq!(capture.registry_id(), f.ledger().registry_id(), "{id}");
        match id {
            "known-protocol-upgrade" => {
                let u = &capture.family_protocol_upgrades()[0];
                assert_eq!(u.tests_per_trial(), 3);
                assert_eq!(
                    u.protocol_json().as_bytes(),
                    br#"{"correction":"holm","testsPerTrial":3}"#
                );
            }
            "original-receipt-conflict" => {
                assert_eq!(
                    capture.batch_receipts()[0].family_effective_before(),
                    0,
                    "old receipt kept"
                );
                assert_eq!(capture.family_conflicts().len(), 1);
            }
            "original-origin-divergence" => {
                assert_eq!(capture.registry_conflicts().len(), 1);
                assert_eq!(
                    capture.origin_checkpoints().len(),
                    3,
                    "no fork checkpoints added"
                );
                let first = produced.harnesses[0].ledger().registry_id();
                let other = produced.harnesses[1].ledger().registry_id();
                assert!(capture
                    .origin_checkpoints()
                    .iter()
                    .all(|c| c.origin_registry_id() == first));
                assert_eq!(
                    capture
                        .trial_events()
                        .iter()
                        .filter(|e| e.origin_registry_id() == other)
                        .count(),
                    3
                );
            }
            "original-import" => {
                let source = produced.harnesses[0].ledger().registry_id();
                assert!(
                    capture
                        .batch_receipts()
                        .iter()
                        .all(|r| r.receipt_registry_id() == source),
                    "no receiver receipt invented"
                );
                assert_eq!(capture.origin_genesis()[0].origin_registry_id(), source);
            }
            _ => {}
        }
        drop(capture);
        f.conn()
            .execute_batch("ROLLBACK TO caller_pending; RELEASE caller_pending")
            .unwrap();
    }
}

// ------------------------------------------------------------ snapshot

#[test]
fn capture_pins_one_snapshot_against_an_actual_second_writer() {
    let f = baseline();
    let writer = Rc::new(TrialLedger::open(&f.registry, &f.workspace).unwrap());
    let before = sql_tables(&f.ledger().lock().unwrap());
    let hooked = Rc::clone(&writer);
    let committed = Rc::new(std::cell::Cell::new(false));
    let flag = Rc::clone(&committed);
    test_hooks::AFTER_RECORD_PASS.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move || {
            let case = fixture("batchControls", "diagnostic-kind");
            hooked.register_batch(&input(&case["batchInput"])).unwrap();
            flag.set(true);
        }));
    });
    let pinned = f.ledger().capture_original_trial_rows().unwrap();
    assert!(
        committed.get(),
        "the second writer committed between the passes"
    );
    assert_eq!(
        captured_tables(&pinned),
        before,
        "the old snapshot is retained whole"
    );
    assert_eq!(pinned.usage().records(), 15);
    let later = capture_unchanged(&f).unwrap();
    let grown = sql_tables(&f.ledger().lock().unwrap());
    assert_eq!(captured_tables(&later), grown);
    assert_eq!(later.usage().records(), 15 + 12 + 1 + 1);
    drop(writer);
}

#[test]
fn a_later_capture_sees_growth_beyond_capacity_and_refuses() {
    let f = baseline();
    // Exactly R = 10000 with opaque metadata rows after the known batch.
    exec(
        &f,
        &format!(
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x < {})
         INSERT INTO registry_meta(key, value) SELECT printf('filler-%05d', x), 'v' FROM n",
            MAX_RECORDS - 15
        ),
    );
    let writer = Rc::new(TrialLedger::open(&f.registry, &f.workspace).unwrap());
    let hooked = Rc::clone(&writer);
    test_hooks::AFTER_RECORD_PASS.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move || {
            let case = fixture("cases", "v1-market-full");
            hooked.register_batch(&input(&case["batchInput"])).unwrap();
        }));
    });
    let pinned = f.ledger().capture_original_trial_rows().unwrap();
    assert_eq!(pinned.usage().records(), MAX_RECORDS);
    assert_refused(capture_unchanged(&f), "growth beyond R");
    drop(writer);
}

#[test]
fn an_active_registry_transaction_is_refused_without_being_ended() {
    let f = baseline();
    for begin in [
        "BEGIN DEFERRED; SELECT COUNT(*) FROM registry_meta;",
        "SAVEPOINT caller_registry;",
    ] {
        exec(&f, begin);
        let before = sql_tables(&f.ledger().lock().unwrap());
        assert_refused(f.ledger().capture_original_trial_rows(), begin);
        {
            let conn = f.ledger().lock().unwrap();
            assert!(
                !conn.is_autocommit(),
                "the caller's transaction is still open"
            );
            assert_eq!(sql_tables(&conn), before);
            conn.execute_batch("ROLLBACK").unwrap();
        }
        assert_reusable(&f);
    }
    let capture = capture_unchanged(&f).unwrap();
    assert_eq!(capture.usage().records(), 15);
}

// ------------------------------------------------------------ main only

#[test]
fn temp_and_attached_shadows_are_never_inputs() {
    let f = baseline();
    let expected = captured_tables(&capture_unchanged(&f).unwrap());
    exec(&f, "
        CREATE TEMP TABLE trial_events(event_id TEXT PRIMARY KEY, seq INTEGER);
        INSERT INTO temp.trial_events VALUES ('shadow', 1);
        CREATE TEMP VIEW registry_meta AS SELECT 'registry_id' AS key, 'shadow' AS value;
        ATTACH DATABASE ':memory:' AS shadow;
        CREATE TABLE shadow.registry_migrations(version TEXT PRIMARY KEY, applied_at TEXT NOT NULL);
        INSERT INTO shadow.registry_migrations VALUES ('0099_shadow', 'x');
        CREATE TABLE shadow.family_conflicts(conflict_id INTEGER PRIMARY KEY, family_id TEXT, kind TEXT, detail_json TEXT, recorded_at TEXT);
        INSERT INTO shadow.family_conflicts VALUES (1, 'f', 'k', 'not json', 't');
    ");
    let shadowed = capture_unchanged(&f).unwrap();
    assert_eq!(captured_tables(&shadowed), expected);
    exec(
        &f,
        "DETACH DATABASE shadow; DROP VIEW temp.registry_meta; DROP TABLE temp.trial_events;",
    );
    // A main table replaced by a TEMP substitute is a missing table.
    let g = baseline();
    exec(&g, "
        DROP TABLE main.registry_conflicts;
        CREATE TEMP TABLE registry_conflicts(conflict_id INTEGER PRIMARY KEY AUTOINCREMENT, origin_registry_id TEXT NOT NULL, detail_json TEXT NOT NULL, recorded_at TEXT NOT NULL);
    ");
    assert_refused(capture_unchanged(&g), "temp substitute");
}

// ------------------------------------------------------------ shape gate

#[test]
fn views_virtual_strict_without_rowid_hidden_generated_and_extra_columns_are_refused() {
    let rebuild_conflicts = |tail: &str| {
        format!(
        "DROP TABLE registry_conflicts; CREATE TABLE registry_conflicts(conflict_id INTEGER PRIMARY KEY AUTOINCREMENT, origin_registry_id TEXT NOT NULL, detail_json TEXT NOT NULL, recorded_at TEXT NOT NULL){tail};"
    )
    };
    let cases: Vec<(&str, String)> = vec![
        ("view", "DROP TABLE registry_conflicts; CREATE VIEW registry_conflicts AS SELECT 1 AS conflict_id, 'o' AS origin_registry_id, '{}' AS detail_json, 't' AS recorded_at;".into()),
        ("virtual", "DROP TABLE family_conflicts; CREATE VIRTUAL TABLE family_conflicts USING fts5(conflict_id, family_id, kind, detail_json, recorded_at);".into()),
        ("strict", rebuild_conflicts(" STRICT")),
        ("without rowid", "DROP TABLE origin_genesis; CREATE TABLE origin_genesis(origin_registry_id TEXT PRIMARY KEY, recorded_at TEXT NOT NULL) WITHOUT ROWID;".into()),
        ("extra column", "ALTER TABLE registry_conflicts ADD COLUMN extra TEXT;".into()),
        ("generated hidden column", "ALTER TABLE registry_conflicts ADD COLUMN g TEXT GENERATED ALWAYS AS (detail_json) VIRTUAL;".into()),
        ("declared type", "DROP TABLE origin_genesis; CREATE TABLE origin_genesis(origin_registry_id TEXT PRIMARY KEY, recorded_at BLOB NOT NULL);".into()),
        ("text primary key notnull metadata", "DROP TABLE origin_genesis; CREATE TABLE origin_genesis(origin_registry_id TEXT PRIMARY KEY NOT NULL, recorded_at TEXT NOT NULL);".into()),
        ("default", "DROP TABLE origin_genesis; CREATE TABLE origin_genesis(origin_registry_id TEXT PRIMARY KEY, recorded_at TEXT NOT NULL DEFAULT 'x');".into()),
        ("column order", "DROP TABLE origin_genesis; CREATE TABLE origin_genesis(recorded_at TEXT NOT NULL, origin_registry_id TEXT PRIMARY KEY);".into()),
        ("rowid alias type", rebuild_conflicts("").replace("conflict_id INTEGER PRIMARY KEY AUTOINCREMENT", "conflict_id INT PRIMARY KEY")),
        ("missing table", "DROP TABLE registry_conflicts;".into()),
        ("missing seq unique key", "PRAGMA foreign_keys=OFF; DROP TABLE trial_events; CREATE TABLE trial_events(event_id TEXT PRIMARY KEY, seq INTEGER NOT NULL CHECK (seq >= 1), chain TEXT NOT NULL, family_id TEXT, idempotency_key TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, effective INTEGER NOT NULL, batch_id TEXT NOT NULL, payload_json TEXT NOT NULL, origin_registry_id TEXT NOT NULL, registered_at TEXT NOT NULL); PRAGMA foreign_keys=ON;".into()),
        ("NOCASE unique key", "PRAGMA foreign_keys=OFF; DROP TABLE trial_events; CREATE TABLE trial_events(event_id TEXT PRIMARY KEY, seq INTEGER NOT NULL UNIQUE, chain TEXT NOT NULL, family_id TEXT, idempotency_key TEXT NOT NULL UNIQUE COLLATE NOCASE, kind TEXT NOT NULL, effective INTEGER NOT NULL, batch_id TEXT NOT NULL, payload_json TEXT NOT NULL, origin_registry_id TEXT NOT NULL, registered_at TEXT NOT NULL); PRAGMA foreign_keys=ON;".into()),
        ("partial unique only", "PRAGMA foreign_keys=OFF; DROP TABLE trial_events; CREATE TABLE trial_events(event_id TEXT PRIMARY KEY, seq INTEGER NOT NULL UNIQUE, chain TEXT NOT NULL, family_id TEXT, idempotency_key TEXT NOT NULL, kind TEXT NOT NULL, effective INTEGER NOT NULL, batch_id TEXT NOT NULL, payload_json TEXT NOT NULL, origin_registry_id TEXT NOT NULL, registered_at TEXT NOT NULL); CREATE UNIQUE INDEX partial_key ON trial_events(idempotency_key) WHERE effective = 1; PRAGMA foreign_keys=ON;".into()),
    ];
    for (case, sql) in cases {
        let f = Harness::new();
        exec(&f, &sql);
        assert_refused(capture_unchanged(&f), case);
    }
    // A complete non-partial unique index that is not the autoindex still
    // proves the key, and ordinary extra indexes are not shape changes.
    let f = Harness::new();
    exec(&f, "PRAGMA foreign_keys=OFF; DROP TABLE trial_events; CREATE TABLE trial_events(event_id TEXT PRIMARY KEY, seq INTEGER NOT NULL UNIQUE, chain TEXT NOT NULL, family_id TEXT, idempotency_key TEXT NOT NULL, kind TEXT NOT NULL, effective INTEGER NOT NULL, batch_id TEXT NOT NULL, payload_json TEXT NOT NULL, origin_registry_id TEXT NOT NULL, registered_at TEXT NOT NULL); CREATE UNIQUE INDEX explicit_key ON trial_events(idempotency_key); CREATE INDEX extra ON trial_events(chain); PRAGMA foreign_keys=ON;");
    capture_unchanged(&f).unwrap();
}

#[test]
fn indexes_per_table_are_bounded_exactly() {
    for (extra, accepted) in [
        (MAX_INDEXES_PER_TABLE, true),
        (MAX_INDEXES_PER_TABLE + 1, false),
    ] {
        let f = Harness::new();
        let sql: String = (0..extra)
            .map(|n| format!("CREATE INDEX extra_{n} ON registry_conflicts(recorded_at);"))
            .collect();
        exec(&f, &sql);
        let result = capture_unchanged(&f);
        if accepted {
            result.unwrap();
        } else {
            assert_refused(result, "index count + 1");
        }
    }
}

#[test]
fn unknown_missing_duplicate_and_null_migrations_are_refused() {
    let cases = [
        ("unknown", "INSERT INTO registry_migrations(version) VALUES ('0099_future');"),
        ("missing", "DROP TRIGGER registry_migrations_no_delete; DELETE FROM registry_migrations WHERE version = '0007_confirmation_source_witness';"),
        ("null version", "INSERT INTO registry_migrations(version) VALUES (NULL);"),
        ("blob version", "DROP TRIGGER registry_migrations_no_update; UPDATE registry_migrations SET version = CAST(version AS BLOB) WHERE version = '0003_family_protocol_upgrades';"),
    ];
    for (case, sql) in cases {
        let f = baseline();
        exec(&f, sql);
        assert_refused(capture_unchanged(&f), case);
    }
}

// ------------------------------------------------------------ cell domains

#[test]
fn storage_class_null_vocabulary_and_integer_domain_violations_are_refused() {
    let cases = [
        ("blob text", "INSERT INTO registry_meta VALUES ('blob-value', X'00');"),
        ("invalid utf8 text", "INSERT INTO registry_meta VALUES ('bad-utf8', CAST(X'FF' AS TEXT));"),
        ("real integer", "INSERT INTO batch_receipts VALUES ('b', 'r', 1.5, 0);"),
        ("text integer", "INSERT INTO batch_receipts VALUES ('b', 'r', 'x', 0);"),
        ("null text primary key", "INSERT INTO origin_genesis VALUES (NULL, 't');"),
        ("null meta key", "INSERT INTO registry_meta VALUES (NULL, 'v');"),
        ("null event primary key", "INSERT INTO trial_events VALUES (NULL, 99, 'c', NULL, 'k', 'variant', 1, 'b', '{}', 'o', 't');"),
        ("blob json", "INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('o', X'7B7D', 't');"),
        ("effective two", "INSERT INTO trial_events VALUES ('e', 99, 'c', NULL, 'k', 'variant', 2, 'b', '{}', 'o', 't');"),
        ("unknown kind", "INSERT INTO trial_events VALUES ('e', 99, 'c', NULL, 'k', 'other', 1, 'b', '{}', 'o', 't');"),
        ("kind case", "INSERT INTO trial_events VALUES ('e', 99, 'c', NULL, 'k', 'Variant', 1, 'b', '{}', 'o', 't');"),
        ("seq zero", "INSERT INTO trial_events VALUES ('e', 0, 'c', NULL, 'k', 'variant', 1, 'b', '{}', 'o', 't');"),
        ("tests per trial one", "INSERT INTO family_protocol_upgrades VALUES ('f', 1, '{}', 't');"),
        ("negative receipt", "INSERT INTO batch_receipts VALUES ('b', 'r', -1, 0);"),
        ("negative head seq", "INSERT INTO registry_imports(source_registry_id, file_sha256, head_seq, head_chain, added_events, skipped_events, conflicts, imported_at) VALUES ('s', 'h', -1, 'c', 0, 0, 0, 't');"),
        ("conflict id zero", "INSERT INTO registry_conflicts VALUES (0, 'o', '{}', 't');"),
        ("origin seq zero", "INSERT INTO origin_checkpoints VALUES ('o', 0, 'e', 'c');"),
        ("invalid json", "INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('o', 'not json', 't');"),
        ("text over 4096", "INSERT INTO registry_meta VALUES ('long', substr(hex(zeroblob(4097)), 1, 4097));"),
        ("registry id of another handle", "DROP TRIGGER registry_meta_no_update; UPDATE registry_meta SET value = 'other' WHERE key = 'registry_id';"),
    ];
    for (case, sql) in cases {
        let f = baseline();
        exec(&f, &format!("PRAGMA ignore_check_constraints=ON; PRAGMA foreign_keys=OFF; {sql} PRAGMA foreign_keys=ON; PRAGMA ignore_check_constraints=OFF;"));
        assert_refused(capture_unchanged(&f), case);
    }
}

#[test]
fn i64_max_nullable_cells_and_opaque_hash_claims_are_retained_exactly() {
    let f = baseline();
    exec(&f, "
        PRAGMA foreign_keys=OFF;
        INSERT INTO registry_imports VALUES (9223372036854775807, 'not-a-registry', 'not-a-sha', 9223372036854775807, 'not-a-chain', 9223372036854775807, 0, 0, 'not-a-time');
        INSERT INTO trial_families VALUES ('family-sql-null', '{\"k\":1}', NULL, 't');
        INSERT INTO trial_families VALUES ('family-json-null', '{\"k\":2}', 'null', 't');
        INSERT INTO trial_batches VALUES ('trial-batch-v1:malformed', NULL, '[]', 'o', 't');
        PRAGMA foreign_keys=ON;
    ");
    let capture = capture_unchanged(&f).unwrap();
    assert_eq!(
        captured_tables(&capture),
        sql_tables(&f.ledger().lock().unwrap())
    );
    let import = &capture.registry_imports()[0];
    assert_eq!(
        (import.import_id(), import.head_seq(), import.added_events()),
        (i64::MAX, i64::MAX, i64::MAX)
    );
    assert_eq!(
        import.file_sha256(),
        "not-a-sha",
        "shape only, never semantically verified"
    );
    let families = capture.trial_families();
    let sql_null = families
        .iter()
        .find(|r| r.family_id() == "family-sql-null")
        .unwrap();
    let json_null = families
        .iter()
        .find(|r| r.family_id() == "family-json-null")
        .unwrap();
    assert!(sql_null.protocol_json().is_none());
    assert_eq!(json_null.protocol_json().unwrap().as_bytes(), b"null");
    assert!(capture
        .trial_batches()
        .iter()
        .any(|b| b.batch_id() == "trial-batch-v1:malformed" && b.family_id().is_none()));
}

#[test]
fn the_eight_frozen_json_syntax_controls_behave_exactly() {
    let catalog = catalog();
    let controls = catalog["syntaxControls"].as_array().unwrap();
    assert_eq!(controls.len(), 8);
    for control in controls {
        let id = control["id"].as_str().unwrap();
        let hex_raw = control["rawHex"].as_str().unwrap();
        let raw = hex::decode(hex_raw).unwrap();
        let f = baseline();
        exec(&f, &format!("INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('syntax', CAST(X'{hex_raw}' AS TEXT), 't');"));
        let result = capture_unchanged(&f);
        if control["expected"] == "captured_shape" {
            let capture = result.unwrap_or_else(|e| panic!("{id}: {e}"));
            let detail = capture.registry_conflicts()[0].detail_json();
            assert_eq!(
                detail.as_bytes(),
                raw.as_slice(),
                "{id}: exact original bytes"
            );
            assert_eq!(json!(detail.node_count()), control["nodes"], "{id}");
        } else {
            assert_refused(result, id);
        }
    }
}

// ------------------------------------------------------------ boundaries

fn boundary_raw(id: &str) -> Vec<u8> {
    let plus = id.ends_with("-plus-one");
    let x = if plus { "x" } else { "" };
    let e = "\u{e9}";
    match id.trim_end_matches("-plus-one").trim_end_matches("-exact") {
        "text_utf8" => format!("{}{x}", e.repeat(2048)).into_bytes(),
        "document_utf8" => format!("\"{}{x}\"", e.repeat((4_194_304 - 2) / 2)).into_bytes(),
        "document_nodes" => {
            let n = 65_536 + usize::from(plus);
            format!("[{}]", vec!["null"; n - 1].join(",")).into_bytes()
        }
        "value_depth" => {
            let n = 64 + usize::from(plus);
            format!("{}null{}", "[".repeat(n - 1), "]".repeat(n - 1)).into_bytes()
        }
        "decoded_key_utf8" => format!("{{\"{}{x}\":null}}", e.repeat(512)).into_bytes(),
        other => panic!("{other}"),
    }
}

#[test]
fn per_cell_text_document_node_depth_and_key_boundaries_are_exact() {
    let catalog = catalog();
    for control in catalog["boundaryRecipes"].as_array().unwrap() {
        if control.get("rawSha256").is_none() {
            continue;
        }
        let id = control["id"].as_str().unwrap();
        let raw = boundary_raw(id);
        assert_eq!(json!(raw.len()), control["rawUtf8Bytes"], "{id}");
        assert_eq!(
            sha256_hex(&raw),
            control["rawSha256"],
            "{id}: frozen raw value"
        );
        let f = baseline();
        {
            let conn = f.ledger().lock().unwrap();
            if id.starts_with("text_utf8") {
                conn.execute(
                    "INSERT INTO registry_meta VALUES ('boundary', ?1)",
                    [std::str::from_utf8(&raw).unwrap()],
                )
                .unwrap();
            } else {
                conn.execute("INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('o', ?1, 't')", [std::str::from_utf8(&raw).unwrap()]).unwrap();
            }
        }
        let copies = owned_copy_count();
        let result = capture_unchanged(&f);
        if control["expected"] == "captured_shape" {
            let capture = result.unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!(
                captured_tables(&capture),
                sql_tables(&f.ledger().lock().unwrap()),
                "{id}"
            );
        } else {
            assert_refused(result, id);
            if id == "document_utf8-plus-one" {
                // Refused on its exact borrowed length: the carrier never copied it,
                // and the baseline documents read before it are its only copies.
                assert_eq!(owned_copy_count() - copies, 6, "{id}");
            }
        }
    }
}

#[test]
fn records_retained_bytes_and_aggregate_nodes_are_exact_and_non_target_overflow_refuses_whole() {
    // R: after the known batch (15 records), opaque metadata fills exactly.
    for (extra, accepted) in [(0usize, true), (1, false)] {
        let f = baseline();
        exec(
            &f,
            &format!(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x < {})
             INSERT INTO registry_meta(key, value) SELECT printf('filler-%05d', x), 'v' FROM n",
                MAX_RECORDS - 15 + extra
            ),
        );
        let copies = owned_copy_count();
        let result = capture_unchanged(&f);
        if accepted {
            assert_eq!(result.unwrap().usage().records(), MAX_RECORDS);
        } else {
            assert_refused(result, "records + 1");
            assert_eq!(
                owned_copy_count(),
                copies,
                "the record pass precedes every copy"
            );
        }
    }
    // B: measure every actual dynamic cell, then fill with valid JSON strings
    // and one opaque metadata value to land on the exact boundary.
    for (extra, accepted) in [(0usize, true), (1, false)] {
        let f = baseline();
        let (_, used, _) = independent_usage(&sql_tables(&f.ledger().lock().unwrap()));
        // Empty opaque origin/recorded_at text: each filler document is then
        // the last non-empty cell of its row, so the overflowing cell is JSON.
        let per_row_other = 0;
        let full_document = MAX_JSON_UTF8_BYTES;
        let mut remaining = MAX_RETAINED_UTF8_BYTES - used;
        let mut documents = Vec::new();
        while remaining > full_document + per_row_other + 4096 {
            documents.push(full_document);
            remaining -= full_document + per_row_other;
        }
        let meta_value = 10 + extra;
        let meta_key = 1;
        let last = remaining - per_row_other - meta_key - 10;
        assert!((2..=full_document).contains(&last));
        documents.push(last);
        {
            let conn = f.ledger().lock().unwrap();
            for length in &documents {
                let document = format!("\"{}\"", "a".repeat(length - 2));
                conn.execute("INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('', ?1, '')", [document]).unwrap();
            }
            conn.execute(
                "INSERT INTO registry_meta VALUES ('k', ?1)",
                ["v".repeat(meta_value)],
            )
            .unwrap();
        }
        let copies = owned_copy_count();
        let result = capture_unchanged(&f);
        // Six baseline documents precede the fillers in the fixed table order.
        if accepted {
            assert_eq!(
                result.unwrap().usage().retained_utf8_bytes(),
                MAX_RETAINED_UTF8_BYTES
            );
            assert_eq!(owned_copy_count() - copies, 6 + documents.len());
        } else {
            assert_refused(result, "retained bytes + 1");
            // The overflowing document is refused on remaining B before the
            // carrier parses or copies it.
            assert_eq!(owned_copy_count() - copies, 6 + documents.len() - 1);
        }
    }
    // J: non-target conflict arrays, each within every single-document limit.
    for (extra, accepted) in [(0usize, true), (1, false)] {
        let f = baseline();
        let (_, _, used) = independent_usage(&sql_tables(&f.ledger().lock().unwrap()));
        let mut remaining = MAX_AGGREGATE_JSON_NODES - used + extra;
        {
            let conn = f.ledger().lock().unwrap();
            while remaining > 0 {
                let nodes = remaining.min(65_536);
                let document = format!("[{}]", vec!["0"; nodes - 1].join(","));
                conn.execute("INSERT INTO registry_conflicts(origin_registry_id, detail_json, recorded_at) VALUES ('o', ?1, 't')", [document]).unwrap();
                remaining -= nodes;
            }
        }
        let result = capture_unchanged(&f);
        if accepted {
            assert_eq!(
                result.unwrap().usage().json_nodes(),
                MAX_AGGREGATE_JSON_NODES
            );
        } else {
            assert_refused(result, "aggregate nodes + 1");
        }
    }
}

// ------------------------------------------------------------ isolation

#[test]
fn nonempty_alpha_and_confirmation_tables_stay_unread_and_unchanged() {
    let f = baseline();
    let expected = captured_tables(&capture_unchanged(&f).unwrap());
    exec(
        &f,
        "
        PRAGMA ignore_check_constraints=ON; PRAGMA foreign_keys=OFF;
        INSERT INTO alpha_family_budgets VALUES ('unseen-family', X'FF', 'not json', 1.5);
        INSERT INTO confirmation_conflicts VALUES ('zz', X'00', 2.5);
        PRAGMA foreign_keys=ON; PRAGMA ignore_check_constraints=OFF;
    ",
    );
    let capture = capture_unchanged(&f).unwrap();
    assert_eq!(captured_tables(&capture), expected);
}

#[test]
fn a_copied_same_id_registry_yields_the_same_historical_shape_only() {
    let f = baseline();
    exec(&f, "PRAGMA wal_checkpoint(TRUNCATE);");
    let copy = f.root.join("copied-registry");
    std::fs::create_dir(&copy).unwrap();
    std::fs::copy(
        f.registry.join(REGISTRY_FILE_NAME),
        copy.join(REGISTRY_FILE_NAME),
    )
    .unwrap();
    let copied = TrialLedger::open(&copy, &f.workspace).unwrap();
    assert_eq!(copied.registry_id(), f.ledger().registry_id());
    let original = f.ledger().capture_original_trial_rows().unwrap();
    let duplicate = copied.capture_original_trial_rows().unwrap();
    assert_eq!(captured_tables(&original), captured_tables(&duplicate));
    assert_eq!(duplicate.registry_id(), original.registry_id());
    drop(duplicate);
    drop(copied);
}

#[test]
fn refusals_release_the_mutex_and_the_handle_keeps_working() {
    let f = baseline();
    exec(
        &f,
        "INSERT INTO registry_migrations(version) VALUES ('0099_future');",
    );
    for _ in 0..2 {
        assert_refused(capture_unchanged(&f), "repeatable refusal");
    }
    // The same handle still writes through its unchanged original producer.
    register(&f, "cases", "v1-market-full");
    assert_reusable(&f);
    let g = baseline();
    let registered = capture_unchanged(&g).unwrap();
    register(&g, "cases", "v1-market-full");
    assert_eq!(
        capture_unchanged(&g).unwrap().usage().records(),
        registered.usage().records() + 5
    );
}

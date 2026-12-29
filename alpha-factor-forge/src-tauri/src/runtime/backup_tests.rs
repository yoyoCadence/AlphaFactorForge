use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rusqlite::types::Value;
use serde_json::json;

use super::*;
use crate::db::ownership::HolderKind;
use crate::market::provenance::{record_raw, RawObservation};
use crate::research::history;
use crate::research::trial_ledger::REGISTRY_FILE_NAME;
use crate::runtime::{open_workspace, Workspace};
use crate::test_dir::TestDir;
use alpha_factor_forge::discovery_core::market_foundation::SeriesRole;

/// A workspace that is open, as while the desktop runs, with one of
/// everything a backup must carry. The folder of the backups lies beside it.
struct Fixture {
    workspace: Workspace,
    dir: TestDir,
    out: TestDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = TestDir::new("backup");
        let workspace = open(&dir);
        let store = ArtifactStore::in_data_dir(&dir);
        {
            let conn = workspace.db.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO datasets
                     (exchange, symbol, interval, start_time, end_time, source, dataset_hash)
                 VALUES ('binance', 'BTCUSDT', '1d', 0, 1, 'import', 'hash');",
            )
            .unwrap();
            let result = store.put("candidate-result-v1", b"{\"a\":1}").unwrap();
            history::insert_artifact(&conn, &result).unwrap();
            let observation = RawObservation {
                instrument_id: "crypto:binance:BTCUSDT".into(),
                interval: "1d".into(),
                source: "binance-archive".into(),
                role: SeriesRole::Primary,
                request_scope: json!({}),
                retrieved_at: "2026-01-02T00:00:00Z".into(),
                available_at: None,
                accepted: false,
                rejection_reason: Some("test".into()),
                revision_of: None,
                media_type: "text/csv".into(),
            };
            record_raw(&conn, &store, &observation, b"raw").unwrap();
        }
        let out = TestDir::new("backup-out");
        Self {
            workspace,
            dir,
            out,
        }
    }

    fn backup(&self, name: &str) -> (PathBuf, AppResult<Manifest>) {
        let out = self.out.join(name);
        let result = create(&self.dir, &out);
        (out, result)
    }

    fn registry_file(&self) -> PathBuf {
        registry_dir(&self.dir).unwrap().join(REGISTRY_FILE_NAME)
    }
}

fn open(dir: &Path) -> Workspace {
    open_workspace(&dir.join(db::DB_FILE_NAME), HolderKind::DesktopEmbedded).unwrap()
}

fn text(error: AppResult<Manifest>) -> String {
    error.unwrap_err().to_string()
}

/// Every row of every table.
fn dump(conn: &Connection) -> BTreeMap<String, Vec<Vec<Value>>> {
    let mut tables = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap();
    let names: Vec<String> = tables
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    names
        .into_iter()
        .map(|name| {
            let mut all = conn.prepare(&format!("SELECT * FROM {name}")).unwrap();
            let columns = all.column_count();
            let rows = all
                .query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (name, rows)
        })
        .collect()
}

#[test]
fn a_backup_of_an_open_workspace_is_complete_and_holds_no_secret() {
    let f = Fixture::new();
    for name in [
        control_api::TOKEN_FILE_NAME,
        control_api::MANIFEST_FILE_NAME,
        host::SERVICE_LOG_FILE_NAME,
        "notes.txt",
    ] {
        fs::write(f.dir.join(name), "do-not-copy").unwrap();
    }
    fs::create_dir_all(f.dir.join("webview/cache")).unwrap();
    // The copy from before an upgrade is of no use beside the current database.
    fs::create_dir(f.dir.join("backups")).unwrap();
    for name in ["0010_b.20260201-000000.sqlite3", "mine.sqlite3"] {
        fs::write(f.dir.join("backups").join(name), "do-not-copy").unwrap();
    }
    fs::write(f.dir.join("webview/cache/1"), "do-not-copy").unwrap();
    let orphan = ArtifactStore::in_data_dir(&f.dir)
        .put("x", b"orphan")
        .unwrap();

    let (out, made) = f.backup("one");
    let made = made.unwrap();
    assert_eq!(verify(&out).unwrap(), made);
    assert_eq!(made.workspace_id, f.workspace.workspace_id);
    assert_eq!(made.counts["datasets"], 1);
    assert!(made.trial_registry_id.is_some());
    assert_eq!(
        made.not_included,
        [
            format!("artifacts/{}", orphan.relative_path),
            "backups/mine.sqlite3".into(),
            "notes.txt".into(),
            "webview/".into()
        ]
    );

    let files = files_under(&out).unwrap();
    let documents = files.iter().filter(|path| path.starts_with("artifacts/"));
    assert_eq!(documents.count(), 2, "{files:?}");
    assert_eq!(files.len(), 5, "{files:?}");
    for path in &files {
        let bytes = fs::read(out.join(path)).unwrap();
        assert!(
            !bytes.windows(11).any(|part| part == b"do-not-copy"),
            "{path}"
        );
    }
    let copy = open_read_only(&out.join(DATABASE)).unwrap();
    assert_eq!(dump(&copy), dump(&f.workspace.db.lock().unwrap()));
    // Nothing else is left behind, not even by the check.
    assert_eq!(files_under(&f.out).unwrap().len(), files.len());
}

#[test]
fn a_workspace_that_nobody_holds_can_be_backed_up() {
    let f = Fixture::new();
    let Fixture {
        workspace,
        dir,
        out,
    } = f;
    let before = dump(&workspace.db.lock().unwrap());
    drop(workspace);
    create(&dir, &out.join("closed")).unwrap();
    let copy = open_read_only(&out.join("closed").join(DATABASE)).unwrap();
    // Only the lease changed when the owner left.
    let after = dump(&copy);
    for (table, rows) in before {
        if table != "workspace_ownership" {
            assert_eq!(after[&table], rows, "{table}");
        }
    }
}

#[test]
fn each_changed_missing_or_extra_file_is_named() {
    let f = Fixture::new();
    let (out, made) = f.backup("one");
    made.unwrap();
    for path in files_under(&out).unwrap() {
        let file = out.join(&path);
        let good = fs::read(&file).unwrap();
        for index in [0, good.len() / 2, good.len() - 1] {
            let mut bad = good.clone();
            bad[index] ^= 1;
            fs::write(&file, bad).unwrap();
            let error = text(verify(&out));
            assert!(error.contains(&path), "{path} at {index}: {error}");
        }
        fs::remove_file(&file).unwrap();
        let error = text(verify(&out));
        assert!(error.contains(&path), "{path} missing: {error}");
        fs::write(&file, good).unwrap();
        verify(&out).unwrap();
    }
    for extra in ["workspace.sqlite3-journal", "artifacts/new/x.json"] {
        let file = out.join(extra);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"x").unwrap();
        let error = text(verify(&out));
        assert!(error.contains(extra), "{error}");
        fs::remove_file(&file).unwrap();
    }
    verify(&out).unwrap();
}

#[test]
fn an_unfinished_backup_never_passes_the_check() {
    let f = Fixture::new();
    let (out, made) = f.backup("one");
    made.unwrap();
    let manifest = fs::read(out.join(MANIFEST)).unwrap();
    for length in (0..manifest.len()).step_by(97).chain([manifest.len() - 1]) {
        fs::write(out.join(MANIFEST), &manifest[..length]).unwrap();
        assert!(text(verify(&out)).contains(MANIFEST), "{length} bytes");
    }
    fs::remove_file(out.join(MANIFEST)).unwrap();
    assert!(text(verify(&out)).contains("not a finished backup"));
}

#[test]
fn another_format_or_a_newer_database_is_refused_as_such() {
    let f = Fixture::new();
    let (out, made) = f.backup("one");
    let made = made.unwrap();
    let reseal = |manifest: &Manifest| {
        fs::write(out.join(MANIFEST), seal(manifest.clone()).unwrap()).unwrap();
    };
    let mut other = made.clone();
    other.version = "workspace-backup-v2".into();
    reseal(&other);
    assert!(text(verify(&out)).contains("\"workspace-backup-v2\""));

    let database = out.join(DATABASE);
    Connection::open(&database)
        .unwrap()
        .execute_batch("INSERT INTO schema_migrations (version) VALUES ('9999_later')")
        .unwrap();
    let mut newer = made.clone();
    newer
        .files
        .insert(DATABASE.into(), describe(&database).unwrap());
    reseal(&newer);
    assert!(matches!(verify(&out), Err(AppError::SchemaTooNew(_))));

    let conn = f.workspace.db.lock().unwrap();
    conn.execute_batch("INSERT INTO schema_migrations (version) VALUES ('9999_later')")
        .unwrap();
    drop(conn);
    let (out, refused) = f.backup("two");
    assert!(matches!(refused, Err(AppError::SchemaTooNew(_))));
    assert!(!out.exists());
}

/// Seals a backup that carries less than its database needs, as a faulty
/// writer would.
#[test]
fn the_check_does_not_trust_the_writer() {
    let f = Fixture::new();
    let (out, made) = f.backup("one");
    let made = made.unwrap();
    let database = out.join(DATABASE);
    let good = fs::read(&database).unwrap();
    let mut wiped = good.clone();
    wiped[good.len() / 2 / 4096 * 4096..][..4096].fill(0);
    fs::write(&database, wiped).unwrap();
    let mut damaged = made.clone();
    damaged
        .files
        .insert(DATABASE.into(), describe(&database).unwrap());
    fs::write(out.join(MANIFEST), seal(damaged).unwrap()).unwrap();
    assert!(text(verify(&out)).contains("the database itself is damaged"));
    fs::write(&database, good).unwrap();

    for (path, expected) in [
        (LEDGER.to_string(), "not the ledger of this workspace"),
        (
            made.files
                .keys()
                .find(|p| p.starts_with("artifacts/"))
                .unwrap()
                .clone(),
            "which the backup lacks",
        ),
    ] {
        let mut less = made.clone();
        less.files.remove(&path);
        let bytes = fs::read(out.join(&path)).unwrap();
        fs::remove_file(out.join(&path)).unwrap();
        for registry in [made.trial_registry_id.clone(), None] {
            less.trial_registry_id = registry;
            fs::write(out.join(MANIFEST), seal(less.clone()).unwrap()).unwrap();
            assert!(text(verify(&out)).contains(expected), "{path}");
            if path != LEDGER {
                break;
            }
        }
        fs::write(out.join(&path), bytes).unwrap();
    }

    let mut other = made.clone();
    other.trial_registry_id = Some("0".repeat(32));
    fs::write(out.join(MANIFEST), seal(other).unwrap()).unwrap();
    assert!(text(verify(&out)).contains("not the ledger of this workspace"));
}

#[test]
fn a_missing_or_changed_document_stops_the_backup_and_leaves_nothing() {
    let f = Fixture::new();
    let store = ArtifactStore::in_data_dir(&f.dir);
    let document = store.put("candidate-result-v1", b"{\"a\":1}").unwrap();
    let path = store.path_of(&document.relative_path).unwrap();
    fs::write(&path, b"{\"a\":2}").unwrap();
    let (_, changed) = f.backup("one");
    assert!(text(changed).contains(&document.sha256));
    fs::remove_file(&path).unwrap();
    let (_, missing) = f.backup("one");
    assert!(text(missing).contains(&document.sha256));
    assert_eq!(fs::read_dir(&*f.out).unwrap().count(), 0);
}

/// Only the check that ends each backup can see this.
#[test]
fn a_damaged_database_is_not_reported_as_backed_up() {
    let f = Fixture::new();
    let conn = f.workspace.db.lock().unwrap();
    conn.execute_batch(
        "PRAGMA writable_schema = ON;
         UPDATE sqlite_schema
         SET sql = replace(sql, 'available_at        TEXT,', 'available_at TEXT NOT NULL,')
         WHERE name = 'market_provenance';",
    )
    .unwrap();
    drop(conn);
    let (_, refused) = f.backup("one");
    assert!(text(refused).contains("the database itself is damaged"));
    assert_eq!(fs::read_dir(&*f.out).unwrap().count(), 0);
}

#[test]
fn two_descriptions_of_one_document_stop_the_backup() {
    let f = Fixture::new();
    let conn = f.workspace.db.lock().unwrap();
    conn.execute_batch(
        "INSERT INTO research_artifacts (sha256, kind, byte_len, relative_path)
         SELECT 'other', 'x', 1, raw_artifact_path FROM market_provenance;",
    )
    .unwrap();
    drop(conn);
    assert!(text(f.backup("one").1).contains("in two ways"));
}

#[test]
fn only_a_new_folder_outside_the_sources_is_accepted() {
    let f = Fixture::new();
    let registry = registry_dir(&f.dir).unwrap();
    let before = files_under(&f.dir).unwrap();
    fs::create_dir(f.out.join("used")).unwrap();
    fs::create_dir(f.out.join("again.partial")).unwrap();
    fs::write(f.out.join("again.partial").join("mine.txt"), "keep").unwrap();
    for (out, expected) in [
        (f.out.join("used"), "already exists"),
        (f.out.join("again"), "left over from an interrupted backup"),
        (f.out.join("no/such/parent"), "no/such"),
        (f.dir.join("inside"), "is inside"),
        (f.dir.join("artifacts/inside"), "is inside"),
        (registry.join("inside"), "is inside"),
        (f.out.join(".."), "does not name a new folder"),
    ] {
        let error = text(create(&f.dir, &out));
        let error = error.replace('\\', "/");
        assert!(error.contains(expected), "{}: {error}", out.display());
    }
    assert!(f.out.join("again.partial").join("mine.txt").exists());
    assert_eq!(files_under(&f.dir).unwrap(), before);
    let empty = TestDir::new("backup-empty");
    assert!(text(create(&empty, &f.out.join("new"))).contains("no workspace"));
    assert_eq!(files_under(&empty).unwrap(), Vec::<String>::new());
}

#[test]
fn a_ledger_that_is_missing_or_behind_stops_the_backup() {
    let f = Fixture::new();
    let conn = f.workspace.db.lock().unwrap();
    let mut binding = read_workspace_binding(&conn).unwrap().unwrap();
    binding.seq += 1;
    binding.chain_head = "0".repeat(64);
    crate::research::trial_ledger::write_workspace_binding(&conn, &binding).unwrap();
    drop(conn);
    let (_, behind) = f.backup("behind");
    assert!(text(behind).contains("the trial ledger cannot be backed up: registry_"));

    let registry = f.registry_file();
    let Fixture {
        workspace,
        dir,
        out,
    } = f;
    drop(workspace);
    fs::remove_file(registry).unwrap();
    let error = text(create(&dir, &out.join("missing")));
    assert!(error.contains("registry_missing"), "{error}");
    assert_eq!(fs::read_dir(&*out).unwrap().count(), 0);
}

/// One more trial in the ledger that belongs to `dir`.
fn count_a_trial(dir: &Path, key: &str) {
    register(dir, key, None);
}

/// A trial of a market family, which is judged by `tests` tests. The same key
/// with more tests adds no trial and raises the number.
fn judge_a_family(dir: &Path, tests: u64) {
    register(dir, "family", Some(tests));
}

fn register(dir: &Path, key: &str, family_tests: Option<u64>) {
    use crate::research::trial_ledger::{TrialBatchInput, TrialEventInput, TrialKind, TrialOrigin};
    let ledger = TrialLedger::open(&registry_dir(dir).unwrap(), dir).unwrap();
    let in_family = |value: &str| family_tests.map(|_| value.to_string());
    let event = TrialEventInput {
        kind: family_tests.map_or(TrialKind::Legacy, |_| TrialKind::Variant),
        origin: match family_tests {
            None => TrialOrigin::Legacy {
                attempt_key: key.into(),
            },
            Some(_) => TrialOrigin::Request {
                request_id: key.into(),
                candidate_index: 0,
            },
        },
        hypothesis_hash: None,
        strategy_hash: Some("strategy".into()),
        dataset_hash: Some("dataset".into()),
        snapshot_id: in_family("snapshot"),
        split_hash: in_family("split"),
        seeds_hash: in_family("seeds"),
        engine_fingerprint_hash: Some("engine".into()),
        benchmark_id: None,
        benchmark_params_hash: None,
        reproduction_of: None,
        benchmark_evidence: None,
    };
    ledger
        .register_batch(&TrialBatchInput {
            workspace_id: key.into(),
            instrument_id: in_family("crypto:binance:BTCUSDT"),
            tests_per_trial: family_tests.unwrap_or(1),
            events: vec![event],
        })
        .unwrap();
}

/// How many trials the workspace in `dir` counts. Opens it as the desktop does.
fn trials(dir: &Path) -> u64 {
    let workspace = open(dir);
    let conn = workspace.db.lock().unwrap();
    read_workspace_binding(&conn).unwrap().unwrap().seq
}

/// Each test folder has a ledger of its own, so another folder is another
/// computer here.
#[test]
fn a_restored_workspace_is_the_same_and_opens_on_another_computer() {
    let f = Fixture::new();
    count_a_trial(&f.dir, "first");
    let (from, made) = f.backup("one");
    made.unwrap();
    count_a_trial(&f.dir, "not in the backup");

    let there =
        TestDir::at(std::env::temp_dir().join(format!("aff-backup-there-{}", std::process::id())));
    let restored = restore(&from, &there).unwrap();
    let added = restored.trials.as_ref().unwrap();
    assert_eq!((added.added_events, added.skipped_events), (1, 0));
    assert!(restored
        .to_string()
        .contains("added to the ledger of this computer: 1"));
    assert!(!restored.to_string().contains("contradictions"));
    let mut expected: Vec<String> = restored.manifest.files.keys().cloned().collect();
    expected.retain(|path| path.starts_with("artifacts/"));
    expected.insert(0, db::DB_FILE_NAME.into());
    expected.push(lease::LOCK_FILE_NAME.into());
    assert_eq!(files_under(&there).unwrap(), expected);
    let copy = open_read_only(&there.join(db::DB_FILE_NAME)).unwrap();
    assert_eq!(dump(&copy), dump(&f.workspace.db.lock().unwrap()));
    drop(copy);
    assert_eq!(trials(&there), 1);
    assert!(
        left_out(&there, &BTreeMap::new()).unwrap().len() == 2,
        "documents only"
    );

    // Trials of this computer stay counted, and those of the backup are not
    // counted twice.
    count_a_trial(&there, "here");
    clear(&there).unwrap();
    let mut again = restore(&from, &there).unwrap();
    let added = again.trials.as_mut().unwrap();
    assert_eq!((added.added_events, added.skipped_events), (0, 1));
    added.conflicts = 3;
    assert!(again
        .to_string()
        .contains("contradictions with that ledger: 3"));
    assert_eq!(trials(&there), 2);
    // A computer with a ledger of its own.
    clear(&there).unwrap();
    fs::remove_dir_all(registry_dir(&there).unwrap()).unwrap();
    count_a_trial(&there, "of another workspace");
    let added = restore(&from, &there).unwrap().trials.unwrap();
    assert_eq!((added.added_events, added.skipped_events), (1, 0));
    assert_eq!(trials(&there), 2);
    // A backup can be made of it again.
    create(&there, &f.out.join("of the copy")).unwrap();
    verify(&from).unwrap();
}

#[test]
fn a_restore_overwrites_nothing_and_leaves_nothing_behind_when_it_fails() {
    let f = Fixture::new();
    let (from, made) = f.backup("one");
    let made = made.unwrap();
    let refused = |dir: &Path| restore(&from, dir).err().unwrap().to_string();
    assert!(refused(&f.dir).contains("is not empty"));
    assert!(refused(&from.join("inside")).contains("into itself"));
    verify(&from).unwrap();

    let empty = TestDir::new("backup-empty");
    let new = f.out.join("new");
    let mut wrong = made.clone();
    let path = made.files.keys().next().unwrap();
    wrong.files.get_mut(path).unwrap().byte_len += 1;
    fs::create_dir(&new).unwrap();
    let error = restore_into(&from, &wrong, &new).err().unwrap().to_string();
    assert!(error.contains("changed while it was copied"), "{error}");
    fs::remove_dir(&new).unwrap(); // which only an empty folder allows

    // Another program was faster. Its files stay.
    let held = lease::try_lock_workspace(&empty).unwrap();
    assert!(restore(&from, &empty).is_err());
    assert_eq!(files_under(&empty).unwrap(), [lease::LOCK_FILE_NAME]);
    drop(held);
    fs::remove_file(empty.join(lease::LOCK_FILE_NAME)).unwrap();

    // The ledger in this backup is older than its workspace.
    let ledger = fs::read(from.join(LEDGER)).unwrap();
    count_a_trial(&f.dir, "later");
    let Fixture {
        workspace,
        dir,
        out,
    } = f;
    drop(workspace);
    assert_eq!(trials(&dir), 1);
    let from = out.join("two");
    let mut stale = create(&dir, &from).unwrap();
    fs::write(from.join(LEDGER), ledger).unwrap();
    stale
        .files
        .insert(LEDGER.into(), describe(&from.join(LEDGER)).unwrap());
    fs::write(from.join(MANIFEST), seal(stale).unwrap()).unwrap();
    for target in [&*empty, &new] {
        let error = restore(&from, target).err().unwrap().to_string();
        assert!(error.contains("trials of the backup: registry_"), "{error}");
    }
    assert_eq!(fs::read_dir(&*empty).unwrap().count(), 0);
    assert!(!new.exists());

    fs::write(from.join(DATABASE), b"damaged").unwrap();
    let error = restore(&from, &empty).err().unwrap().to_string();
    assert!(error.contains("workspace.sqlite3 was changed"), "{error}");
}

/// A workspace from before the trial ledger, on a computer that has none.
#[test]
fn an_older_database_without_a_ledger_can_be_backed_up() {
    let dir = TestDir::new("backup-old");
    let out = TestDir::new("backup-old-out");
    let conn = db::open_at(&dir.join(db::DB_FILE_NAME)).unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys = OFF;
         DROP TABLE market_snapshot_sources; DROP TABLE market_quality_events;
         DROP TABLE market_snapshots; DROP TABLE market_provenance;
         DROP TABLE research_attempts; DROP TABLE research_artifacts;
         DELETE FROM schema_migrations WHERE version > '0007';",
    )
    .unwrap();
    let made = create(&dir, &out.join("old")).unwrap();
    assert_eq!(made.trial_registry_id, None);
    assert_eq!(made.schema_version, "0006_request_effects");
    assert_eq!(made.files.len(), 1);
    assert!(made.to_string().contains("trial ledger: not used yet"));
    let there = out.join("there");
    assert!(restore(&out.join("old"), &there).unwrap().trials.is_none());
    assert!(!registry_dir(&there).unwrap().exists());
}

/// The way back to the build from before an upgrade, as the README describes it.
/// The trials counted since then stay counted.
#[test]
fn the_copy_from_before_an_upgrade_can_be_put_back() {
    let dir = TestDir::new("backup-back");
    let database = dir.join(db::DB_FILE_NAME);
    drop(open(&dir));
    let conn = Connection::open(&database).unwrap();
    conn.execute_batch(
        "ALTER TABLE strategy_def DROP COLUMN hidden;
         CREATE INDEX idx_candles_dataset_ts ON candles(dataset_id, timestamp);
         DELETE FROM schema_migrations WHERE version LIKE '0011%';
         INSERT INTO app_settings (key, value_json) VALUES ('before', '1');",
    )
    .unwrap();
    let before = dump(&conn);
    drop(conn);

    drop(open(&dir)); // the upgrade
    count_a_trial(&dir, "after-the-upgrade");
    let counted = trials(&dir);
    let work = Connection::open(&database).unwrap();
    work.execute_batch("DELETE FROM app_settings WHERE key = 'before'")
        .unwrap();
    drop(work);

    let copies: Vec<PathBuf> = fs::read_dir(dir.join(copies::COPIES_DIR))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    for suffix in ["", "-wal", "-shm"] {
        let file = dir.join(format!("{}{suffix}", db::DB_FILE_NAME));
        if file.exists() {
            fs::remove_file(file).unwrap();
        }
    }
    fs::copy(&copies[0], &database).unwrap();

    assert_eq!(dump(&open_read_only(&database).unwrap()), before);
    assert_eq!(trials(&dir), counted, "no trial is forgotten");
}

#[test]
fn a_backup_during_writes_is_one_moment() {
    let f = Fixture::new();
    let stop = Arc::new(AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (stop, db) = (stop.clone(), f.workspace.db.clone());
        move || {
            let mut pairs = 0;
            while !stop.load(Ordering::SeqCst) {
                let mut conn = db.lock().unwrap();
                let tx = conn.transaction().unwrap();
                for side in ["a", "b"] {
                    tx.execute(
                        "INSERT INTO app_settings (key, value_json) VALUES (?1, '1')",
                        [format!("{side}-{pairs}")],
                    )
                    .unwrap();
                }
                tx.commit().unwrap();
                pairs += 1;
            }
            pairs
        }
    });
    let mut seen = Vec::new();
    for name in ["1", "2", "3", "4"] {
        let (out, made) = f.backup(name);
        made.unwrap();
        let count = |side: &str| -> i64 {
            open_read_only(&out.join(DATABASE))
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM app_settings WHERE key LIKE ?1",
                    [format!("{side}-%")],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert_eq!(count("a"), count("b"));
        seen.push(count("a"));
    }
    stop.store(true, Ordering::SeqCst);
    let pairs = writer.join().unwrap();
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{seen:?}");
    assert!(seen[3] <= pairs, "{seen:?} of {pairs}");
}

#[test]
fn folders_are_given_once_and_by_name() {
    let parse = |args: &[&str]| parse_dirs(args, ["--out", "--data-dir"]);
    let path = |text: &str| Some(PathBuf::from(text));
    assert_eq!(parse(&[]).unwrap(), [None, None]);
    assert_eq!(
        parse(&["--data-dir=w", "--out", "b=c"]).unwrap(),
        [path("b=c"), path("w")]
    );
    for (args, expected) in [
        (vec!["--out"], "--out needs a folder"),
        (vec!["--out="], "--out needs a folder"),
        (vec!["--out", "--data-dir"], "--out needs a folder"),
        (vec!["--out=a", "--out=b"], "--out is given twice"),
        (vec!["--to=a"], "unexpected argument: --to=a"),
        (vec!["a"], "unexpected argument: a"),
    ] {
        assert_eq!(parse(&args).unwrap_err(), expected);
    }
}

#[test]
fn long_lists_are_cut_with_their_number() {
    let lines: Vec<String> = (0..12).map(|i| format!("f{i}")).collect();
    assert_eq!(shorten(&lines[..2]), "f0; f1");
    assert!(shorten(&lines).ends_with("f9; and 2 more"));
}

/// A system restore or a sync tool can put an older ledger back, and then the
/// workspace no longer opens. A damaged ledger is named, never replaced.
#[test]
fn a_ledger_that_was_put_back_gets_its_trials_again() {
    let f = Fixture::new();
    count_a_trial(&f.dir, "first");
    let Fixture {
        workspace,
        dir,
        out,
    } = f;
    drop(workspace);
    let registry = registry_dir(&dir).unwrap();
    let ledger = registry.join(REGISTRY_FILE_NAME);
    let replace_ledger = |bytes: &[u8]| {
        for file in files_under(&registry).unwrap() {
            fs::remove_file(registry.join(file)).unwrap();
        }
        fs::write(&ledger, bytes).unwrap();
    };
    let refused = |reason: &str| {
        let database = dir.join(db::DB_FILE_NAME);
        let error = open_workspace(&database, HolderKind::DesktopEmbedded).err();
        assert_eq!(error.unwrap().to_string(), reason);
    };

    // The same trials, but one was judged by fewer tests then.
    judge_a_family(&dir, 1);
    assert_eq!(trials(&dir), 2);
    let older = fs::read(&ledger).unwrap();
    judge_a_family(&dir, 2);
    assert_eq!(trials(&dir), 2);
    create(&dir, &out.join("more tests")).unwrap();
    replace_ledger(&older);
    refused("registry_evidence_rolled_back");
    clear(&dir).unwrap();
    restore(&out.join("more tests"), &dir).unwrap();
    assert_eq!(trials(&dir), 2);

    let older = fs::read(&ledger).unwrap();
    count_a_trial(&dir, "second");
    assert_eq!(trials(&dir), 3);
    let from = out.join("backup");
    create(&dir, &from).unwrap();
    replace_ledger(&older);
    refused("registry_rolled_back");
    clear(&dir).unwrap();
    let added = restore(&from, &dir).unwrap().trials.unwrap();
    assert_eq!((added.added_events, added.skipped_events), (1, 2));
    assert_eq!(trials(&dir), 3);

    // Put back and then used: the two histories contradict each other, and the
    // contract (§7.3) offers no way to join them.
    clear(&dir).unwrap();
    replace_ledger(&older);
    count_a_trial(&dir, "third");
    let error = restore(&from, &dir).err().unwrap().to_string();
    assert!(error.contains("registry_diverged"), "{error}");
    assert_eq!(fs::read_dir(&*dir).unwrap().count(), 0);

    replace_ledger(b"damaged");
    let error = restore(&from, &dir).err().unwrap().to_string();
    assert!(error.contains(&registry.display().to_string()), "{error}");
    assert_eq!(fs::read(&ledger).unwrap(), b"damaged");
    assert_eq!(fs::read_dir(&*dir).unwrap().count(), 0);
}

use super::*;
use crate::db::{applied_versions, apply_one_migration, open_at, DB_FILE_NAME, MIGRATIONS};
use crate::test_dir::TestDir;

const LAST: usize = MIGRATIONS.len();

/// The database as a build that knew only the first `known` migrations left it,
/// with one row, and still open.
fn left_by_an_older_build(dir: &Path, known: usize) -> Connection {
    let conn = Connection::open(dir.join(DB_FILE_NAME)).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations
             (version TEXT PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
    )
    .unwrap();
    for (version, sql) in &MIGRATIONS[..known] {
        apply_one_migration(&conn, version, sql).unwrap();
    }
    conn.execute(
        "INSERT INTO app_settings (key, value_json) VALUES ('kept', '1')",
        [],
    )
    .unwrap();
    conn
}

fn upgrade(dir: &Path) -> AppResult<Connection> {
    open_at(&dir.join(DB_FILE_NAME))
}

fn versions(conn: &Connection) -> usize {
    applied_versions(conn).unwrap().len()
}

/// How often the row of the older build is there.
fn settings(conn: &Connection) -> i64 {
    let count = "SELECT COUNT(*) FROM app_settings WHERE key = 'kept'";
    conn.query_row(count, [], |row| row.get(0)).unwrap()
}

/// The names in `backups/`, sorted; none if there is no such folder.
fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir.join(COPIES_DIR)).into_iter().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_upgrade_keeps_the_database_as_the_older_build_left_it() {
    let dir = TestDir::new("copies");
    // Open while the upgrade runs, so the row is still in the write-ahead log.
    let older = left_by_an_older_build(&dir, LAST - 1);

    let conn = upgrade(&dir).unwrap();

    assert_eq!((versions(&conn), settings(&conn)), (LAST, 1));
    let kept = names(&dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let (version, _) = parse(&kept[0]).unwrap();
    assert_eq!(version, MIGRATIONS[LAST - 2].0);
    let copy = open_read_only(&dir.join(COPIES_DIR).join(&kept[0])).unwrap();
    assert_eq!((versions(&copy), settings(&copy)), (LAST - 1, 1));

    drop((older, conn));
    upgrade(&dir).unwrap();
    assert_eq!(names(&dir), kept, "nothing to upgrade, nothing to copy");
}

#[test]
fn a_new_workspace_and_one_of_a_newer_build_are_not_copied() {
    let dir = TestDir::new("copies");
    let conn = upgrade(&dir).unwrap();
    assert_eq!(names(&dir), [""; 0]);

    conn.execute_batch(
        "DELETE FROM schema_migrations WHERE version > '0010';
         INSERT INTO schema_migrations (version) VALUES ('9999_future');",
    )
    .unwrap();
    let refused = upgrade(&dir).unwrap_err();
    assert!(matches!(refused, AppError::SchemaTooNew(_)), "{refused}");
    assert_eq!(names(&dir), [""; 0]);
}

#[test]
fn without_a_copy_there_is_no_upgrade() {
    let dir = TestDir::new("copies");
    drop(left_by_an_older_build(&dir, LAST - 1));
    let in_the_way = dir.join(COPIES_DIR);
    fs::write(&in_the_way, "a file, so no folder can be made").unwrap();

    let refused = upgrade(&dir).unwrap_err();

    assert!(
        matches!(refused, AppError::NoCopyBeforeUpgrade(_)),
        "{refused}"
    );
    let message = refused.to_string();
    assert!(message.starts_with("the database was not upgraded"));
    assert!(
        message.contains(&in_the_way.display().to_string()),
        "{message}"
    );
    let database = open_read_only(&dir.join(DB_FILE_NAME)).unwrap();
    assert_eq!((versions(&database), settings(&database)), (LAST - 1, 1));

    drop(database);
    fs::remove_file(&in_the_way).unwrap();
    assert_eq!(versions(&upgrade(&dir).unwrap()), LAST);
}

#[test]
fn a_damaged_database_is_not_upgraded_and_leaves_no_copy() {
    let dir = TestDir::new("copies");
    let conn = left_by_an_older_build(&dir, LAST - 1);
    let page: u64 = conn
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'app_settings'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(conn);
    let file = dir.join(DB_FILE_NAME);
    let mut bytes = fs::read(&file).unwrap();
    let start = (page as usize - 1) * 4096;
    bytes[start..start + 4096].fill(0xAA);
    fs::write(&file, bytes).unwrap();

    let refused = upgrade(&dir).unwrap_err();

    assert!(
        matches!(refused, AppError::NoCopyBeforeUpgrade(_)),
        "{refused}"
    );
    assert_eq!(names(&dir), [""; 0]);
    assert_eq!(
        versions(&open_read_only(&file).unwrap()),
        LAST - 1,
        "not upgraded"
    );
}

/// SQLite can copy this database, but its own check refuses the copy.
#[test]
fn a_copy_that_fails_the_check_is_not_kept() {
    let dir = TestDir::new("copies");
    let conn = left_by_an_older_build(&dir, LAST - 1);
    conn.execute_batch(
        "CREATE TABLE notes (text TEXT);
         INSERT INTO notes VALUES (NULL);
         PRAGMA writable_schema = ON;
         UPDATE sqlite_schema SET sql = 'CREATE TABLE notes (text TEXT NOT NULL)'
         WHERE name = 'notes';",
    )
    .unwrap();
    drop(conn);

    let refused = upgrade(&dir).unwrap_err().to_string();

    assert!(
        refused.contains("the database itself is damaged"),
        "{refused}"
    );
    assert_eq!(names(&dir), [""; 0]);
}

#[test]
fn an_interrupted_copy_is_replaced() {
    let dir = TestDir::new("copies");
    drop(left_by_an_older_build(&dir, LAST - 1));
    fs::create_dir(dir.join(COPIES_DIR)).unwrap();
    for left in [UNFINISHED, "upgrade.partial-journal"] {
        fs::write(dir.join(COPIES_DIR).join(left), "half a copy").unwrap();
    }

    upgrade(&dir).unwrap();

    let kept = names(&dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(is_copy_before_upgrade(&kept[0]));
}

/// Which of `before` are left once `made` is there too.
fn left(before: &[&str], made: &str) -> Vec<String> {
    let dir = TestDir::new("copies");
    let folder = dir.join(COPIES_DIR);
    fs::create_dir(&folder).unwrap();
    for name in before.iter().chain([&made]) {
        fs::write(folder.join(name), "").unwrap();
    }
    forget_older(&folder, made).unwrap();
    names(&dir)
}

#[test]
fn the_copy_and_the_one_before_it_are_kept() {
    let a = "0009_a.20260101-000000.sqlite3";
    let b = "0010_b.20260201-000000.sqlite3";
    let c = "0011_c.20260301-000000.sqlite3";
    assert_eq!(left(&[], a), [a]);
    assert_eq!(left(&[a], b), [a, b]);
    assert_eq!(left(&[a, b], c), [b, c]);

    // An upgrade that stops halfway and is tried again and again.
    let b2 = "0010_b.20260201-000100.sqlite3";
    let b3 = "0010_b.20260201-000200.sqlite3";
    assert_eq!(left(&[a, b], b2), [a, b2]);
    assert_eq!(left(&[a, b2], b3), [a, b3]);

    // Back to the first build, then a new upgrade: its copy has the lowest version.
    let a2 = "0009_a.20260401-000000.sqlite3";
    assert_eq!(left(&[b, c], a2), [a2, c]);
    // A clock that went back does not cost the new copy.
    let c0 = "0011_c.20200101-000000.sqlite3";
    assert_eq!(left(&[a, b], c0), [b, c0]);
}

#[test]
fn files_of_the_user_are_never_removed() {
    let own = [
        "0009_a.sqlite3",
        "0009_a.20260101-000000.sqlite3.zip",
        "0009_a.2026-01-01.sqlite3",
        "before.20260101-000000.sqlite3",
        "my_copy.20260101-000000.sqlite3",
        "notes.txt",
    ];
    for name in own {
        assert!(!is_copy_before_upgrade(name), "{name}");
    }
    let made = "0011_c.20260301-000000.sqlite3";
    let mut expected = own.to_vec();
    expected.push(made);
    expected.sort();
    assert_eq!(left(&own, made), expected);
}

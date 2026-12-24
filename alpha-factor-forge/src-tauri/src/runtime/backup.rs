//! P14 — a workspace backup: one new folder, the check of such a folder, and
//! the way back (docs/plans/workspace-backup-v1.md).
//!
//! `create` only reads the workspace and needs no ownership, so it also works
//! while the desktop or the service holds the workspace open. The order is
//! fixed: database snapshot, then the documents the snapshot names, then the
//! trial ledger. Documents are never deleted and the ledger only grows, so what
//! is taken later always covers what was taken before.
//!
//! The folder gets its final name last, after `verify` has read all of it back.
//! An interrupted backup therefore leaves only a `<name>.partial` folder.
//!
//! `restore` never overwrites: it fills a new or empty folder, and it merges the
//! trial ledger into the one of this user, so no trial is ever forgotten. The
//! database comes last, because a folder with a database is a workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{control_api, host, lease};
use crate::db::{self, runtime_ledger};
use crate::error::{AppError, AppResult};
use crate::research::artifacts::{ArtifactRef, ArtifactStore, ARTIFACTS_DIR_NAME};
use crate::research::sha256_hex;
use crate::research::trial_ledger::{
    read_workspace_binding, BindingCheck, ImportSummary, TrialLedger, REGISTRY_FILE_NAME,
};
use crate::research::trial_ledger_workspace::registry_dir;

pub const BACKUP_VERSION: &str = "workspace-backup-v1";
const DATABASE: &str = "workspace.sqlite3";
const LEDGER: &str = "trial-ledger.jsonl";
const MANIFEST: &str = "manifest.json";
/// How many file names one message lists.
const LISTED: usize = 10;

/// What a person recognises their workspace by.
const COUNTED: [(&str, &str); 5] = [
    ("datasets", "datasets"),
    ("candles", "candles"),
    ("strategies", "strategy_def"),
    ("backtests", "backtest_summary"),
    ("validationRecords", "validation_records"),
];

/// Every table that names a file of the artifact store.
const REFERENCES: [(&str, &str); 2] = [
    (
        "research_artifacts",
        "SELECT relative_path, sha256, byte_len FROM research_artifacts",
    ),
    (
        "market_provenance",
        "SELECT raw_artifact_path, raw_sha256, raw_byte_len FROM market_provenance",
    ),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileEntry {
    pub sha256: String,
    pub byte_len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub version: String,
    pub created_at: String,
    pub app_version: String,
    pub workspace_id: String,
    /// The last migration of the database.
    pub schema_version: String,
    /// `None`: the workspace has never used a trial ledger and none exists here.
    pub trial_registry_id: Option<String>,
    pub counts: BTreeMap<String, i64>,
    /// Every file but the manifest, by its path with `/` separators.
    pub files: BTreeMap<String, FileEntry>,
    /// What was left out of the workspace folder, but for files that are known to
    /// be of no use in a backup. A folder is one entry.
    pub not_included: Vec<String>,
}

/// The manifest file: the manifest, and the checksum of the manifest.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sealed {
    manifest: Manifest,
    manifest_sha256: String,
}

fn fail(message: impl fmt::Display) -> AppError {
    AppError::Other(message.to_string())
}

/// `<path>: <error>`, because an I/O error alone does not name the file.
fn at(path: &Path) -> impl Fn(io::Error) -> AppError + '_ {
    move |error| fail(format!("{}: {error}", path.display()))
}

/// Back up the workspace in `data_dir` into the new folder `out`.
pub fn create(data_dir: &Path, out: &Path) -> AppResult<Manifest> {
    let source = data_dir.join(db::DB_FILE_NAME);
    if !source.is_file() {
        return Err(fail(format!(
            "there is no workspace in {}",
            data_dir.display()
        )));
    }
    let staging = staging_dir(data_dir, out)?;
    fs::create_dir(&staging).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            fail(format!(
                "{} is left over from an interrupted backup; delete it or choose another name",
                staging.display()
            ))
        } else {
            at(&staging)(error)
        }
    })?;
    let result = write_all(data_dir, &source, &staging)
        .and_then(|()| verify(&staging))
        .and_then(|manifest| {
            rename_patiently(&staging, out).map_err(at(out))?;
            Ok(manifest)
        });
    if result.is_err() {
        // Made by this call, so nothing else can be in it.
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// A virus scanner may still hold a new file open, and Windows then refuses to
/// rename the folder for a moment.
fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..50 {
        match fs::rename(from, to) {
            Err(error) if cfg!(windows) && error.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
    fs::rename(from, to)
}

/// `<out>.partial`, once `out` is known to be a usable name: new, and outside
/// the folders it is a copy of.
fn staging_dir(data_dir: &Path, out: &Path) -> AppResult<PathBuf> {
    let name = out
        .file_name()
        .ok_or_else(|| fail(format!("{} does not name a new folder", out.display())))?;
    if out.symlink_metadata().is_ok() {
        return Err(fail(format!(
            "{} already exists; a backup needs a new folder",
            out.display()
        )));
    }
    let parent = match out.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let target = fs::canonicalize(parent).map_err(at(parent))?.join(name);
    for source in [data_dir, &registry_dir(data_dir)?] {
        // A folder that does not exist cannot hold the target.
        if fs::canonicalize(source).is_ok_and(|source| target.starts_with(source)) {
            return Err(fail(format!(
                "{} is inside {}, which it would be a copy of",
                out.display(),
                source.display()
            )));
        }
    }
    let mut staging = name.to_os_string();
    staging.push(".partial");
    Ok(out.with_file_name(staging))
}

fn write_all(data_dir: &Path, source: &Path, staging: &Path) -> AppResult<()> {
    let database = staging.join(DATABASE);
    snapshot(source, &database)?;
    // Everything below describes the snapshot, not the database that may have
    // moved on.
    let conn = open_read_only(&database)?;
    let applied = db::applied_versions(&conn)?;
    db::require_known(&applied)?;

    let store = ArtifactStore::in_data_dir(data_dir);
    let referenced = referenced_documents(&conn)?;
    for (path, reference) in &referenced {
        write_new(&staging.join(path), &store.read(reference)?)?;
    }

    let ledger = open_ledger(data_dir, &conn)?;
    if let Some(ledger) = &ledger {
        let bytes = ledger.export_witnessed_json_lines().map_err(fail)?;
        write_new(&staging.join(LEDGER), &bytes)?;
    }

    let mut counts = BTreeMap::new();
    for (label, table) in COUNTED {
        if has_table(&conn, table)? {
            let count =
                conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            counts.insert(label.to_string(), count);
        }
    }
    let mut files = BTreeMap::new();
    for path in files_under(staging)? {
        let entry = describe(&staging.join(&path))?;
        files.insert(path, entry);
    }
    let manifest = Manifest {
        version: BACKUP_VERSION.into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        workspace_id: runtime_ledger::workspace_id(&conn)?,
        schema_version: applied.last().cloned().unwrap_or_default(),
        trial_registry_id: ledger.map(|ledger| ledger.registry_id().to_string()),
        counts,
        files,
        not_included: left_out(data_dir, &referenced)?,
    };
    write_new(&staging.join(MANIFEST), &seal(manifest)?)
}

/// One consistent state of the database, however busy it is.
fn snapshot(source: &Path, target: &Path) -> AppResult<()> {
    let name = target
        .to_str()
        .ok_or_else(|| fail(format!("{} is not valid Unicode", target.display())))?;
    open_read_only(source)?.execute("VACUUM INTO ?1", [name])?;
    // SQLite does not wait for the disk here.
    let file = OpenOptions::new().write(true).open(target);
    file.and_then(|file| file.sync_all()).map_err(at(target))
}

fn open_read_only(path: &Path) -> AppResult<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(db::BUSY_TIMEOUT)?;
    Ok(conn)
}

fn has_table(conn: &Connection, name: &str) -> AppResult<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?
        .exists([name])?)
}

/// The documents the database names, by their path in the backup. An older
/// database may lack the tables.
fn referenced_documents(conn: &Connection) -> AppResult<BTreeMap<String, ArtifactRef>> {
    let mut found: BTreeMap<String, ArtifactRef> = BTreeMap::new();
    for (table, sql) in REFERENCES {
        if !has_table(conn, table)? {
            continue;
        }
        let mut statement = conn.prepare(sql)?;
        let rows = statement.query_map([], |row| {
            Ok(ArtifactRef {
                kind: String::new(), // not needed to read a document
                relative_path: row.get(0)?,
                sha256: row.get(1)?,
                byte_len: row.get(2)?,
            })
        })?;
        for row in rows {
            let row = row?;
            let path = format!("{ARTIFACTS_DIR_NAME}/{}", row.relative_path);
            if found.get(&path).is_some_and(|other| *other != row) {
                return Err(fail(format!("the database describes {path} in two ways")));
            }
            found.insert(path, row);
        }
    }
    Ok(found)
}

/// The ledger that all workspaces of this user share. It must cover what the
/// snapshot has seen of it: a backup with less could not be restored.
fn open_ledger(data_dir: &Path, snapshot: &Connection) -> AppResult<Option<TrialLedger>> {
    let explain =
        |error: &dyn fmt::Display| fail(format!("the trial ledger cannot be backed up: {error}"));
    let binding = read_workspace_binding(snapshot).map_err(|e| explain(&e))?;
    let dir = registry_dir(data_dir)?;
    if binding.is_none() && !dir.join(REGISTRY_FILE_NAME).exists() {
        return Ok(None);
    }
    let ledger = TrialLedger::open_existing(&dir, data_dir).map_err(|e| explain(&e))?;
    match ledger
        .check_binding(binding.as_ref())
        .map_err(|e| explain(&e))?
    {
        BindingCheck::Current(_) => Ok(Some(ledger)),
        blocked => Err(explain(&blocked.code())),
    }
}

/// What a person may miss later: files the program does not know, and stored
/// documents that nothing in the snapshot names.
fn left_out(data_dir: &Path, referenced: &BTreeMap<String, ArtifactRef>) -> AppResult<Vec<String>> {
    let known = [
        lease::LOCK_FILE_NAME,
        control_api::MANIFEST_FILE_NAME,
        control_api::TOKEN_FILE_NAME,
        host::SERVICE_LOG_FILE_NAME,
        db::DB_FILE_NAME,
    ];
    let of_the_database = ["-wal", "-shm"].map(|suffix| format!("{}{suffix}", db::DB_FILE_NAME));
    let mut found = Vec::new();
    for entry in fs::read_dir(data_dir).map_err(at(data_dir))? {
        let entry = entry.map_err(at(data_dir))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().map_err(at(data_dir))?.is_dir();
        if is_dir && name == ARTIFACTS_DIR_NAME {
            let stored = files_under(&entry.path())?.into_iter();
            let stored = stored.map(|path| format!("{ARTIFACTS_DIR_NAME}/{path}"));
            found.extend(stored.filter(|path| !referenced.contains_key(path)));
        } else if is_dir {
            found.push(format!("{name}/"));
        } else if !known.contains(&name.as_str()) && !of_the_database.contains(&name) {
            found.push(name);
        }
    }
    found.sort();
    Ok(found)
}

/// Every file below `root`, sorted, with `/` separators. Links are listed and
/// not followed.
fn files_under(root: &Path) -> AppResult<Vec<String>> {
    let mut found = Vec::new();
    let mut open = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = open.pop() {
        for entry in fs::read_dir(&dir).map_err(at(&dir))? {
            let entry = entry.map_err(at(&dir))?;
            let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().map_err(at(&dir))?.is_dir() {
                open.push((entry.path(), format!("{path}/")));
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn describe(path: &Path) -> AppResult<FileEntry> {
    let mut file = File::open(path).map_err(at(path))?;
    let mut hasher = Sha256::new();
    let mut byte_len = 0;
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = file.read(&mut buffer).map_err(at(path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        byte_len += read as u64;
    }
    Ok(FileEntry {
        sha256: hex::encode(hasher.finalize()),
        byte_len,
    })
}

fn write_new(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let write = || {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create_new(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    write().map_err(at(path))
}

fn seal(manifest: Manifest) -> AppResult<Vec<u8>> {
    let manifest_sha256 = sha256_hex(&serde_json::to_vec(&manifest)?);
    let mut text = serde_json::to_vec_pretty(&Sealed {
        manifest,
        manifest_sha256,
    })?;
    text.push(b'\n');
    Ok(text)
}

/// The manifest of a backup folder, if it is exactly what `seal` wrote.
fn read_manifest(dir: &Path) -> AppResult<Manifest> {
    let path = dir.join(MANIFEST);
    let bytes = fs::read(&path).map_err(|error| {
        fail(format!(
            "{} is not a finished backup: {MANIFEST} cannot be read: {error}",
            dir.display()
        ))
    })?;
    let altered = || fail(format!("{MANIFEST} was changed after the backup"));
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| altered())?;
    match value["manifest"]["version"].as_str() {
        Some(BACKUP_VERSION) => {}
        Some(other) => {
            return Err(fail(format!(
                "this backup has the format {other:?}; this program reads {BACKUP_VERSION}"
            )))
        }
        None => return Err(altered()),
    }
    let sealed: Sealed = serde_json::from_slice(&bytes).map_err(|_| altered())?;
    if seal(sealed.manifest.clone())? != bytes {
        return Err(altered());
    }
    Ok(sealed.manifest)
}

/// Prove that `dir` is a complete, unchanged backup that this program can use.
/// Reads only.
pub fn verify(dir: &Path) -> AppResult<Manifest> {
    let manifest = read_manifest(dir)?;
    let mut found: BTreeSet<String> = files_under(dir)?.into_iter().collect();
    found.remove(MANIFEST);
    let mut problems = Vec::new();
    for (path, entry) in &manifest.files {
        // Only names that the folder really lists are opened.
        if !found.remove(path) {
            problems.push(format!("{path} is missing"));
            continue;
        }
        match describe(&dir.join(path)) {
            Ok(now) if now == *entry => {}
            Ok(_) => problems.push(format!("{path} was changed after the backup")),
            Err(error) => problems.push(error.to_string()),
        }
    }
    // Not harmless: SQLite would read a journal that lies next to the database.
    let foreign = found
        .iter()
        .map(|path| format!("{path} is not part of the backup"));
    problems.extend(foreign);
    if !problems.is_empty() {
        return Err(fail(format!(
            "the backup is not usable: {}",
            shorten(&problems)
        )));
    }

    let conn = open_read_only(&dir.join(DATABASE))?;
    db::require_known(&db::applied_versions(&conn)?)?;
    let integrity: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(fail(format!("the database itself is damaged: {integrity}")));
    }
    for (path, reference) in referenced_documents(&conn)? {
        if !manifest
            .files
            .get(&path)
            .is_some_and(|entry| entry.sha256 == reference.sha256)
        {
            return Err(fail(format!(
                "the database needs {path}, which the backup lacks"
            )));
        }
    }
    let exported = match manifest.files.contains_key(LEDGER) {
        true => {
            let bytes = fs::read(dir.join(LEDGER)).map_err(at(Path::new(LEDGER)))?;
            Some(TrialLedger::check_witnessed_json_lines(&bytes).map_err(fail)?)
        }
        false => None,
    };
    let needed = read_workspace_binding(&conn).map_err(fail)?;
    if exported != manifest.trial_registry_id
        || needed.is_some_and(|binding| exported.as_ref() != Some(&binding.registry_id))
    {
        return Err(fail(format!(
            "{LEDGER} is not the ledger of this workspace"
        )));
    }
    Ok(manifest)
}

/// Turn the backup `from` into the workspace `data_dir`, which must be new or
/// empty. The trial ledger is merged first: without it, nothing could open the
/// workspace.
pub fn restore(from: &Path, data_dir: &Path) -> AppResult<Restored> {
    let manifest = verify(from)?;
    let existed = data_dir.is_dir();
    fs::create_dir_all(data_dir).map_err(at(data_dir))?;
    let result = restore_into(from, &manifest, data_dir);
    if result.is_err() && !existed {
        // Removes an empty folder only.
        let _ = fs::remove_dir(data_dir);
    }
    result.map(|trials| Restored { manifest, trials })
}

fn restore_into(
    from: &Path,
    manifest: &Manifest,
    data_dir: &Path,
) -> AppResult<Option<ImportSummary>> {
    let inside =
        |dir: &Path| Ok::<_, io::Error>(dir.canonicalize()?.starts_with(from.canonicalize()?));
    if inside(data_dir).map_err(at(data_dir))? {
        return Err(fail("a backup cannot be restored into itself"));
    }
    require_empty(data_dir)?;
    // From here on, a program that starts finds the folder taken. One that was
    // faster has files in it, and they are not ours to clear.
    let _lock = lease::try_lock_workspace(data_dir)?;
    require_empty(data_dir)?;
    let result = fill(from, manifest, data_dir);
    if result.is_err() {
        let _ = clear(data_dir);
    }
    result
}

fn require_empty(dir: &Path) -> AppResult<()> {
    for entry in fs::read_dir(dir).map_err(at(dir))? {
        if entry.map_err(at(dir))?.file_name() != lease::LOCK_FILE_NAME {
            return Err(fail(format!(
                "{} is not empty; move it away, or name another folder with --data-dir",
                dir.display()
            )));
        }
    }
    Ok(())
}

fn clear(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        match path.is_dir() {
            true => fs::remove_dir_all(path)?,
            false => fs::remove_file(path)?,
        }
    }
    Ok(())
}

fn fill(from: &Path, manifest: &Manifest, data_dir: &Path) -> AppResult<Option<ImportSummary>> {
    let staged = data_dir.join(format!("{}.partial", db::DB_FILE_NAME));
    for (path, entry) in &manifest.files {
        let target = match path.as_str() {
            LEDGER => continue,
            DATABASE => staged.clone(),
            document => data_dir.join(document),
        };
        copy_new(&from.join(path), &target)?;
        if describe(&target)? != *entry {
            return Err(fail(format!("{path} changed while it was copied")));
        }
    }

    let mut trials = None;
    if manifest.trial_registry_id.is_some() {
        let registry = registry_dir(data_dir)?;
        let explain = |error: &dyn fmt::Display| {
            fail(format!(
                "the trial ledger in {} cannot take the trials of the backup: {error}",
                registry.display()
            ))
        };
        let bytes = fs::read(from.join(LEDGER)).map_err(at(Path::new(LEDGER)))?;
        let ledger = TrialLedger::open(&registry, data_dir).map_err(|e| explain(&e))?;
        let summary = ledger
            .import_witnessed_json_lines(&bytes)
            .map_err(|e| explain(&e))?;
        // What the next start of the program asks, before it is too late.
        let binding = read_workspace_binding(&open_read_only(&staged)?).map_err(|e| explain(&e))?;
        match ledger
            .check_binding(binding.as_ref())
            .map_err(|e| explain(&e))?
        {
            BindingCheck::Current(_) => trials = Some(summary.alpha.trial),
            blocked => return Err(explain(&blocked.code())),
        }
    }
    let database = data_dir.join(db::DB_FILE_NAME);
    rename_patiently(&staged, &database).map_err(at(&database))?;
    Ok(trials)
}

fn copy_new(from: &Path, to: &Path) -> AppResult<()> {
    let copy = || {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut target = File::create_new(to)?;
        io::copy(&mut File::open(from)?, &mut target)?;
        target.sync_all()
    };
    copy().map_err(at(to))
}

pub struct Restored {
    pub manifest: Manifest,
    /// What the ledger of this computer learned; `None`: the backup has none.
    pub trials: Option<ImportSummary>,
}

impl fmt::Display for Restored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.manifest)?;
        if let Some(trials) = &self.trials {
            write!(
                f,
                "\n  trials added to the ledger of this computer: {}, already there: {}",
                trials.added_events, trials.skipped_events
            )?;
            if trials.conflicts > 0 {
                write!(
                    f,
                    "\n  contradictions with that ledger: {}; the families concerned are blocked",
                    trials.conflicts
                )?;
            }
        }
        Ok(())
    }
}

fn shorten(lines: &[String]) -> String {
    let shown = lines
        .iter()
        .take(LISTED)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    match lines.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown}; and {more} more"),
    }
}

/// `--<flag> <dir>` pairs, each at most once; also `--<flag>=<dir>`.
pub fn parse_dirs<S: AsRef<str>, const N: usize>(
    args: &[S],
    flags: [&str; N],
) -> Result<[Option<PathBuf>; N], String> {
    let mut dirs = [const { None }; N];
    let mut rest = args.iter().map(AsRef::as_ref);
    while let Some(arg) = rest.next() {
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (arg, None),
        };
        let index = flags
            .iter()
            .position(|known| *known == flag)
            .ok_or_else(|| format!("unexpected argument: {arg}"))?;
        let value = value
            .or_else(|| rest.next())
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or_else(|| format!("{flag} needs a folder"))?;
        if dirs[index].replace(PathBuf::from(value)).is_some() {
            return Err(format!("{flag} is given twice"));
        }
    }
    Ok(dirs)
}

impl fmt::Display for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = |label: &str| self.counts.get(label).copied().unwrap_or(0);
        let bytes: u64 = self.files.values().map(|file| file.byte_len).sum();
        writeln!(f, "workspace {} at {}", self.workspace_id, self.created_at)?;
        writeln!(
            f,
            "  datasets: {}, candles: {}, strategies: {}, backtests: {}, validation records: {}",
            count("datasets"),
            count("candles"),
            count("strategies"),
            count("backtests"),
            count("validationRecords"),
        )?;
        write!(
            f,
            "  files: {}, size: {:.1} MB, trial ledger: {}",
            self.files.len(),
            bytes as f64 / 1e6,
            match self.trial_registry_id {
                Some(_) => "included",
                None => "not used yet",
            },
        )?;
        if !self.not_included.is_empty() {
            write!(f, "\n  left out: {}", shorten(&self.not_included))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;

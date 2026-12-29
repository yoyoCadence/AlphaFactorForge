//! P14 — copies of the database file, and the one that is made before an
//! upgrade (docs/plans/workspace-backup-v1.md, S4).
//!
//! An upgrade changes the database in place, and an older build then refuses it.
//! The last state that the older build could open is therefore kept in `backups/`
//! of the workspace first. Without that copy there is no upgrade.
//!
//! Only the database needs a copy: a migration changes nothing else, stored
//! documents are never deleted and the trial ledger only grows.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::time::Duration;

use chrono::NaiveDateTime;
use rusqlite::{Connection, OpenFlags};

use super::BUSY_TIMEOUT;
use crate::error::{AppError, AppResult};

/// Holds the copies, in the workspace folder. Files of other names in it are the
/// user's and stay untouched.
pub(crate) const COPIES_DIR: &str = "backups";
const UNFINISHED: &str = "upgrade.partial";
const TIME: &str = "%Y%m%d-%H%M%S";
const EXTENSION: &str = ".sqlite3";

/// Copy the database of `conn` to `backups/<last migration>.<UTC time>.sqlite3`
/// and check the copy. The one before it is kept too, all older ones go.
pub(super) fn before_upgrade(conn: &Connection, workspace: &Path, version: &str) -> AppResult<()> {
    let dir = workspace.join(COPIES_DIR);
    let unfinished = dir.join(UNFINISHED);
    let made = format!("{version}.{}{EXTENSION}", chrono::Utc::now().format(TIME));
    let copy = || -> AppResult<()> {
        fs::create_dir_all(&dir)?;
        if unfinished.exists() {
            fs::remove_file(&unfinished)?; // an interrupted upgrade left it
        }
        write_copy(conn, &unfinished)?;
        require_intact(&open_read_only(&unfinished)?)?;
        rename_patiently(&unfinished, &dir.join(&made))?;
        // The copy must not lose its name in a power cut that the upgrade survives.
        sync_names(&dir);
        sync_names(workspace);
        Ok(())
    };
    if let Err(error) = copy() {
        let _ = fs::remove_file(&unfinished);
        let size = "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size";
        let bytes: i64 = conn.query_row(size, [], |row| row.get(0)).unwrap_or(0);
        return Err(AppError::NoCopyBeforeUpgrade(format!(
            "{error} (the copy goes to {} and needs up to {} MB)",
            dir.display(),
            bytes / 1_000_000 + 1
        )));
    }
    eprintln!(
        "upgrading the database from {version}; the copy from before is {}",
        dir.join(&made).display()
    );
    if let Err(error) = forget_older(&dir, &made) {
        eprintln!("old copies in {} were not removed: {error}", dir.display());
    }
    Ok(())
}

/// Keep `made` and the newest copy of another version. A second copy of the same
/// version replaces the first, so an upgrade that fails again and again does not
/// push out the state from before its first attempt.
fn forget_older(dir: &Path, made: &str) -> io::Result<()> {
    let Some((version, _)) = parse(made) else {
        return Ok(());
    };
    let mut others = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name != made {
            others.extend(parse(&name).map(|(v, time)| (time, v.to_string(), dir.join(&name))));
        }
    }
    others.sort();
    let previous = others.iter().rposition(|(_, other, _)| other != version);
    for (index, (_, _, path)) in others.iter().enumerate() {
        if Some(index) != previous {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// The version and the time in the name of a copy; `None` for any other name.
fn parse(name: &str) -> Option<(&str, NaiveDateTime)> {
    let (version, time) = name.strip_suffix(EXTENSION)?.rsplit_once('.')?;
    let (number, _) = version.split_once('_')?;
    let numbered = number.len() == 4 && number.bytes().all(|byte| byte.is_ascii_digit());
    let time = NaiveDateTime::parse_from_str(time, TIME).ok()?;
    numbered.then_some((version, time))
}

pub(crate) fn is_copy_before_upgrade(name: &str) -> bool {
    parse(name).is_some()
}

/// One consistent state of the database as the new file `target`, however busy
/// the database is.
pub(crate) fn write_copy(conn: &Connection, target: &Path) -> AppResult<()> {
    let named = |error: io::Error| AppError::Other(format!("{}: {error}", target.display()));
    let name = target.to_str().ok_or_else(|| {
        named(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not valid Unicode",
        ))
    })?;
    conn.execute("VACUUM INTO ?1", [name])?;
    // SQLite does not wait for the disk here.
    let file = OpenOptions::new().write(true).open(target);
    file.and_then(|file| file.sync_all()).map_err(named)
}

pub(crate) fn open_read_only(path: &Path) -> AppResult<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

pub(crate) fn require_intact(conn: &Connection) -> AppResult<()> {
    let found: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if found != "ok" {
        return Err(AppError::Other(format!(
            "the database itself is damaged: {found}"
        )));
    }
    Ok(())
}

/// Write the names in `dir` to the disk. Like SQLite, this ignores a file system
/// that cannot do it, and Windows, which has no such call for a folder.
fn sync_names(dir: &Path) {
    if cfg!(unix) {
        let _ = File::open(dir).and_then(|dir| dir.sync_all());
    }
}

/// A virus scanner may still hold a new file open, and Windows then refuses to
/// rename it, or the folder around it, for a moment.
pub(crate) fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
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

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;

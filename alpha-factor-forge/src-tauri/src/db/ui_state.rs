//! FEAT-UI-STATE-001 — the desktop's remembered workspace layout and drafts.
//!
//! One `app_settings` row holds one JSON object that only the frontend reads.
//! The same table holds the workspace id and the trial registry binding, so
//! callers cannot name a key. The text is stored as given: parsing and writing
//! its numbers again could change them.

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{AppError, AppResult};

const KEY: &str = "ui.workspace";

/// Far above any real draft; it only keeps a mistake from filling the database.
const MAX_BYTES: usize = 256 * 1024;

/// The last saved state, or `None` when nothing was saved yet.
pub fn read(conn: &Connection) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value_json FROM app_settings WHERE key = ?1",
            [KEY],
            |row| row.get(0),
        )
        .optional()?)
}

/// Replace the saved state by `state_json`, which must be a JSON object.
pub fn write(conn: &Connection, state_json: &str) -> AppResult<()> {
    if state_json.len() > MAX_BYTES {
        return Err(AppError::Other(format!(
            "ui state is {} bytes; the limit is {MAX_BYTES}",
            state_json.len()
        )));
    }
    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(state_json)
        .map_err(|error| AppError::Other(format!("ui state is not a JSON object: {error}")))?;
    conn.execute(
        "INSERT INTO app_settings (key, value_json) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = datetime('now')",
        params![KEY, state_json],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::apply_migrations(&mut conn).unwrap();
        conn
    }

    fn rows(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT key, value_json FROM app_settings WHERE key <> ?1 ORDER BY key")
            .unwrap()
            .query_map([KEY], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn the_last_state_is_returned_exactly_and_nothing_else_changes() {
        let conn = database();
        conn.execute(
            "INSERT INTO app_settings (key, value_json) VALUES ('trial_ledger_binding', '{}')",
            [],
        )
        .unwrap();
        let others = rows(&conn);
        assert_eq!(read(&conn).unwrap(), None);
        // Neither the spacing nor the digits of a number may change.
        for state in [
            "{}",
            r#"{ "feePct": 0.0036944444444444438, "code": "a > \"b\"", "名稱": "突破" }"#,
        ] {
            write(&conn, state).unwrap();
            assert_eq!(read(&conn).unwrap().as_deref(), Some(state));
        }
        assert_eq!(rows(&conn), others);
    }

    #[test]
    fn a_refused_state_leaves_the_last_one() {
        let conn = database();
        write(&conn, r#"{"kept":true}"#).unwrap();
        let long = format!(r#"{{"code":"{}"}}"#, "x".repeat(MAX_BYTES));
        for state in ["", "{", "[]", "null", "\"text\"", r#"{"a":1} x"#, &long] {
            assert!(
                matches!(write(&conn, state), Err(AppError::Other(_))),
                "{}",
                &state[..state.len().min(20)]
            );
        }
        assert_eq!(read(&conn).unwrap().as_deref(), Some(r#"{"kept":true}"#));
    }
}

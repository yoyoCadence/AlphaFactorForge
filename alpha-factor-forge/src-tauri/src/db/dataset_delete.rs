//! FEAT-DATA-ENTRY-001 S2 — delete a stored dataset that nothing else uses.
//!
//! Several tables would silently lose rows with their dataset (`ON DELETE
//! CASCADE`), and a deleted result cannot be recovered. So a dataset with any
//! dependent row is kept, and the caller learns what depends on it. Only its
//! own candles go with it.

use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;

use crate::error::AppResult;

/// Rows of one table that depend on a dataset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DatasetUse {
    pub table: String,
    pub rows: i64,
}

/// Delete dataset `dataset_id` with its candles, unless something uses it.
/// Returns what uses it; empty means it is gone (or never existed).
pub fn delete_unused_dataset(conn: &mut Connection, dataset_id: i64) -> AppResult<Vec<DatasetUse>> {
    // Taking the write lock first keeps another process (the background
    // service) from adding a dependent row between the check and the delete.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let uses = dataset_uses(&tx, dataset_id)?;
    if uses.is_empty() {
        tx.execute("DELETE FROM datasets WHERE id = ?1", [dataset_id])?;
        tx.commit()?;
    }
    Ok(uses)
}

fn dataset_uses(conn: &Connection, dataset_id: i64) -> AppResult<Vec<DatasetUse>> {
    // Asking SQLite which columns refer to a dataset, instead of listing the
    // tables here, also covers tables that later migrations add.
    let references = conn
        .prepare(
            "SELECT m.name, f.\"from\"
             FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f
             WHERE m.type = 'table' AND f.\"table\" = 'datasets' AND m.name <> 'candles'
             ORDER BY m.name",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    let mut uses = Vec::new();
    for (table, column) in references {
        let rows = conn.query_row(
            &format!("SELECT COUNT(*) FROM \"{table}\" WHERE \"{column}\" = ?1"),
            [dataset_id],
            |row| row.get(0),
        )?;
        if rows > 0 {
            uses.push(DatasetUse { table, rows });
        }
    }
    // A run names its dataset only in its configuration until it has jobs.
    let runs = conn.query_row(
        "SELECT COUNT(*) FROM discovery_runs
         WHERE CASE WHEN json_valid(config_json)
                    THEN json_extract(config_json, '$.dataset.id') END = ?1",
        params![dataset_id],
        |row| row.get(0),
    )?;
    if runs > 0 {
        uses.push(DatasetUse {
            table: "discovery_runs".into(),
            rows: runs,
        });
    }
    Ok(uses)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two datasets with two candles each; nothing depends on either.
    fn workspace() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        crate::db::apply_migrations(&conn).unwrap();
        for id in [1, 2] {
            conn.execute(
                "INSERT INTO datasets (id, exchange, symbol, interval, start_time, end_time, candle_count, source, dataset_hash)
                 VALUES (?1, 'import', 'BTC', '1h', 0, 3600000, 2, 'csv', ?2)",
                params![id, format!("hash-{id}")],
            )
            .unwrap();
            for t in [0, 3_600_000] {
                conn.execute(
                    "INSERT INTO candles (dataset_id, timestamp, open, high, low, close, volume) VALUES (?1, ?2, 1, 1, 1, 1, 1)",
                    params![id, t],
                )
                .unwrap();
            }
        }
        conn.execute_batch(
            "INSERT INTO strategy_def (id, name, type, source, original_definition_json, strategy_hash)
             VALUES (1, 's', 'params', 'manual', '{}', 'strategy');",
        )
        .unwrap();
        conn
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn used(table: &str, rows: i64) -> DatasetUse {
        DatasetUse {
            table: table.into(),
            rows,
        }
    }

    #[test]
    fn an_unused_dataset_goes_with_its_candles_and_no_others() {
        let mut conn = workspace();
        assert_eq!(delete_unused_dataset(&mut conn, 1).unwrap(), []);
        assert_eq!(
            count(&conn, "SELECT GROUP_CONCAT(id) = '2' FROM datasets"),
            1
        );
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM candles WHERE dataset_id = 1"),
            0
        );
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM candles WHERE dataset_id = 2"),
            2
        );
        // Asking again, as after a double click, changes nothing.
        assert_eq!(delete_unused_dataset(&mut conn, 1).unwrap(), []);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM datasets"), 1);
    }

    #[test]
    fn saved_results_keep_their_dataset() {
        let mut conn = workspace();
        conn.execute_batch(
            "INSERT INTO backtest_summary (strategy_id, dataset_id, segment, start_time, end_time)
             VALUES (1, 1, 'full', 0, 1), (1, 1, 'train', 0, 1);",
        )
        .unwrap();
        assert_eq!(
            delete_unused_dataset(&mut conn, 1).unwrap(),
            [used("backtest_summary", 2)]
        );
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM backtest_summary"), 2);
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM candles WHERE dataset_id = 1"),
            2
        );
        // The other dataset is free, and the refusal left no open transaction.
        assert_eq!(delete_unused_dataset(&mut conn, 2).unwrap(), []);
    }

    #[test]
    fn a_run_without_jobs_keeps_the_dataset_it_names() {
        let mut conn = workspace();
        conn.execute_batch(
            r#"INSERT INTO discovery_runs (name, status, config_json)
               VALUES ('a', 'idle', '{"dataset":{"id":1}}'), ('b', 'idle', 'not json'), ('c', 'idle', '{}');"#,
        )
        .unwrap();
        assert_eq!(
            delete_unused_dataset(&mut conn, 1).unwrap(),
            [used("discovery_runs", 1)]
        );
        assert_eq!(delete_unused_dataset(&mut conn, 2).unwrap(), []);
    }

    /// Every table that refers to a dataset counts, also one added later.
    #[test]
    fn every_reference_to_a_dataset_counts() {
        let mut conn = workspace();
        conn.execute_batch(
            "CREATE TABLE later_feature (id INTEGER PRIMARY KEY, source_id INTEGER REFERENCES datasets(id) ON DELETE CASCADE);
             INSERT INTO later_feature (source_id) VALUES (1), (NULL);
             INSERT INTO discovery_runs (id, name, status, config_json) VALUES (1, 'r', 'idle', '{}');
             INSERT INTO discovery_jobs (discovery_run_id, strategy_id, dataset_id, segment) VALUES (1, 1, 1, 'train');",
        )
        .unwrap();
        assert_eq!(
            delete_unused_dataset(&mut conn, 1).unwrap(),
            [used("discovery_jobs", 1), used("later_feature", 1)]
        );
        // The tables the interface names in Chinese (src/services/datasetText.ts).
        let known: Vec<String> = conn
            .prepare(
                "SELECT DISTINCT m.name FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f
                 WHERE m.type = 'table' AND f.\"table\" = 'datasets' ORDER BY m.name",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            known,
            [
                "backtest_summary",
                "candles",
                "discovery_jobs",
                "later_feature",
                "market_quality_events",
                "market_snapshots",
                "research_attempts",
                "validation_records",
            ]
        );
    }
}

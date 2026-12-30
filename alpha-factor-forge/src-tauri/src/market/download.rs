//! PARITY-002: one retrieval for the app's own window. The same `ingest` as
//! `service fetch`, with a progress to show and a way to stop it.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use chrono::Utc;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::fetch::{self, FetchOptions};
use super::http::{FetchError, HttpFetcher};
use super::ingest::{IngestOutcome, IngestReport, UnitStatus};
use crate::error::{AppError, AppResult};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DownloadRequest {
    pub instrument_id: String,
    pub interval: String,
    /// The first and the last UTC day, both included.
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// Requests sent so far. What an earlier download stored is not asked for again.
    pub requests: usize,
    /// The file asked for last.
    pub file: String,
}

/// Bars the range should have and the source did not give.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingBars {
    pub first_ms: i64,
    pub last_ms: i64,
    pub bars: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadResult {
    /// `None` when nothing was imported.
    pub dataset_id: Option<i64>,
    /// The snapshot of this download, for the agent's answer. The dataset can
    /// have others, and a newer one is not always the better one.
    #[serde(skip)]
    pub snapshot_id: Option<String>,
    pub bars: usize,
    pub missing: Vec<MissingBars>,
    /// Units whose checksum or content was refused.
    pub refused: Vec<String>,
    /// Two files give different values for one bar, so nothing was imported.
    pub conflict: bool,
}

impl From<IngestReport> for DownloadResult {
    fn from(report: IngestReport) -> Self {
        let events = report.range_coverage["events"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let snapshot_id = match &report.outcome {
            IngestOutcome::Snapshot(row) => Some(row.snapshot_id.clone()),
            IngestOutcome::RangeIncomplete {
                snapshot: Some(row),
                ..
            } => Some(row.snapshot_id.clone()),
            _ => None,
        };
        Self {
            dataset_id: report.dataset_id,
            snapshot_id,
            bars: report.bars,
            missing: events
                .iter()
                .filter(|event| event["code"] == "missing_bar")
                .map(|event| MissingBars {
                    first_ms: event["rangeStart"].as_i64().unwrap_or_default(),
                    last_ms: event["rangeEnd"].as_i64().unwrap_or_default(),
                    bars: event["count"].as_i64().unwrap_or_default(),
                })
                .collect(),
            refused: report
                .units
                .into_iter()
                .filter(|unit| matches!(unit.status, UnitStatus::Rejected { .. }))
                .map(|unit| unit.unit)
                .collect(),
            conflict: matches!(report.outcome, IngestOutcome::SourceConflict { .. }),
        }
    }
}

#[derive(Default)]
struct Running {
    progress: DownloadProgress,
    cancelled: bool,
}

/// The app's one download at a time.
#[derive(Default)]
pub struct Downloads(Mutex<Option<Running>>);

impl Downloads {
    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `None` when no download is running.
    pub fn progress(&self) -> Option<DownloadProgress> {
        self.running()
            .as_ref()
            .map(|running| running.progress.clone())
    }

    /// Stops the running download before its next request, or before it
    /// imports what the last request brought.
    pub fn cancel(&self) {
        if let Some(running) = self.running().as_mut() {
            running.cancelled = true;
        }
    }

    fn cancelled(&self) -> bool {
        self.running()
            .as_ref()
            .is_some_and(|running| running.cancelled)
    }

    /// `None` when it was cancelled. The files it had by then stay stored, so
    /// the next download of the same range continues from there. Without a
    /// `cost_profile` the snapshot is degraded and serves no campaign.
    pub fn run(
        &self,
        db: &Mutex<Connection>,
        data_dir: &Path,
        fetcher: &dyn HttpFetcher,
        request: &DownloadRequest,
        cost_profile: Option<&str>,
    ) -> AppResult<Option<DownloadResult>> {
        let options = options(request, cost_profile)?;
        {
            let mut running = self.running();
            if running.is_some() {
                return Err(AppError::Other("another download is still running".into()));
            }
            *running = Some(Running::default());
        }
        let _ended = Ended(self);
        let watched = Watched {
            downloads: self,
            fetcher,
        };
        match fetch::retrieve(
            db,
            data_dir,
            &watched,
            &options,
            Utc::now().timestamp_millis(),
            &|| {
                if self.cancelled() {
                    return Err(AppError::Other("the download was cancelled".into()));
                }
                Ok(())
            },
        ) {
            Ok(report) => Ok(Some(report.into())),
            Err(_) if self.cancelled() => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn options(request: &DownloadRequest, cost_profile: Option<&str>) -> AppResult<FetchOptions> {
    let date = |value: &str| fetch::parse_date(value).map_err(AppError::Other);
    Ok(FetchOptions {
        instrument_id: request.instrument_id.clone(),
        interval: request.interval.clone(),
        from: date(&request.from)?,
        to_exclusive: date(&request.to)?
            .succ_opt()
            .ok_or_else(|| AppError::Other(format!("{} has no next day", request.to)))?,
        allow_rest: true,
        cost_profile_version: cost_profile.map(str::to_owned),
    })
}

struct Ended<'a>(&'a Downloads);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        *self.0.running() = None;
    }
}

struct Watched<'a> {
    downloads: &'a Downloads,
    fetcher: &'a dyn HttpFetcher,
}

impl HttpFetcher for Watched<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        if let Some(running) = self.downloads.running().as_mut() {
            if running.cancelled {
                return Err(FetchError::Refused("the download was cancelled".into()));
            }
            running.progress.requests += 1;
            let path = url.split('?').next().unwrap_or(url);
            running.progress.file = path.rsplit('/').next().unwrap_or(path).to_string();
        }
        self.fetcher.get(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::http::testing::FakeFetcher;
    use crate::test_dir::TestDir;

    const DAY_ZIP: &str =
        "https://data.binance.vision/data/spot/daily/klines/BTCUSDT/1h/BTCUSDT-1h-2024-07-15.zip";
    const ZIP: &[u8] = include_bytes!("../../../fixtures/binance/BTCUSDT-1h-2024-07-15.zip");
    const CHECKSUM: &[u8] =
        include_bytes!("../../../fixtures/binance/BTCUSDT-1h-2024-07-15.zip.CHECKSUM");

    fn request(from: &str, to: &str) -> DownloadRequest {
        DownloadRequest {
            instrument_id: "crypto:binance:BTCUSDT".into(),
            interval: "1h".into(),
            from: from.into(),
            to: to.into(),
        }
    }

    fn published_day() -> FakeFetcher {
        FakeFetcher::new()
            .with(DAY_ZIP, ZIP)
            .with(&format!("{DAY_ZIP}.CHECKSUM"), CHECKSUM)
    }

    /// Bind both in this order: the last one is dropped first, and the database
    /// must be closed before its directory goes.
    fn workspace() -> (TestDir, Mutex<Connection>) {
        let dir = TestDir::new("download-test");
        let conn = crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap();
        crate::market::registry::ensure_builtin_calendars(&conn).unwrap(); // every host does, on opening
        (dir, Mutex::new(conn))
    }

    /// Does something during each request.
    struct During<'a>(FakeFetcher, &'a (dyn Fn(&str) + Send + Sync));

    impl HttpFetcher for During<'_> {
        fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
            (self.1)(url);
            self.0.get(url)
        }
    }

    #[test]
    fn a_new_workspace_downloads_both_days_asked_for_and_reports_the_one_not_published() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let result = downloads
            .run(
                &db,
                &dir,
                &published_day(),
                &request("2024-07-15", "2024-07-16"),
                None,
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            (result.dataset_id, result.bars, result.conflict),
            (Some(1), 24, false)
        );
        let next_day = 1_721_088_000_000;
        assert_eq!(
            result.missing,
            [MissingBars {
                first_ms: next_day,
                last_ms: next_day + 23 * 3_600_000,
                bars: 24
            }]
        );
        assert_eq!(result.refused, Vec::<String>::new());
        assert_eq!(downloads.progress(), None);
        // What the form says before a download: its evidence keeps the dataset.
        let uses =
            crate::db::dataset_delete::delete_unused_dataset(&mut db.lock().unwrap(), 1).unwrap();
        assert!(!uses.is_empty());
    }

    #[test]
    fn a_complete_day_misses_nothing_and_a_damaged_file_is_named() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let day = request("2024-07-15", "2024-07-15");
        let damaged = published_day().with(DAY_ZIP, b"not the published bytes");
        let result = downloads
            .run(&db, &dir, &damaged, &day, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            (result.dataset_id, result.bars, result.refused),
            (None, 0, vec!["daily:2024-07-15".to_string()])
        );
        let result = downloads
            .run(&db, &dir, &published_day(), &day, None)
            .unwrap()
            .unwrap();
        assert_eq!((result.bars, result.missing), (24, vec![]));
    }

    #[test]
    fn two_files_that_disagree_about_a_bar_import_nothing() {
        let (dir, db) = workspace();
        let next_day = 1_721_088_000_000;
        let last_hour = next_day - 3_600_000; // the published day ends with it
        let page = crate::market::sources::binance::rest_klines_url(
            "BTCUSDT",
            "1h",
            next_day,
            next_day + 24 * 3_600_000,
            1000,
        );
        let other = format!(
            r#"[[{last_hour},"1","1","1","1","1",{},"0",1,"0","0","0"]]"#,
            next_day - 1
        );
        let fetcher = published_day().with(&page, other.as_bytes());
        let free = |_: &str| assert!(db.try_lock().is_ok(), "this includes the REST request");
        let range = request("2024-07-15", "2024-07-16");
        let result = Downloads::default()
            .run(&db, &dir, &During(fetcher, &free), &range, None)
            .unwrap()
            .unwrap();
        assert_eq!((result.dataset_id, result.conflict), (None, true));
    }

    #[test]
    fn the_app_keeps_its_database_and_sees_the_progress_during_a_request() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let seen = Mutex::new(Vec::new());
        let during = |_: &str| {
            assert!(
                db.try_lock().is_ok(),
                "a request must not hold the database"
            );
            seen.lock().unwrap().push(downloads.progress().unwrap());
        };
        let day = request("2024-07-15", "2024-07-15");
        downloads
            .run(&db, &dir, &During(published_day(), &during), &day, None)
            .unwrap();
        let seen: Vec<_> = seen
            .into_inner()
            .unwrap()
            .into_iter()
            .map(|at| (at.requests, at.file))
            .collect();
        assert_eq!(
            seen,
            [
                (1, "BTCUSDT-1h-2024-07.zip.CHECKSUM".to_string()),
                (2, "BTCUSDT-1h-2024-07-15.zip.CHECKSUM".to_string()),
                (3, "BTCUSDT-1h-2024-07-15.zip".to_string()),
            ]
        );
    }

    #[test]
    fn a_cancelled_download_stops_and_the_next_one_continues() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let range = request("2024-07-15", "2024-07-16");
        let cancel_after_the_file = |url: &str| {
            if url == DAY_ZIP {
                assert!(
                    downloads
                        .run(&db, &dir, &FakeFetcher::new(), &range, None)
                        .is_err(),
                    "one at a time"
                );
                downloads.cancel();
            }
        };
        let fetcher = During(published_day(), &cancel_after_the_file);
        assert_eq!(
            downloads.run(&db, &dir, &fetcher, &range, None).unwrap(),
            None
        );
        assert_eq!(fetcher.0.requested().last().unwrap(), DAY_ZIP);
        assert_eq!(downloads.progress(), None);

        let again = published_day();
        assert_eq!(
            downloads
                .run(&db, &dir, &again, &range, None)
                .unwrap()
                .unwrap()
                .bars,
            24
        );
        assert!(
            !again.requested().iter().any(|url| url == DAY_ZIP),
            "{:?}",
            again.requested()
        );
    }

    #[test]
    fn cancelling_during_the_last_file_imports_nothing_and_keeps_the_file() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let day = request("2024-07-15", "2024-07-15");
        let cancel_during_the_file = |url: &str| {
            if url == DAY_ZIP {
                downloads.cancel();
            }
        };
        let fetcher = During(published_day(), &cancel_during_the_file);
        assert_eq!(
            downloads.run(&db, &dir, &fetcher, &day, None).unwrap(),
            None
        );
        assert_eq!(fetcher.0.requested().last().unwrap(), DAY_ZIP);
        let datasets: i64 = db
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM datasets", [], |row| row.get(0))
            .unwrap();
        assert_eq!(datasets, 0);

        let again = published_day();
        let result = downloads
            .run(&db, &dir, &again, &day, None)
            .unwrap()
            .unwrap();
        assert_eq!((result.dataset_id, result.bars), (Some(1), 24));
        assert!(!again.requested().iter().any(|url| url == DAY_ZIP));
    }

    #[test]
    fn a_failed_request_is_an_error_and_ends_the_download() {
        let (dir, db) = workspace();
        let downloads = Downloads::default();
        let error = FetchError::Status {
            url: DAY_ZIP.into(),
            status: 451,
        };
        let fetcher = published_day().failing(DAY_ZIP, error);
        let day = request("2024-07-15", "2024-07-15");
        assert!(downloads
            .run(&db, &dir, &fetcher, &day, None)
            .unwrap_err()
            .to_string()
            .contains("451"));
        assert_eq!(downloads.progress(), None);
        assert!(downloads
            .run(
                &db,
                &dir,
                &fetcher,
                &request("2024-7-15", "2024-07-15"),
                None
            )
            .is_err());
    }
}

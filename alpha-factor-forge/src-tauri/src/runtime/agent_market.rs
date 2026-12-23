//! AGENT-API-3b, the part that needs no operator settings: which instruments
//! can be downloaded, the download itself, and the snapshots it left.
//!
//! The download is the app's own (`market::download`). An agent cannot name a
//! cost model or a listing date here: those are the maintainer's to confirm,
//! so these snapshots stay degraded and serve no campaign.

use std::io::Write;
use std::path::Path;
use std::sync::{mpsc, Mutex};

use alpha_factor_forge::discovery_core::market_foundation::{interval_ms, INTERVAL_MS};
use rusqlite::Connection;
use serde_json::{json, Value};

use super::agent_cli::{
    dataset_json, dataset_schema, find_dataset, object, only_keys, optional_integer, validation,
    Entry, Kind, Scope, DEFAULT_RESULT_PAGE, MAX_RESULT_PAGE,
};
use super::commands::{CommandError, ErrorCode};
use crate::market::download::{DownloadRequest, Downloads};
use crate::market::http::{status_is_retryable, FetchError, HttpFetcher, BINANCE_REST_HOST};
use crate::market::snapshot::{dataset_market_status, list_snapshots, DatasetMarketStatus};
use crate::market::sources::binance;
use crate::market::{fetch, registry};

pub const FETCH: &str = "market.fetch";

pub(super) fn entries() -> [Entry; 3] {
    let intervals = INTERVAL_MS.map(|(name, _)| name);
    let time = json!({ "type": "integer", "description": "Unix milliseconds, UTC." });
    let time_or_null = json!({ "type": ["integer", "null"] });
    let size_or_null = json!({ "type": ["number", "null"] });
    let day = |what: &str| json!({ "type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$", "description": what });
    [
        Entry {
            name: "market.instrument.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "The instruments market.fetch can download and those this workspace has registered.",
            input_schema: object(json!({}), &[]),
            output_schema: object(
                json!({
                    "instruments": { "type": "array", "items": object(
                        json!({
                            "instrumentId": { "type": "string" },
                            "downloadable": { "type": "boolean" },
                            "registration": {
                                "type": ["object", "null"],
                                "description": "The newest registered revision; null until the first download registers it. A null listing date, lot size or price step was never confirmed.",
                                "properties": {
                                    "revision": { "type": "integer" },
                                    "assetType": { "type": "string" },
                                    "listedAtMs": time_or_null,
                                    "delistedAtMs": time_or_null,
                                    "lotSize": size_or_null,
                                    "priceStep": size_or_null,
                                    "minNotional": size_or_null,
                                },
                                "required": ["revision", "assetType", "listedAtMs", "delistedAtMs", "lotSize", "priceStep", "minNotional"],
                                "additionalProperties": false,
                            },
                        }),
                        &["instrumentId", "downloadable", "registration"],
                    ) },
                }),
                &["instruments"],
            ),
            errors: &["Busy"],
            boundary: &[],
            example_payload: json!({}),
        },
        Entry {
            name: FETCH,
            kind: Kind::Mutating,
            scope: Scope::Host,
            summary: "Download candles from Binance as a dataset, checked against the published checksums. Needs data.binance.vision, and api.binance.com for about the last two days. Files that arrived are kept, so a repeated or interrupted download continues from them.",
            input_schema: object(
                json!({
                    "instrumentId": { "type": "string", "description": "A downloadable one from market.instrument.list." },
                    "interval": { "enum": intervals },
                    "from": day("The first UTC day."),
                    "to": day("The last UTC day, included. Bars that have not closed yet are left out."),
                }),
                &["instrumentId", "interval", "from", "to"],
            ),
            output_schema: object(
                json!({
                    "dataset": { "anyOf": [dataset_schema(), { "type": "null" }], "description": "Null when nothing was imported." },
                    "snapshotId": { "type": ["string", "null"], "description": "Null when the dataset has a gap." },
                    "missing": { "type": "array", "description": "Bars of the range that Binance does not have.", "items": object(
                        json!({ "firstMs": time, "lastMs": time, "bars": { "type": "integer" } }),
                        &["firstMs", "lastMs", "bars"],
                    ) },
                    "refused": { "type": "array", "items": { "type": "string" }, "description": "Files whose checksum or content was wrong. They are not used." },
                    "conflict": { "type": "boolean", "description": "Two files give different values for one bar, so nothing was imported." },
                }),
                &["dataset", "snapshotId", "missing", "refused", "conflict"],
            ),
            errors: &["Validation", "NotFound", "Busy"],
            boundary: &["B2"],
            example_payload: json!({
                "instrumentId": "crypto:binance:BTCUSDT",
                "interval": "1h",
                "from": "2024-07-15",
                "to": "2024-07-15",
            }),
        },
        Entry {
            name: "market.snapshot.list",
            kind: Kind::Read,
            scope: Scope::Host,
            summary: "Market snapshots, newest first: which dataset is a complete series of which instrument, and as of when.",
            input_schema: object(
                json!({ "limit": { "type": "integer", "minimum": 1, "maximum": MAX_RESULT_PAGE, "default": DEFAULT_RESULT_PAGE } }),
                &[],
            ),
            output_schema: object(
                json!({
                    "snapshots": { "type": "array", "items": object(
                        json!({
                            "snapshotId": { "type": "string" },
                            "instrumentId": { "type": "string" },
                            "interval": { "type": "string" },
                            "datasetId": { "type": "integer" },
                            "datasetHash": { "type": "string" },
                            "asOfMs": time,
                            "status": { "type": "string", "description": "`degraded`: something was not confirmed, for example the cost model." },
                            "campaignEligible": { "type": "boolean", "description": "Whether a campaign may use it. One from market.fetch is not: a maintainer has to confirm the cost model and the listing date." },
                        }),
                        &["snapshotId", "instrumentId", "interval", "datasetId", "datasetHash", "asOfMs", "status", "campaignEligible"],
                    ) },
                }),
                &["snapshots"],
            ),
            errors: &["Validation", "Busy"],
            boundary: &[],
            example_payload: json!({ "limit": 20 }),
        },
    ]
}

pub(super) fn instruments(conn: &Connection, payload: &Value) -> Result<Value, CommandError> {
    only_keys(payload, &[])?;
    let registered = registry::list_instruments(conn).map_err(CommandError::from)?;
    let mut instruments: Vec<Value> = registry::default_crypto_instruments()
        .into_iter()
        .filter(|draft| {
            !registered
                .iter()
                .any(|row| row.instrument_id == draft.instrument_id)
        })
        .map(|draft| {
            json!({ "instrumentId": draft.instrument_id, "downloadable": true, "registration": null })
        })
        .collect();
    instruments.extend(registered.into_iter().map(|row| {
        json!({
            "instrumentId": row.instrument_id,
            "downloadable": row.venue == binance::VENUE,
            "registration": {
                "revision": row.revision,
                "assetType": row.asset_type,
                "listedAtMs": row.listed_from,
                "delistedAtMs": row.delisted_at,
                "lotSize": row.lot_size,
                "priceStep": row.price_step,
                "minNotional": row.min_notional,
            },
        })
    }));
    instruments.sort_by_key(|row| row["instrumentId"].as_str().map(str::to_owned));
    Ok(json!({ "instruments": instruments }))
}

pub(super) fn snapshots(conn: &Connection, payload: &Value) -> Result<Value, CommandError> {
    only_keys(payload, &["limit"])?;
    let limit = optional_integer(payload, "limit", DEFAULT_RESULT_PAGE, 1, MAX_RESULT_PAGE)?;
    let rows = list_snapshots(conn, limit as usize).map_err(CommandError::from)?;
    let snapshots: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "snapshotId": row.snapshot_id,
                "instrumentId": row.instrument_id,
                "interval": row.interval,
                "datasetId": row.dataset_id,
                "datasetHash": row.dataset_hash,
                "asOfMs": row.as_of,
                "status": row.status.as_str(),
                "campaignEligible": row.qualification_eligible(),
            })
        })
        .collect();
    Ok(json!({ "snapshots": snapshots }))
}

/// Reports each file asked for, and keeps the failure that ended the download.
struct Watched<'a> {
    fetcher: &'a dyn HttpFetcher,
    asked: mpsc::Sender<String>,
    failure: Mutex<Option<FetchError>>,
}

impl HttpFetcher for Watched<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let _ = self.asked.send(url.to_owned());
        let answer = self.fetcher.get(url);
        if let (Err(error), Ok(mut failure)) = (&answer, self.failure.lock()) {
            // "Not published" is an answer, and the download goes on.
            if !matches!(error, FetchError::NotFound(_)) {
                *failure = Some(error.clone());
            }
        }
        answer
    }
}

pub(super) fn fetch(
    db: &Mutex<Connection>,
    data_dir: &Path,
    fetcher: &dyn HttpFetcher,
    payload: &Value,
    progress: &mut dyn Write,
) -> Result<Value, CommandError> {
    let request = checked(db, payload)?;
    let (asked, files) = mpsc::channel();
    // `progress` stays on this thread; the retrieval may run on any.
    let (outcome, failure) = std::thread::scope(|scope| {
        let retrieval = scope.spawn(|| {
            let watched = Watched {
                fetcher,
                asked,
                failure: Mutex::new(None),
            };
            let outcome = Downloads::default().run(db, data_dir, &watched, &request);
            (outcome, watched.failure.into_inner().ok().flatten())
        });
        for url in files {
            let _ = writeln!(progress, "asking for {url}");
        }
        retrieval
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    let result = match outcome {
        Ok(Some(result)) => result,
        Ok(None) => return Err(CommandError::busy("the download was cancelled")),
        Err(error) => return Err(failure.map_or_else(|| error.into(), network_failure)),
    };
    let conn = db
        .lock()
        .map_err(|_| CommandError::busy("db lock poisoned"))?;
    let (dataset, snapshot_id) = match result.dataset_id {
        None => (Value::Null, None),
        Some(id) => (
            dataset_json(&find_dataset(&conn, id)?),
            match dataset_market_status(&conn, id).map_err(CommandError::from)? {
                DatasetMarketStatus::Registered(snapshot) => Some(snapshot.snapshot_id),
                DatasetMarketStatus::Legacy => None,
            },
        ),
    };
    Ok(json!({
        "dataset": dataset,
        "snapshotId": snapshot_id,
        "missing": result.missing,
        "refused": result.refused,
        "conflict": result.conflict,
    }))
}

/// Everything about the payload that is wrong is said before a request is sent.
fn checked(db: &Mutex<Connection>, payload: &Value) -> Result<DownloadRequest, CommandError> {
    let request: DownloadRequest = serde_json::from_value(payload.clone())
        .map_err(|error| validation(format!("payload: {error}")))?;
    if interval_ms(&request.interval).is_none() {
        return Err(validation(format!(
            "payload.interval must be one of {}",
            INTERVAL_MS.map(|(name, _)| name).join(", ")
        )));
    }
    for (key, day) in [("from", &request.from), ("to", &request.to)] {
        fetch::parse_date(day).map_err(|error| validation(format!("payload.{key}: {error}")))?;
    }
    if request.to < request.from {
        return Err(validation("payload.to is before payload.from"));
    }
    let known = {
        let conn = db
            .lock()
            .map_err(|_| CommandError::busy("db lock poisoned"))?;
        instruments(&conn, &json!({}))?
    };
    let downloadable = known["instruments"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|row| row["instrumentId"] == request.instrument_id && row["downloadable"] == true)
    });
    if !downloadable {
        return Err(CommandError::new(
            ErrorCode::NotFound,
            format!(
                "{} cannot be downloaded; see market.instrument.list",
                request.instrument_id
            ),
            false,
        ));
    }
    Ok(request)
}

fn network_failure(error: FetchError) -> CommandError {
    let retryable = match &error {
        FetchError::Transport { .. } => true,
        FetchError::Status { status, .. } => status_is_retryable(*status),
        _ => false,
    };
    let mut message = format!("{error}. Nothing was imported; the files that arrived are kept.");
    if matches!(error, FetchError::Transport { .. }) {
        message.push_str(" If this network does not allow the host, ask the person to allow it.");
    }
    if message.contains(BINANCE_REST_HOST) {
        message.push_str(
            " Only the last days need this host: a range that ended two days ago does not.",
        );
    }
    let code = if retryable {
        ErrorCode::Busy
    } else {
        ErrorCode::Validation
    };
    CommandError::new(code, message, retryable)
}

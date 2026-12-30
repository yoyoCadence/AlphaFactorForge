//! AGENT-API-3b: an agent downloads candles with the catalog alone. The bytes
//! are the archive's own files, and no test reaches the network.
use super::agent_cli::{call_from, ok};
use super::*;
use crate::market::download::Downloads;
use crate::market::http::testing::FakeFetcher;
use crate::market::http::FetchError;
use crate::runtime::agent_cli::{EXIT_OK, EXIT_REFUSED};
use crate::runtime::agent_examples::{DATASET_HASH, SNAPSHOT_ID};
use crate::test_dir::TestDir;

const DAY: &str =
    "https://data.binance.vision/data/spot/daily/klines/BTCUSDT/1h/BTCUSDT-1h-2024-07-15.zip";
const ZIP: &[u8] = include_bytes!("../../../../fixtures/binance/BTCUSDT-1h-2024-07-15.zip");
const CHECKSUM: &[u8] =
    include_bytes!("../../../../fixtures/binance/BTCUSDT-1h-2024-07-15.zip.CHECKSUM");

/// The archive on the day that the documented example asks for.
pub(super) fn published_day() -> FakeFetcher {
    FakeFetcher::new()
        .with(DAY, ZIP)
        .with(&format!("{DAY}.CHECKSUM"), CHECKSUM)
}

/// Noon in Beijing on 2017-08-17, as the maintainer confirmed it.
const LISTED: i64 = 1_502_942_400_000;

fn request(from: &str, to: &str) -> Value {
    json!({ "instrumentId": "crypto:binance:BTCUSDT", "interval": "1h", "from": from, "to": to })
}

#[test]
fn an_agent_finds_an_instrument_downloads_it_and_reads_the_candles() {
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    let known = ok(&dir, "market.instrument.list", json!({}));
    assert_eq!(
        known["instruments"],
        json!([
            { "instrumentId": "crypto:binance:BTCUSDT", "downloadable": true, "registration": null },
            { "instrumentId": "crypto:binance:ETHUSDT", "downloadable": true, "registration": null },
        ])
    );
    assert_eq!(
        ok(&dir, "market.snapshot.list", json!({}))["snapshots"],
        json!([])
    );

    let archive = published_day();
    let day = request("2024-07-15", "2024-07-15");
    let (output, progress) = call_from(&archive, &dir, "market.fetch", day.clone(), None);
    assert_eq!(output.exit_code, EXIT_OK, "{}", output.document);
    let result = &output.document["result"];
    assert!(
        progress.contains(&format!("asking for {DAY}\n")),
        "{progress}"
    );
    assert_eq!(
        [
            &result["missing"],
            &result["refused"],
            &result["conflict"],
            &result["dataset"]["candleCount"],
            &result["dataset"]["agentVisibleBars"]
        ],
        [
            &json!([]),
            &json!([]),
            &json!(false),
            &json!(24),
            &json!(19)
        ]
    );
    let datasets = ok(&dir, "dataset.list", json!({}));
    assert_eq!(datasets["datasets"], json!([result["dataset"]]));
    let candles = ok(&dir, "dataset.candles", json!({ "datasetId": 1 }));
    assert_eq!(candles["candles"].as_array().unwrap().len(), 19);
    assert_eq!(candles["candles"][0]["timestamp"], 1_721_001_600_000_i64);

    let known = ok(&dir, "market.instrument.list", json!({}));
    let registration = &known["instruments"][0]["registration"];
    assert_eq!(
        [
            &registration["revision"],
            &registration["assetType"],
            &registration["listedAtMs"]
        ],
        [&json!(1), &json!("spot-crypto"), &json!(LISTED)]
    );
    let listed = ok(&dir, "market.snapshot.list", json!({}));
    let snapshot = &listed["snapshots"][0];
    assert_eq!(snapshot["snapshotId"], result["snapshotId"]);
    assert_eq!(snapshot["datasetHash"], result["dataset"]["datasetHash"]);
    assert_eq!(
        [&snapshot["status"], &snapshot["campaignEligible"]],
        [&json!("ok"), &json!(true)]
    );

    // The stored day is not asked for again, and gives the same dataset.
    let asked = archive.requested().len();
    let (again, _) = call_from(&archive, &dir, "market.fetch", day, None);
    assert_eq!(
        again.document["result"]["dataset"], result["dataset"],
        "{}",
        again.document
    );
    let since = archive.requested().split_off(asked);
    assert!(
        since.iter().all(|url| url.contains("/monthly/")),
        "{since:?}"
    );
    assert_eq!(
        ok(&dir, "market.snapshot.list", json!({}))["snapshots"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_campaign_accepts_what_an_agent_downloaded() {
    use crate::runtime::agent_cli::find;
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    let day = request("2024-07-15", "2024-07-15");
    let (output, _) = call_from(&published_day(), &dir, "market.fetch", day, None);
    let fetched = &output.document["result"];
    let marks = [
        (
            DATASET_HASH,
            fetched["dataset"]["datasetHash"]
                .as_str()
                .unwrap()
                .to_owned(),
        ),
        (
            SNAPSHOT_ID,
            fetched["snapshotId"].as_str().unwrap().to_owned(),
        ),
    ];
    // The documented declaration, for the one day of the fixture.
    let example = find("campaign.preview").unwrap().example_payload;
    let mut payload = super::agent_examples::fill(&example, &marks);
    let binding = &mut payload["declaration"]["instruments"][0];
    assert_eq!(binding["listedAtMs"], LISTED);
    binding["fromMs"] = fetched["dataset"]["startTime"].clone();
    binding["toMs"] = fetched["dataset"]["endTime"].clone();
    binding["samplePolicy"]["minimumTotalBars"] = json!(24);
    assert_eq!(
        ok(&dir, "campaign.preview", payload)["instruments"],
        json!([{
            "instrumentId": "crypto:binance:BTCUSDT", "resolved": true, "barCount": 24, "error": null,
        }])
    );
}

/// The app's own form confirms no costs, so its snapshot serves no campaign.
/// It must not stand in for the agent's, whichever came last.
#[test]
fn an_agent_gets_its_own_snapshot_next_to_one_of_the_app() {
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    let by_app = || {
        let db = Mutex::new(crate::db::open_at(&dir.join(crate::db::DB_FILE_NAME)).unwrap());
        crate::market::registry::ensure_builtin_calendars(&db.lock().unwrap()).unwrap();
        let day = serde_json::from_value(request("2024-07-15", "2024-07-15")).unwrap();
        let result = Downloads::default()
            .run(&db, &dir, &published_day(), &day, None)
            .unwrap()
            .unwrap();
        (result.dataset_id, result.snapshot_id.unwrap())
    };
    let by_agent = || {
        let day = request("2024-07-15", "2024-07-15");
        let (output, _) = call_from(&published_day(), &dir, "market.fetch", day, None);
        let result = &output.document["result"];
        let snapshot = result["snapshotId"].as_str().unwrap().to_owned();
        (result["dataset"]["datasetId"].as_i64(), snapshot)
    };
    let before = by_app();
    let agents = by_agent();
    let after = by_app();
    assert_eq!(by_agent(), agents);
    assert_eq!([before.0, after.0], [agents.0; 2]);

    let listed = ok(&dir, "market.snapshot.list", json!({}));
    let eligible: Vec<_> = listed["snapshots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["snapshotId"].as_str().unwrap(),
                row["campaignEligible"] == true,
            )
        })
        .collect();
    // The app's second one differs from its first: the listing date is known by then.
    assert_eq!(
        eligible,
        [
            (after.1.as_str(), false),
            (agents.1.as_str(), true),
            (before.1.as_str(), false)
        ]
    );
}

#[test]
fn a_download_says_what_it_did_not_get() {
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    let damaged = published_day().with(DAY, b"not the published bytes");
    let day = request("2024-07-15", "2024-07-15");
    let (output, _) = call_from(&damaged, &dir, "market.fetch", day, None);
    assert_eq!(output.exit_code, EXIT_OK, "{}", output.document);
    let result = &output.document["result"];
    assert_eq!(
        [
            &result["dataset"],
            &result["snapshotId"],
            &result["refused"]
        ],
        [&Value::Null, &Value::Null, &json!(["daily:2024-07-15"])]
    );

    let two_days = request("2024-07-15", "2024-07-16");
    let (output, _) = call_from(&published_day(), &dir, "market.fetch", two_days, None);
    let next_day = 1_721_088_000_000_i64;
    assert_eq!(
        output.document["result"]["missing"],
        json!([{ "firstMs": next_day, "lastMs": next_day + 23 * 3_600_000, "bars": 24 }]),
        "{}",
        output.document
    );
    // The first day is complete in itself, so it has a snapshot all the same.
    let listed = ok(&dir, "market.snapshot.list", json!({}));
    let snapshot = &listed["snapshots"][0];
    assert!(snapshot["snapshotId"].is_string(), "{listed}");
    assert_eq!(
        output.document["result"]["snapshotId"],
        snapshot["snapshotId"]
    );
}

#[test]
fn a_wrong_request_is_refused_before_anything_is_asked_for() {
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    let with = |key: &str, value: Value| {
        let mut payload = request("2024-07-15", "2024-07-16");
        payload[key] = value;
        payload
    };
    let cases = [
        (
            with("instrumentId", json!("crypto:binance:DOGEUSDT")),
            "NotFound",
            "market.instrument.list",
        ),
        (
            with("interval", json!("2h")),
            "Validation",
            "payload.interval must be one of 1m",
        ),
        (
            with("from", json!("2024-7-15")),
            "Validation",
            "payload.from",
        ),
        (with("to", json!("2024-02-30")), "Validation", "payload.to"),
        (
            with("to", json!("2024-07-14")),
            "Validation",
            "payload.to is before payload.from",
        ),
        (
            request("2999-01-01", "2999-01-01"),
            "Validation",
            "in the future",
        ),
        // A cost model is not an agent's to confirm.
        (
            with("costProfileVersion", json!("v1")),
            "Validation",
            "unknown field",
        ),
    ];
    let archive = published_day();
    for (payload, code, message) in cases {
        let (output, _) = call_from(&archive, &dir, "market.fetch", payload.clone(), None);
        assert_eq!(output.exit_code, EXIT_REFUSED, "{payload}");
        let error = &output.document["error"];
        assert_eq!(error["code"], code, "{payload}: {error}");
        assert!(
            error["message"].as_str().unwrap().contains(message),
            "{payload}: {error}"
        );
    }
    assert_eq!(archive.requested(), Vec::<String>::new());
    assert_eq!(ok(&dir, "dataset.list", json!({}))["datasets"], json!([]));
}

#[test]
fn a_blocked_network_is_named_and_only_a_passing_failure_is_retryable() {
    let guard = TestDir::new("agent-market");
    let dir = guard.to_path_buf();
    // The first file asked for.
    let month = "https://data.binance.vision/data/spot/monthly/klines/BTCUSDT/1h/BTCUSDT-1h-2024-07.zip.CHECKSUM";
    let transport = |url: &str| FetchError::Transport {
        url: url.into(),
        attempts: 3,
        message: "proxy refused".into(),
    };
    let status = |status: u16| FetchError::Status {
        url: month.into(),
        status,
    };
    for (failure, code, retryable, message) in [
        (transport(month), "Busy", true, "data.binance.vision"),
        (status(503), "Busy", true, "HTTP 503"),
        (status(403), "Validation", false, "HTTP 403"),
    ] {
        let blocked = published_day().failing(month, failure);
        let day = request("2024-07-15", "2024-07-15");
        let (output, _) = call_from(&blocked, &dir, "market.fetch", day, None);
        assert_eq!(output.exit_code, EXIT_REFUSED, "{}", output.document);
        let error = &output.document["error"];
        assert_eq!(
            [&error["code"], &error["retryable"]],
            [&json!(code), &json!(retryable)]
        );
        let text = error["message"].as_str().unwrap();
        assert!(
            text.contains(message) && text.contains("Nothing was imported"),
            "{text}"
        );
        assert!(!text.contains("two days ago"), "{text}");
        assert_eq!(text.contains("ask the person"), text.contains("proxy"));
    }

    // The archive answers and the exchange itself does not.
    struct NoExchange(FakeFetcher);
    impl crate::market::http::HttpFetcher for NoExchange {
        fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
            if url.contains("api.binance.com") {
                return Err(FetchError::Status {
                    url: url.into(),
                    status: 451,
                });
            }
            self.0.get(url)
        }
    }
    let (output, _) = call_from(
        &NoExchange(published_day()),
        &dir,
        "market.fetch",
        request("2024-07-15", "2024-07-16"),
        None,
    );
    let error = &output.document["error"];
    assert_eq!(error["retryable"], false, "{error}");
    let text = error["message"].as_str().unwrap();
    assert!(
        text.contains("451") && text.contains("two days ago"),
        "{text}"
    );
    assert_eq!(ok(&dir, "dataset.list", json!({}))["datasets"], json!([]));
}

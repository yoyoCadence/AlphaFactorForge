//! P13c-4b-3a controls: the bounded pinned file reader on real migrated,
//! file-backed workspaces. Raw provenance files come from the original
//! `record_raw`; result artifacts only from `ArtifactStore::put`,
//! `history::insert_artifact` and `history::complete_candidate`, or from a
//! directly inserted row where the row itself is the mutation.
use super::*;
use crate::research::confirmation_inputs::source_rows::graph::pinning::{
    self, probe, Stage, FILE_BYTES, JOINT_PINNED_BYTES,
};

const PINNING: &str =
    include_str!("../../../../../../../fixtures/research/original-input-pinning-v1.json");

fn reset() {
    probe::reset();
}

fn complete(
    f: &Actual,
    index: i64,
    kind: &str,
    bytes: &[u8],
) -> crate::research::artifacts::ArtifactRef {
    let reference = f.store.put(kind, bytes).unwrap();
    let id = history::insert_artifact(f.conn(), &reference).unwrap();
    assert_eq!(
        history::complete_candidate(f.conn(), 1, index, Some(id), &json!({})).unwrap(),
        1
    );
    reference
}

/// A `research_artifacts` row written directly, then linked by the original
/// completion: the row is the mutation, so no file is written for it here.
fn crafted(f: &Actual, index: i64, kind: &str, sha256: &str, byte_len: i64, path: &str) {
    f.conn()
        .execute(
            "INSERT INTO research_artifacts(sha256,kind,byte_len,relative_path) VALUES(?,?,?,?)",
            rusqlite::params![sha256, kind, byte_len, path],
        )
        .unwrap();
    let id = f.conn().last_insert_rowid();
    assert_eq!(
        history::complete_candidate(f.conn(), 1, index, Some(id), &json!({})).unwrap(),
        1
    );
}

fn candidates(c: &Value) -> i64 {
    c["family"]["expectedLineage"]["candidates"]
        .as_array()
        .unwrap()
        .len() as i64
}

fn pattern(len: usize, salt: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt))
        .collect()
}

fn store_file(f: &Actual, path: &str) -> PathBuf {
    let (dir, name) = path.split_once('/').unwrap();
    f.store.root().join(dir).join(name)
}

fn digest(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

/// Runs the reader's stages in contract order and returns the tap.
fn run(
    f: &mut Actual,
) -> (
    AppResult<pinning::PinnedFiles>,
    Option<Stage>,
    Option<&'static str>,
    probe::Counts,
) {
    let rows = f.capture();
    reset();
    let result = pinning::plan_files(&rows).and_then(|plan| {
        assert_eq!(
            probe::counts(),
            probe::Counts::default(),
            "measure and gate touch no file"
        );
        pinning::pin_files(&f.store, &plan)
    });
    (result, probe::stage(), probe::reason(), probe::counts())
}

fn refused_at(f: &mut Actual, stage: Stage, reason: &str) -> probe::Counts {
    let before = f.artifacts();
    let counts = refusal(f, stage, reason);
    assert_eq!(f.artifacts(), before, "the reader never writes the store");
    counts
}

/// The refusal alone, for a store the inventory walk itself refuses (a link).
fn refusal(f: &mut Actual, stage: Stage, reason: &str) -> probe::Counts {
    let (result, at, why, counts) = run(f);
    match result {
        Err(AppError::Other(code)) => assert_eq!(code, "original_input_pin_invalid"),
        Err(e) => panic!("unexpected error: {e}"),
        Ok(_) => panic!("expected {reason}"),
    }
    assert_eq!((at, why), (Some(stage), Some(reason)));
    counts
}

#[test]
fn pinning_frozen_contract_pins_and_limits() {
    assert_eq!(
        sha256_hex(PINNING.replace("\r\n", "\n").as_bytes()),
        "4480010a4e400a21d66e710b09898a1da74564045d9ee37d3718d3e6500bd805"
    );
    let v = data(PINNING);
    assert_eq!(v["version"], "original-input-pinning-v1");
    assert_eq!(v["limits"]["fileBytes"], FILE_BYTES);
    assert_eq!(v["limits"]["jointPinnedBytes"], JOINT_PINNED_BYTES);
    assert_eq!(v["limits"]["candleBytes"], 48);
    assert_eq!(v["limits"]["rawFiles"], 1024);
    assert_eq!(v["limits"]["resultArtifacts"], 4096);
    assert_eq!(v["diagnostic"], "original_input_pin_invalid");
    let stages = v["stageOrder"].as_array().unwrap();
    let mine: Vec<_> = [
        Stage::Measure,
        Stage::Gate,
        Stage::Candles,
        Stage::OccupiedSupport,
        Stage::Files,
    ]
    .iter()
    .map(|s| s.name())
    .collect();
    let order: Vec<_> = stages
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| mine.contains(s))
        .collect();
    assert_eq!(order, mine);
    for (reason, stage) in v["refusalStages"].as_object().unwrap() {
        if mine.contains(&stage.as_str().unwrap()) {
            assert!(reason.starts_with("pin_"));
        }
    }
    let raw: Vec<_> = crate::market::provenance::RAW_MEDIA_TYPES
        .iter()
        .map(|(m, e)| json!([m, e]))
        .collect();
    assert_eq!(raw.len(), 4);
    for case in v["pathPolicy"].as_array().unwrap() {
        if case["kind"] == "raw" && case["accepted"] == true {
            assert!(raw.contains(&json!([
                case["mediaOrKind"],
                case["path"].as_str().unwrap().rsplit('.').next().unwrap()
            ])));
        }
    }
}

#[test]
fn pinning_reads_every_raw_file_and_result_artifact_of_all_four_families() {
    for c in oracle()["cases"].as_array().unwrap() {
        let mut f = Actual::from_case(c);
        let mut written = Vec::new();
        for i in 0..candidates(c) {
            let kind = if i % 2 == 0 {
                "candidate-result-v1"
            } else {
                "candidate-result-v2"
            };
            written.push(complete(
                &f,
                i,
                kind,
                &pattern(100 + i as usize * 37, i as u8),
            ));
        }
        let rows = f.capture();
        reset();
        let plan = pinning::plan_files(&rows).unwrap();
        assert_eq!(probe::counts(), probe::Counts::default());
        let raw: BTreeSet<_> = rows
            .provenance
            .iter()
            .map(|p| p.raw_artifact_path.clone())
            .collect();
        assert!(!raw.is_empty(), "{}", c["id"]);
        let paths: Vec<_> = plan.files().iter().map(|b| b.path().to_owned()).collect();
        let mut expected: Vec<_> = raw
            .iter()
            .cloned()
            .chain(written.iter().map(|w| w.relative_path.clone()))
            .collect();
        expected.sort();
        assert_eq!(paths, expected, "{}: ascending path byte order", c["id"]);
        let bytes: u64 = rows
            .provenance
            .iter()
            .map(|p| (p.raw_artifact_path.clone(), p.raw_byte_len as u64))
            .collect::<BTreeMap<_, _>>()
            .values()
            .sum::<u64>()
            + written.iter().map(|w| w.byte_len as u64).sum::<u64>();
        assert_eq!(plan.file_bytes(), bytes);
        assert_eq!(
            plan.files().iter().map(|b| b.byte_len()).sum::<u64>(),
            bytes
        );
        assert_eq!(plan.candle_count(), rows.dataset.candle_count as u64);
        assert_eq!(
            plan.pinned_bytes(),
            bytes + 48 * rows.dataset.candle_count as u64
        );
        let before = f.artifacts();
        let pinned = pinning::pin_files(&f.store, &plan).unwrap();
        assert_eq!(f.artifacts(), before);
        assert_eq!(pinned.len(), plan.files().len());
        assert_eq!(pinned.byte_len(), bytes);
        for b in plan.files() {
            let file = pinned.get(b.path()).unwrap();
            assert_eq!(file.bytes(), fs::read(store_file(&f, b.path())).unwrap());
            assert_eq!(file.sha256(), b.sha256());
            assert_eq!(digest(file.bytes()), b.sha256());
        }
        let counts = probe::counts();
        assert_eq!(counts.opened, plan.files().len());
        assert_eq!(counts.allocated as u64, bytes, "exactly byte_len per file");
        assert_eq!(counts.hashed as u64, bytes, "each file hashed once");
        assert_eq!(probe::reason(), None);
    }
}

/// The first family whose original snapshot recorded a JSON raw response: a
/// result artifact is also stored as `.json`, so only there can two kinds of
/// row name one path.
fn json_family() -> (Actual, SourceRowsObservation) {
    for c in oracle()["cases"].as_array().unwrap() {
        let mut f = Actual::from_case(c);
        let rows = f.capture();
        if rows
            .provenance
            .iter()
            .any(|p| p.raw_media_type == "application/json")
        {
            return (f, rows);
        }
    }
    panic!("no family recorded a JSON raw response");
}

#[test]
fn pinning_a_path_named_by_two_rows_is_one_file() {
    let (mut f, rows) = json_family();
    let json = rows
        .provenance
        .iter()
        .find(|p| p.raw_media_type == "application/json")
        .expect("a JSON raw response");
    let raw = fs::read(store_file(&f, &json.raw_artifact_path)).unwrap();
    let shared = complete(&f, 0, "candidate-result-v1", &raw);
    assert_eq!(shared.relative_path, json.raw_artifact_path);
    let rows = f.capture();
    reset();
    let plan = pinning::plan_files(&rows).unwrap();
    let named = plan
        .files()
        .iter()
        .filter(|b| b.path() == shared.relative_path)
        .count();
    assert_eq!(named, 1);
    let distinct: BTreeMap<_, _> = rows
        .provenance
        .iter()
        .map(|p| (p.raw_artifact_path.clone(), p.raw_byte_len as u64))
        .collect();
    assert_eq!(
        plan.file_bytes(),
        distinct.values().sum::<u64>(),
        "charged once"
    );
    pinning::pin_files(&f.store, &plan).unwrap();
    assert_eq!(probe::counts().opened, distinct.len());
}

#[test]
fn pinning_refusals_reach_their_stage() {
    let c = case("captured-old-revision");
    let fresh = || Actual::from_case(&c);
    let good = pattern(257, 9);
    let sha = digest(&good);
    let path = format!("{}/{}.json", &sha[..2], sha);

    // measure: a result row whose path is not its own lower-hex name
    for (kind, bad) in [
        ("candidate-result-v1", path.to_uppercase()),
        ("candidate-result-v1", format!("{}/{}.csv", &sha[..2], sha)),
        ("candidate-result-v1", format!("00/{sha}.json")),
        ("market-raw-v1", path.clone()),
    ] {
        let mut f = fresh();
        crafted(&f, 0, kind, &sha, good.len() as i64, &bad);
        assert_eq!(
            refused_at(&mut f, Stage::Measure, "pin_row_shape_invalid").opened,
            0
        );
    }
    // measure: two rows name one path with different lengths
    {
        let (mut f, rows) = json_family();
        let raw = rows
            .provenance
            .iter()
            .find(|p| p.raw_media_type == "application/json")
            .unwrap();
        crafted(
            &f,
            0,
            "candidate-result-v1",
            &raw.raw_sha256,
            raw.raw_byte_len + 1,
            &raw.raw_artifact_path,
        );
        assert_eq!(
            refused_at(&mut f, Stage::Measure, "pin_row_shape_invalid").opened,
            0
        );
    }
    // gate: a row one byte over F refuses before any file is opened
    {
        let mut f = fresh();
        crafted(
            &f,
            0,
            "candidate-result-v1",
            &sha,
            FILE_BYTES as i64 + 1,
            &path,
        );
        assert_eq!(
            refused_at(&mut f, Stage::Gate, "pin_budget_exceeded"),
            probe::Counts::default()
        );
    }
    // files: missing, a directory, a file shorter, longer, or changed
    let mut f = fresh();
    crafted(&f, 0, "candidate-result-v1", &sha, good.len() as i64, &path);
    refused_at(&mut f, Stage::Files, "pin_file_unavailable");
    let target = store_file(&f, &path);
    fs::create_dir_all(&target).unwrap();
    refused_at(&mut f, Stage::Files, "pin_file_unavailable");
    fs::remove_dir(&target).unwrap();
    for (bytes, reason) in [
        (good[..good.len() - 1].to_vec(), "pin_file_length_mismatch"),
        ([good.as_slice(), b"x"].concat(), "pin_file_length_mismatch"),
        (
            {
                let mut b = good.clone();
                b[100] ^= 1;
                b
            },
            "pin_file_hash_mismatch",
        ),
    ] {
        fs::write(&target, &bytes).unwrap();
        let counts = refused_at(&mut f, Stage::Files, reason);
        assert!(counts.opened >= 1);
        // a length refusal comes from the open handle, before any buffer;
        // a changed byte is hashed in full
        assert_eq!(counts.allocated, counts.hashed, "{reason}");
    }
    // the file grows or shrinks after its handle passed the length check
    for grow in [true, false] {
        fs::write(&target, &good).unwrap();
        let watched = target.clone();
        probe::after_length_check(move |p| {
            if p == watched {
                // Windows: an append-only handle may not set the length
                let file = fs::OpenOptions::new()
                    .append(grow)
                    .write(!grow)
                    .open(p)
                    .unwrap();
                if grow {
                    std::io::Write::write_all(&mut &file, b"x").unwrap();
                } else {
                    file.set_len(256).unwrap();
                }
            }
        });
        // the hook itself writes the file, so only the refusal is compared
        let counts = refusal(&mut f, Stage::Files, "pin_file_length_mismatch");
        probe::clear_hook();
        assert_eq!(counts.allocated, counts.hashed + good.len(), "grow {grow}");
    }
    #[cfg(unix)]
    {
        let elsewhere = f.owned.path.join("elsewhere.json");
        fs::write(&elsewhere, &good).unwrap();
        fs::remove_file(&target).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &target).unwrap();
        assert_eq!(
            refusal(&mut f, Stage::Files, "pin_file_unavailable").opened,
            0
        );
        fs::remove_file(&target).unwrap();
        fs::remove_file(&elsewhere).unwrap();
    }
    fs::write(&target, &good).unwrap();
    let (result, ..) = run(&mut f);
    assert!(result
        .unwrap()
        .get(&path)
        .is_some_and(|p| p.bytes() == good.as_slice()));
}

#[test]
fn pinning_file_limit_exact_and_one_over() {
    let c = case("captured-old-revision");
    let mut f = Actual::from_case(&c);
    let exact = complete(
        &f,
        0,
        "candidate-result-v1",
        &pattern(FILE_BYTES as usize, 1),
    );
    assert_eq!(exact.byte_len as u64, FILE_BYTES);
    let (result, ..) = run(&mut f);
    assert_eq!(
        result
            .unwrap()
            .get(&exact.relative_path)
            .unwrap()
            .bytes()
            .len() as u64,
        FILE_BYTES
    );

    let mut f = Actual::from_case(&c);
    let over = complete(
        &f,
        0,
        "candidate-result-v1",
        &pattern(FILE_BYTES as usize + 1, 1),
    );
    assert_eq!(over.byte_len as u64, FILE_BYTES + 1);
    assert_eq!(
        refused_at(&mut f, Stage::Gate, "pin_budget_exceeded"),
        probe::Counts::default()
    );
}

#[test]
fn pinning_joint_limit_exact_and_one_over() {
    let c = case("new-revision-mixed");
    assert_eq!(candidates(&c), 4);
    for one_over in [false, true] {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let raw: BTreeMap<_, _> = rows
            .provenance
            .iter()
            .map(|p| (p.raw_artifact_path.clone(), p.raw_byte_len as u64))
            .collect();
        let base = raw.values().sum::<u64>() + 48 * rows.dataset.candle_count as u64;
        let last = JOINT_PINNED_BYTES - 3 * FILE_BYTES - base + u64::from(one_over);
        assert!(last <= FILE_BYTES);
        for (i, len) in [FILE_BYTES, FILE_BYTES, FILE_BYTES, last]
            .into_iter()
            .enumerate()
        {
            complete(
                &f,
                i as i64,
                "candidate-result-v1",
                &pattern(len as usize, i as u8),
            );
        }
        if one_over {
            assert_eq!(
                refused_at(&mut f, Stage::Gate, "pin_budget_exceeded"),
                probe::Counts::default()
            );
        } else {
            let (result, ..) = run(&mut f);
            let pinned = result.unwrap();
            assert_eq!(
                pinned.byte_len() + 48 * rows.dataset.candle_count as u64,
                JOINT_PINNED_BYTES
            );
        }
    }
}

// ------------------------------------------------------------ 4b-3b candles

use crate::market::registry::InstrumentDraft;
use alpha_factor_forge::discovery_core::market_foundation::{SessionCalendar, Suspension};

/// The verified market preparation, built from the captured documents the
/// market consumer has just verified (the 4b-3c operation borrows them from
/// that verifier instead).
struct Support {
    calendar: SessionCalendar,
    listed_from_ms: Option<i64>,
    delisted_at_ms: Option<i64>,
    suspensions: Vec<Suspension>,
    coverage: Value,
}

impl Support {
    fn of(rows: &SourceRowsObservation) -> Self {
        observe_original_market(rows).expect("the market preparation verifies first");
        let calendar: SessionCalendar =
            serde_json::from_slice(rows.calendar.definition_json.as_bytes()).unwrap();
        let instrument: InstrumentDraft =
            serde_json::from_slice(rows.instrument.content_json.as_bytes()).unwrap();
        Self {
            calendar,
            listed_from_ms: instrument.listed_from,
            delisted_at_ms: instrument.delisted_at,
            suspensions: instrument.suspensions,
            coverage: serde_json::from_slice(rows.snapshot.coverage_json.as_bytes()).unwrap(),
        }
    }
    fn inputs(&self) -> pinning::SupportInputs<'_> {
        pinning::SupportInputs {
            calendar: &self.calendar,
            listed_from_ms: self.listed_from_ms,
            delisted_at_ms: self.delisted_at_ms,
            suspensions: &self.suspensions,
            coverage: &self.coverage,
        }
    }
}

/// Every candle row of the dataset, read independently and normalized.
fn independent_candles(f: &Actual, dataset_id: i64) -> Vec<repositories::Candle> {
    let mut stmt = f
        .conn()
        .prepare("SELECT timestamp, open, high, low, close, volume FROM candles WHERE dataset_id = ?1 ORDER BY timestamp")
        .unwrap();
    let rows = stmt
        .query_map([dataset_id], |r| {
            Ok(repositories::Candle {
                timestamp: r.get(0)?,
                open: r.get(1)?,
                high: r.get(2)?,
                low: r.get(3)?,
                close: r.get(4)?,
                volume: r.get(5)?,
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    crate::identity::normalize_dataset_candles(&rows).unwrap()
}

fn bits(c: &repositories::Candle) -> [u64; 6] {
    [
        c.timestamp as u64,
        c.open.to_bits(),
        c.high.to_bits(),
        c.low.to_bits(),
        c.close.to_bits(),
        c.volume.to_bits(),
    ]
}

#[test]
fn candle_pinning_binds_every_family_and_its_occupied_support() {
    for c in oracle()["cases"].as_array().unwrap() {
        let mut f = Actual::from_case(c);
        let rows = f.capture();
        let support = Support::of(&rows);
        let sql = snapshot(f.conn());
        reset();
        let plan = pinning::plan_files(&rows).unwrap();
        assert_eq!(
            probe::counts().candles,
            0,
            "measure and gate read no candle"
        );
        let pinned = pinning::pin_candles(f.conn(), &rows, &plan).unwrap();
        assert_eq!(probe::stage(), Some(Stage::Candles));
        let n = rows.dataset.candle_count as usize;
        let counts = probe::counts();
        assert_eq!(counts.candles, n, "{}: every row read once", c["id"]);
        assert_eq!(counts.opened, 0, "candle pinning opens no file");
        assert!(f.conn().is_autocommit(), "the read transaction ended");
        assert_eq!(pinned.dataset_id(), rows.dataset.id);
        assert_eq!(pinned.dataset_hash(), rows.dataset.dataset_hash);
        let expected: Vec<_> = independent_candles(&f, rows.dataset.id)
            .iter()
            .map(bits)
            .collect();
        let got: Vec<_> = pinned.candles().iter().map(bits).collect();
        assert_eq!(got, expected, "{}: exactly the normalized rows", c["id"]);

        pinning::check_occupied_support(&rows, &support.inputs(), &pinned).unwrap();
        assert_eq!(probe::stage(), Some(Stage::OccupiedSupport));
        let counts = probe::counts();
        assert_eq!(counts.expected, n, "the calendar expects every pinned bar");
        assert_eq!(
            (counts.candles, counts.opened),
            (n, 0),
            "the series is read once"
        );
        assert_eq!(probe::reason(), None);
        assert_eq!(
            snapshot(f.conn()),
            sql,
            "pinning never writes the workspace"
        );
    }
}

fn candle_refusal(f: &mut Actual, stage: Stage, reason: &str) -> probe::Counts {
    let rows = f.capture();
    reset();
    let result =
        pinning::plan_files(&rows).and_then(|plan| pinning::pin_candles(f.conn(), &rows, &plan));
    match result {
        Err(AppError::Other(code)) => assert_eq!(code, "original_input_pin_invalid"),
        Err(e) => panic!("unexpected error: {e}"),
        Ok(_) => panic!("expected {reason}"),
    }
    assert_eq!(
        (probe::stage(), probe::reason()),
        (Some(stage), Some(reason))
    );
    assert_eq!(probe::counts().opened, 0);
    probe::counts()
}

fn first_case() -> Value {
    oracle()["cases"][0].clone()
}

/// The dataset's middle candle row: (row id, timestamp).
fn middle(f: &Actual, dataset_id: i64) -> (i64, i64) {
    f.conn()
        .query_row(
            "SELECT id, timestamp FROM candles WHERE dataset_id = ?1 ORDER BY timestamp
              LIMIT 1 OFFSET (SELECT COUNT(*) / 2 FROM candles WHERE dataset_id = ?1)",
            [dataset_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

#[test]
fn candle_pinning_refusals_reach_their_stage_by_real_mutations() {
    let case = first_case();
    // (dataset row id, n, end_time) as captured.
    let dataset = |f: &mut Actual| {
        let rows = f.capture();
        (
            rows.dataset.id,
            rows.dataset.candle_count,
            rows.dataset.end_time,
        )
    };

    // An extra candle row outside the bounds: seen, because the read has no
    // time-range filter and reads one row past `n`.
    let mut f = Actual::from_case(&case);
    let d = dataset(&mut f);
    f.conn()
        .execute(
            "INSERT INTO candles(dataset_id,timestamp,open,high,low,close,volume) VALUES(?1,?2,1,1,1,1,1)",
            rusqlite::params![d.0, d.2 + 86_400_000 * 30],
        )
        .unwrap();
    let counts = candle_refusal(&mut f, Stage::Candles, "pin_candle_count_mismatch");
    assert_eq!(
        counts.candles as i64,
        d.1 + 1,
        "LIMIT n + 1 sees the extra row"
    );

    // A missing candle.
    let mut f = Actual::from_case(&case);
    let d = dataset(&mut f);
    let (id, _) = middle(&f, d.0);
    f.conn()
        .execute("DELETE FROM candles WHERE id = ?1", [id])
        .unwrap();
    let counts = candle_refusal(&mut f, Stage::Candles, "pin_candle_count_mismatch");
    assert_eq!(counts.candles as i64, d.1 - 1);

    // One candle value changed: bound by content.
    let mut f = Actual::from_case(&case);
    let d = dataset(&mut f);
    let (id, _) = middle(&f, d.0);
    f.conn()
        .execute("UPDATE candles SET close = close + 1 WHERE id = ?1", [id])
        .unwrap();
    candle_refusal(&mut f, Stage::Candles, "pin_dataset_hash_mismatch");

    // A timestamp moved off the calendar: the dataset row, the snapshot and the
    // campaign selection all bind the dataset hash, so the move is caught by
    // content at stage 3 (contract §9 as amended by 4b-3b).
    let mut f = Actual::from_case(&case);
    let d = dataset(&mut f);
    let (id, _) = middle(&f, d.0);
    f.conn()
        .execute(
            "UPDATE candles SET timestamp = timestamp + 1 WHERE id = ?1",
            [id],
        )
        .unwrap();
    candle_refusal(&mut f, Stage::Candles, "pin_dataset_hash_mismatch");

    // A connection already inside a transaction is refused, not extended.
    let mut f = Actual::from_case(&case);
    let rows = f.capture();
    let plan = pinning::plan_files(&rows).unwrap();
    f.conn().execute_batch("BEGIN").unwrap();
    reset();
    assert!(pinning::pin_candles(f.conn(), &rows, &plan).is_err());
    assert_eq!(
        (probe::stage(), probe::reason()),
        (Some(Stage::Candles), Some("pin_candles_unavailable"))
    );
    assert_eq!(probe::counts().candles, 0, "nothing read");
    assert!(
        !f.conn().is_autocommit(),
        "the caller's transaction is still open"
    );
    f.conn().execute_batch("ROLLBACK").unwrap();
}

#[test]
fn occupied_support_refuses_a_market_preparation_that_disagrees() {
    let mut f = Actual::from_case(&first_case());
    let rows = f.capture();
    let plan = pinning::plan_files(&rows).unwrap();
    let pinned = pinning::pin_candles(f.conn(), &rows, &plan).unwrap();
    let bar = pinned.candles()[pinned.candles().len() / 2].timestamp;
    let check = |support: &Support| {
        reset();
        let result = pinning::check_occupied_support(&rows, &support.inputs(), &pinned);
        assert!(result.is_err());
        assert_eq!(
            (probe::stage(), probe::reason()),
            (
                Some(Stage::OccupiedSupport),
                Some("pin_occupied_support_mismatch")
            )
        );
        assert_eq!((probe::counts().candles, probe::counts().opened), (0, 0));
    };

    // A suspension over one pinned bar: the calendar no longer expects it. The
    // coverage document alone would not notice (contract mutant: expected
    // timestamps taken from the coverage document instead of the calendar).
    let mut support = Support::of(&rows);
    support.suspensions.push(Suspension {
        from_ms: bar,
        to_ms_exclusive: bar + 1,
    });
    support.suspensions.sort_by_key(|s| s.from_ms);
    check(&support);

    // A listing that starts after the first pinned bar.
    let mut support = Support::of(&rows);
    support.listed_from_ms = Some(pinned.candles()[1].timestamp);
    check(&support);

    // A coverage document that differs from the recomputed report.
    let mut support = Support::of(&rows);
    let not_due = support.coverage["notDueCount"].as_i64().unwrap();
    support.coverage["notDueCount"] = json!(not_due + 1);
    check(&support);

    // The unchanged preparation passes.
    let support = Support::of(&rows);
    reset();
    pinning::check_occupied_support(&rows, &support.inputs(), &pinned).unwrap();
}

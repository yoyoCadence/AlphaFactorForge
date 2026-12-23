//! P13c-4b-3a controls: the bounded pinned file reader on real migrated,
//! file-backed workspaces. Raw provenance files come from the original
//! `record_raw`; result artifacts only from `ArtifactStore::put`,
//! `history::insert_artifact` and `history::complete_candidate`, or from a
//! directly inserted row where the row itself is the mutation.
use super::*;
use crate::db::repositories::{get_candles, Candle, Dataset};
use crate::research::confirmation_inputs::source_rows::graph::pinning::{
    self, probe, Stage, Support, FILE_BYTES, JOINT_PINNED_BYTES,
};
use alpha_factor_forge::discovery_core::market_foundation::{SessionCalendar, Suspension};

/// The calendar and instrument fields that the verified market preparation
/// holds, parsed here from the same original documents. Every family that uses
/// it is first verified by the original market consumer.
struct OwnedSupport {
    calendar: SessionCalendar,
    listed_from: Option<i64>,
    delisted_at: Option<i64>,
    suspensions: Vec<Suspension>,
}
impl OwnedSupport {
    fn of(rows: &SourceRowsObservation) -> Self {
        Self {
            calendar: serde_json::from_slice(rows.calendar.definition_json.as_bytes()).unwrap(),
            listed_from: rows.instrument.listed_from,
            delisted_at: rows.instrument.delisted_at,
            suspensions: serde_json::from_slice(rows.instrument.suspensions_json.as_bytes())
                .unwrap(),
        }
    }
    fn get(&self) -> Support<'_> {
        Support {
            calendar: &self.calendar,
            listed_from: self.listed_from,
            delisted_at: self.delisted_at,
            suspensions: &self.suspensions,
        }
    }
}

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
    let support = OwnedSupport::of(&rows);
    reset();
    let result = pinning::plan_files(&rows).and_then(|plan| {
        assert_eq!(
            probe::counts(),
            probe::Counts::default(),
            "measure and gate touch no file and read no candle"
        );
        let candles = pinning::pin_candles(f.conn(), &rows, &plan, &support.get())?;
        assert_eq!(probe::counts().opened, 0, "no file before files");
        assert_eq!(candles.candles().len() as u64, plan.candle_count());
        pinning::pin_files(&f.store, &plan)
    });
    (result, probe::stage(), probe::reason(), probe::counts())
}

/// Stages 1 to 4 on `rows` as given: a mutation of the candle table is made in
/// the workspace before, a mutation of a captured value on `rows` itself.
fn candles_of(
    f: &Actual,
    rows: &SourceRowsObservation,
    support: &OwnedSupport,
) -> (
    AppResult<pinning::PinnedCandles>,
    Option<Stage>,
    Option<&'static str>,
    probe::Counts,
) {
    reset();
    let result = pinning::plan_files(rows).and_then(|plan| {
        assert_eq!(probe::counts().candles, 0);
        pinning::pin_candles(f.conn(), rows, &plan, &support.get())
    });
    (result, probe::stage(), probe::reason(), probe::counts())
}

fn candles_refused(
    f: &Actual,
    rows: &SourceRowsObservation,
    support: &OwnedSupport,
    stage: Stage,
    reason: &str,
) -> probe::Counts {
    let (result, at, why, counts) = candles_of(f, rows, support);
    match result {
        Err(AppError::Other(code)) => assert_eq!(code, "original_input_pin_invalid"),
        Err(e) => panic!("unexpected error: {e}"),
        Ok(_) => panic!("expected {reason}"),
    }
    assert_eq!((at, why), (Some(stage), Some(reason)));
    assert_eq!(counts.opened, 0, "candle refusals open no file");
    counts
}

fn dataset_of(rows: &SourceRowsObservation) -> Dataset {
    let d = &rows.dataset;
    Dataset {
        id: Some(d.id),
        exchange: d.exchange.clone(),
        symbol: d.symbol.clone(),
        interval: d.interval.clone(),
        start_time: d.start_time,
        end_time: d.end_time,
        candle_count: d.candle_count,
        source: d.source.clone(),
        dataset_hash: d.dataset_hash.clone(),
    }
}

fn stored(f: &Actual, rows: &SourceRowsObservation) -> Vec<Candle> {
    get_candles(f.conn(), rows.dataset.id, i64::MIN, i64::MAX).unwrap()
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
        "727a7ff2a4e02ab1ff67bca8d7bab946a0c1361aa27ec0d8f86ab395366a37d9"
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
    let mine: Vec<_> = [Stage::Measure, Stage::Gate, Stage::Files]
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
    // the files stage reads each file into the buffer it keeps: no scratch
    let rows = f.capture();
    let plan = pinning::plan_files(&rows).unwrap();
    let (files, peak, live) = pinning::scratch::measure(|| pinning::pin_files(&f.store, &plan));
    let files = files.unwrap();
    assert!(live as u64 >= files.byte_len());
    assert!(
        peak - live as u64 <= 65536,
        "files scratch {}",
        peak - live as u64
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

#[test]
fn pinning_candles_of_all_four_families() {
    for c in oracle()["cases"].as_array().unwrap() {
        let mut f = Actual::from_case(c);
        let rows = f.capture();
        market::observe(&rows).unwrap();
        let support = OwnedSupport::of(&rows);
        let n = rows.dataset.candle_count as usize;
        let (result, at, why, counts) = candles_of(&f, &rows, &support);
        let pinned = result.unwrap();
        assert_eq!(
            (at, why),
            (Some(Stage::OccupiedSupport), None),
            "{}",
            c["id"]
        );
        assert_eq!(counts.candles, n, "each candle row decoded once");
        assert_eq!(counts.opened, 0);
        let expected =
            crate::identity::verify_dataset_identity(&dataset_of(&rows), &stored(&f, &rows))
                .unwrap();
        assert_eq!(pinned.candles().len(), n);
        for (a, b) in pinned.candles().iter().zip(&expected) {
            assert_eq!(
                (
                    a.timestamp,
                    a.open.to_bits(),
                    a.high.to_bits(),
                    a.low.to_bits(),
                    a.close.to_bits(),
                    a.volume.to_bits()
                ),
                (
                    b.timestamp,
                    b.open.to_bits(),
                    b.high.to_bits(),
                    b.low.to_bits(),
                    b.close.to_bits(),
                    b.volume.to_bits()
                )
            );
        }
        // the whole order, files after candles
        let (files, at, _, counts) = run(&mut f);
        files.unwrap();
        assert_eq!(at, Some(Stage::Files));
        assert_eq!(counts.candles, n);
    }
}

#[test]
fn pinning_candle_refusals_reach_their_stage() {
    let c = case("captured-old-revision");

    // a caller's open transaction is never extended
    {
        let f = Actual::from_case(&c);
        let mut f = f;
        let rows = f.capture();
        let support = OwnedSupport::of(&rows);
        f.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
        let counts = candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_candles_unavailable",
        );
        assert_eq!(counts.candles, 0);
        f.conn().execute_batch("ROLLBACK").unwrap();
    }
    // a value the original decoding cannot read
    {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let mid = stored(&f, &rows)[1].timestamp;
        f.conn()
            .execute(
                "UPDATE candles SET open='x' WHERE dataset_id=? AND timestamp=?",
                rusqlite::params![rows.dataset.id, mid],
            )
            .unwrap();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_candles_unavailable",
        );
    }
    // an extra row outside the dataset's bounds is seen, not filtered away
    {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let last = stored(&f, &rows).last().unwrap().clone();
        f.conn()
            .execute(
                "INSERT INTO candles(dataset_id,timestamp,open,high,low,close,volume) VALUES(?,?,?,?,?,?,?)",
                rusqlite::params![rows.dataset.id, rows.dataset.end_time + 1, last.open, last.high, last.low, last.close, last.volume],
            )
            .unwrap();
        let counts = candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_candle_count_mismatch",
        );
        assert_eq!(
            counts.candles,
            rows.dataset.candle_count as usize + 1,
            "one row past n, then stop"
        );
    }
    // a missing candle
    {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let mid = stored(&f, &rows)[1].timestamp;
        f.conn()
            .execute(
                "DELETE FROM candles WHERE dataset_id=? AND timestamp=?",
                rusqlite::params![rows.dataset.id, mid],
            )
            .unwrap();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_candle_count_mismatch",
        );
    }
    // one value changed
    {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let mid = stored(&f, &rows)[1].timestamp;
        f.conn()
            .execute(
                "UPDATE candles SET close=close+1 WHERE dataset_id=? AND timestamp=?",
                rusqlite::params![rows.dataset.id, mid],
            )
            .unwrap();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_dataset_hash_mismatch",
        );
    }
    // a legacy dataset hash has no special case
    {
        let mut f = Actual::from_case(&c);
        let mut rows = f.capture();
        let support = OwnedSupport::of(&rows);
        rows.dataset.dataset_hash = "legacy-unversioned".into();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::Candles,
            "pin_dataset_hash_mismatch",
        );
    }
    // a timestamp moved off the calendar, with the hash recomputed so that
    // only the occupied support can see it
    {
        let mut f = Actual::from_case(&c);
        let mut rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let mid = stored(&f, &rows)[1].timestamp;
        f.conn()
            .execute(
                "UPDATE candles SET timestamp=timestamp+1 WHERE dataset_id=? AND timestamp=?",
                rusqlite::params![rows.dataset.id, mid],
            )
            .unwrap();
        rows.dataset.dataset_hash =
            crate::identity::dataset_content_hash(&dataset_of(&rows), &stored(&f, &rows)).unwrap();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::OccupiedSupport,
            "pin_occupied_support_mismatch",
        );
    }
    // the same off-calendar timestamp with the coverage document rewritten to
    // the report it now produces: only the timestamp equality can see it
    {
        use alpha_factor_forge::discovery_core::market_foundation::{
            audit_coverage, expected_bar_starts, CoverageRequest, ExpectedRangeRequest,
        };
        let mut f = Actual::from_case(&c);
        let mut rows = f.capture();
        let support = OwnedSupport::of(&rows);
        let mid = stored(&f, &rows)[1].timestamp;
        f.conn()
            .execute(
                "UPDATE candles SET timestamp=timestamp+1 WHERE dataset_id=? AND timestamp=?",
                rusqlite::params![rows.dataset.id, mid],
            )
            .unwrap();
        let moved = stored(&f, &rows);
        rows.dataset.dataset_hash =
            crate::identity::dataset_content_hash(&dataset_of(&rows), &moved).unwrap();
        let expected = expected_bar_starts(&ExpectedRangeRequest {
            calendar: &support.calendar,
            interval: &rows.snapshot.interval,
            from_ms: rows.dataset.start_time,
            to_ms_exclusive: rows.dataset.end_time + 1,
            listed_from_ms: support.listed_from,
            delisted_at_ms: support.delisted_at,
            suspensions: &support.suspensions,
        });
        let observed: Vec<i64> = moved.iter().map(|c| c.timestamp).collect();
        let report = audit_coverage(&CoverageRequest {
            interval: &rows.snapshot.interval,
            expected: &expected.timestamps,
            observed: &observed,
            as_of_ms: rows.snapshot.as_of,
        });
        let text = serde_json::to_vec(&report).unwrap();
        rows.snapshot.coverage_json =
            crate::research::confirmation_inputs::original_json::OriginalJson::parse(&text)
                .unwrap();
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::OccupiedSupport,
            "pin_occupied_support_mismatch",
        );
    }
    // a coverage report that differs from the captured one (another data cut)
    {
        let mut f = Actual::from_case(&c);
        let mut rows = f.capture();
        let support = OwnedSupport::of(&rows);
        rows.snapshot.as_of = rows.dataset.start_time;
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::OccupiedSupport,
            "pin_occupied_support_mismatch",
        );
    }
    // a calendar that expects other bars
    {
        let mut f = Actual::from_case(&c);
        let rows = f.capture();
        let mut support = OwnedSupport::of(&rows);
        support.suspensions = vec![Suspension {
            from_ms: rows.dataset.start_time,
            to_ms_exclusive: rows.dataset.start_time + 1,
        }];
        candles_refused(
            &f,
            &rows,
            &support,
            Stage::OccupiedSupport,
            "pin_occupied_support_mismatch",
        );
    }
}

// ------------------------------------------------------------ 4b-3c: the operation

/// `Tpin` of §2.2 as amended, written again from the contract.
fn tpin(n: u64) -> u64 {
    let sort = 48 * (n - n / 2).max(n.min(8_000_000 / 48));
    (48 * n + sort).max(88 * n).max(8 * ((1 << 19) + (1 << 20))) + 65536
}

/// `Wpin` of §2.2: every distinct file once and the dataset preimage once.
fn wpin(rows: &SourceRowsObservation, file_bytes: u64) -> u64 {
    let d = &rows.dataset;
    let s = (d.exchange.len() + d.symbol.len() + d.interval.len()) as u64;
    file_bytes + 19 + 109 + s + 48 * d.candle_count as u64
}

fn completed(c: &Value) -> Actual {
    let f = Actual::from_case(c);
    for i in 0..candidates(c) {
        let kind = if i % 2 == 0 {
            "candidate-result-v1"
        } else {
            "candidate-result-v2"
        };
        complete(&f, i, kind, &pattern(500 + i as usize * 71, i as u8));
    }
    f
}

#[test]
fn pinning_operation_on_all_four_families_within_pin_wpin_and_tpin() {
    assert_eq!(tpin(1_000_000), 88_065_536);
    for c in oracle()["cases"].as_array().unwrap() {
        let mut f = completed(c);
        let rows = f.capture();
        let (_, support) = market::observe_with_support(&rows).unwrap();
        let before = f.artifacts();
        reset();
        let (result, peak, live) = pinning::scratch::measure(|| {
            pinning::pin_inputs(f.conn(), &f.store, &rows, &support.get())
        });
        let pinned = result.unwrap();
        assert_eq!(
            (probe::stage(), probe::reason()),
            (Some(Stage::Finish), None),
            "{}",
            c["id"]
        );
        let n = rows.dataset.candle_count as u64;
        let counts = probe::counts();
        let files = pinned.files().byte_len();
        // Pin, as gated and as held
        assert_eq!(pinned.pinned_bytes(), files + 48 * n);
        assert_eq!(pinned.candles().len() as u64, n);
        assert_eq!(pinned.files().len(), pinned.bindings().len());
        // Wpin, counted where the hashing happens
        assert_eq!(
            (counts.hashed + counts.hashed_dataset) as u64,
            wpin(&rows, files)
        );
        assert_eq!(counts.candles as u64, n);
        assert_eq!(counts.opened, pinned.bindings().len());
        // the streamed preimage hashes exactly what the original encoder does
        assert_eq!(
            crate::identity::dataset_content_hash(&dataset_of(&rows), pinned.candles()).unwrap(),
            rows.dataset.dataset_hash
        );
        // measured: what is still held covers Pin, and the peak stays within Pin + Tpin
        assert!(live as u64 >= pinned.pinned_bytes(), "{}", c["id"]);
        assert!(
            peak <= pinned.pinned_bytes() + tpin(n) + 65536,
            "{} {peak}",
            c["id"]
        );
        assert_eq!(f.artifacts(), before);
        // every row naming a path is bound
        let names: usize = pinned.bindings().iter().map(|b| b.names().len()).sum();
        assert_eq!(names, rows.provenance.len() + rows.artifacts.len());
        // the recheck accepts an unchanged graph
        pinning::recheck_pinned(&pinned, &f.capture()).unwrap();
    }
}

/// A dataset of `n` hourly candles imported by the original producer beside the
/// family's own, with the captured rows pointed at it and its coverage document
/// the one the original snapshot producer would write.
fn large(n: i64) -> (Actual, SourceRowsObservation, market::VerifiedSupport) {
    use alpha_factor_forge::discovery_core::market_foundation::{
        audit_coverage, expected_bar_starts, CoverageRequest, ExpectedRangeRequest,
    };
    let c = case("captured-old-revision");
    let mut f = Actual::from_case(&c);
    let mut rows = f.capture();
    let (_, support) = market::observe_with_support(&rows).unwrap();
    let start = rows.dataset.start_time;
    let candles: Vec<Candle> = (0..n)
        .map(|i| Candle {
            timestamp: start + i * 3_600_000,
            open: 1.0 + i as f64,
            high: 2.0 + i as f64,
            low: 0.5,
            close: 1.5,
            volume: if i % 7 == 0 { -0.0 } else { 10.0 },
        })
        .collect();
    let mut ds = dataset_of(&rows);
    ds.id = None;
    ds.symbol = "LARGEUSDT".into();
    ds.end_time = start + (n - 1) * 3_600_000;
    ds.candle_count = n;
    ds.dataset_hash = crate::identity::dataset_content_hash(&ds, &candles).unwrap();
    let id = repositories::import_dataset_with_candles(f.conn_mut(), &ds, &candles).unwrap();
    drop(candles);
    rows.dataset.id = id;
    rows.dataset.symbol = ds.symbol;
    rows.dataset.end_time = ds.end_time;
    rows.dataset.candle_count = n;
    rows.dataset.dataset_hash = ds.dataset_hash;
    rows.snapshot.as_of = ds.end_time + 24 * 3_600_000;
    let s = support.get();
    let expected = expected_bar_starts(&ExpectedRangeRequest {
        calendar: s.calendar,
        interval: &rows.snapshot.interval,
        from_ms: start,
        to_ms_exclusive: rows.dataset.end_time + 1,
        listed_from_ms: s.listed_from,
        delisted_at_ms: s.delisted_at,
        suspensions: s.suspensions,
    });
    let report = audit_coverage(&CoverageRequest {
        interval: &rows.snapshot.interval,
        expected: &expected.timestamps,
        observed: &expected.timestamps,
        as_of_ms: rows.snapshot.as_of,
    });
    rows.snapshot.coverage_json =
        crate::research::confirmation_inputs::original_json::OriginalJson::parse(
            &serde_json::to_vec(&report).unwrap(),
        )
        .unwrap();
    (f, rows, support)
}

#[test]
fn pinning_candle_scratch_stays_within_tpin_at_large_n() {
    // 131073 is one past a power of two: every growing vector has just doubled.
    for n in [131_073i64, 300_000] {
        let (f, rows, support) = large(n);
        let plan = pinning::plan_files(&rows).unwrap();
        reset();
        let (result, peak, live) = pinning::scratch::measure(|| {
            pinning::pin_candles(f.conn(), &rows, &plan, &support.get())
        });
        let pinned = result.unwrap();
        let n = n as u64;
        assert_eq!(pinned.candles().len() as u64, n);
        assert!(live as u64 >= 48 * n);
        let scratch = peak - live as u64;
        assert!(
            scratch <= tpin(n),
            "n={n} scratch={scratch} tpin={}",
            tpin(n)
        );
        assert_eq!(
            crate::identity::dataset_content_hash(&dataset_of(&rows), pinned.candles()).unwrap(),
            rows.dataset.dataset_hash,
            "negative zero hashes as zero in both encoders"
        );
    }
}

#[test]
fn pinning_refusals_stay_within_tpin_and_hold_nothing() {
    let c = case("captured-old-revision");
    // candles: a missing row; files: a changed byte. Both leave nothing pinned.
    for at_files in [false, true] {
        let mut f = completed(&c);
        let rows = f.capture();
        let (_, support) = market::observe_with_support(&rows).unwrap();
        if at_files {
            let a = &rows.artifacts[0];
            let path = store_file(&f, &a.relative_path);
            let mut bytes = fs::read(&path).unwrap();
            bytes[0] ^= 1;
            fs::write(&path, bytes).unwrap();
        } else {
            let mid = stored(&f, &rows)[1].timestamp;
            f.conn_mut()
                .execute(
                    "DELETE FROM candles WHERE dataset_id=? AND timestamp=?",
                    rusqlite::params![rows.dataset.id, mid],
                )
                .unwrap();
        }
        reset();
        // the error's own diagnostic string is dropped inside the measurement
        let (refused, peak, live) = pinning::scratch::measure(|| {
            pinning::pin_inputs(f.conn(), &f.store, &rows, &support.get()).is_err()
        });
        assert!(refused);
        let expected = if at_files {
            (Some(Stage::Files), Some("pin_file_hash_mismatch"))
        } else {
            (Some(Stage::Candles), Some("pin_candle_count_mismatch"))
        };
        assert_eq!((probe::stage(), probe::reason()), expected);
        assert!(live <= 0, "a refusal holds nothing: {live}");
        let plan = pinning::plan_files(&rows).unwrap();
        let n = rows.dataset.candle_count as u64;
        assert!(peak <= plan.pinned_bytes() + tpin(n) + 65536);
    }
}

#[test]
fn pinning_recheck_refuses_stale_bindings() {
    let c = case("captured-old-revision");
    let mut f = completed(&c);
    let rows = f.capture();
    let (_, support) = market::observe_with_support(&rows).unwrap();
    let pinned = pinning::pin_inputs(f.conn(), &f.store, &rows, &support.get()).unwrap();
    let stale = |changed: &SourceRowsObservation| {
        reset();
        match pinning::recheck_pinned(&pinned, changed) {
            Err(AppError::Other(code)) => assert_eq!(code, "original_input_pin_invalid"),
            other => panic!("expected pin_stale, got {other:?}"),
        }
        assert_eq!(probe::reason(), Some("pin_stale"));
        assert_eq!(probe::counts(), probe::Counts::default(), "nothing reread");
    };
    // a changed dataset row
    for edit in 0..4 {
        let mut changed = rows.clone();
        match edit {
            0 => changed.dataset.dataset_hash = format!("dataset-content-v2:{}", "0".repeat(64)),
            1 => changed.dataset.candle_count += 1,
            2 => changed.dataset.end_time += 1,
            _ => changed.dataset.id += 1,
        }
        stale(&changed);
    }
    // a changed artifact row
    let mut changed = rows.clone();
    changed.artifacts[0].byte_len += 1;
    stale(&changed);
    // a changed snapshot source set
    let mut changed = rows.clone();
    changed.provenance.pop();
    stale(&changed);
    // one more result artifact row (taken from another real workspace)
    let mut other = Actual::from_case(&c);
    complete(&other, 0, "candidate-result-v1", &pattern(999, 7));
    let extra = other.capture().artifacts.pop().unwrap();
    let mut with_extra = rows.clone();
    with_extra.artifacts.push(extra);
    stale(&with_extra);
    // the unchanged graph passes, recaptured from the workspace
    pinning::recheck_pinned(&pinned, &f.capture()).unwrap();
}

#[test]
fn pinning_recheck_binds_every_row_naming_a_path() {
    // A result row naming a raw file's path, hash and length leaves the path's
    // file binding the same and only adds a row that names it: still stale.
    let (mut f, rows) = json_family();
    let (_, support) = market::observe_with_support(&rows).unwrap();
    let pinned = pinning::pin_inputs(f.conn(), &f.store, &rows, &support.get()).unwrap();
    let raw = rows
        .provenance
        .iter()
        .find(|p| p.raw_media_type == "application/json")
        .unwrap();
    let mut named = rows.clone();
    named.artifacts.push(ArtifactRow {
        id: 1_000_000,
        sha256: raw.raw_sha256.clone(),
        kind: "candidate-result-v1".into(),
        byte_len: raw.raw_byte_len,
        relative_path: raw.raw_artifact_path.clone(),
    });
    reset();
    assert!(pinning::recheck_pinned(&pinned, &named).is_err());
    assert_eq!(probe::reason(), Some("pin_stale"));
    pinning::recheck_pinned(&pinned, &f.capture()).unwrap();
}

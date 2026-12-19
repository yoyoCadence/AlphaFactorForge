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

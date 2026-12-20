//! P13c-4b-3 input pinning: the file reader (4b-3a), candle pinning (4b-3b), and the
//! operation with its final recheck (4b-3c)
//! (docs/plans/research-original-input-pinning-v1.md §2, §3, §4, §5).
//!
//! Reads the raw provenance files and the attempt result artifacts that the
//! sealed row graph names, into owned immutable buffers. `measure` and `gate`
//! look only at the captured rows; `files` opens one file at a time in ascending
//! path byte order, checks its length on the open handle before allocating,
//! reads exactly that many bytes plus one end-of-file read, and hashes the
//! buffer. Only the buffers are claimed: nothing about the files after the read.
//! `ArtifactStore::read` is never used.
//!
//! `candles` reads the dataset's candles in one `DEFERRED` transaction with no
//! time-range filter and recomputes the `dataset-content-v2` hash;
//! `occupied_support` recomputes the expected bar starts from the verified
//! calendar and instrument and requires them to be exactly the pinned
//! timestamps, with a coverage report equal to the captured one. Every refusal
//! is the one static `original_input_pin_invalid`.
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use alpha_factor_forge::discovery_core::market_foundation::{
    audit_coverage, expected_bar_starts, CoverageRequest, ExpectedRangeRequest, SessionCalendar,
    Suspension,
};
use rusqlite::Connection;

use super::SourceRowsObservation;
use crate::db::repositories::Candle;
use crate::error::{AppError, AppResult};
use crate::identity::{
    normalize_dataset_candles, DATASET_FIELD_MAPPING_VERSION, DATASET_HASH_VERSION,
};
use crate::market::provenance::RAW_MEDIA_TYPES;
use crate::research::artifacts::ArtifactStore;
use crate::research::{CANDIDATE_RESULT_VERSION, CANDIDATE_RESULT_VERSION_V2};

const DIAGNOSTIC: &str = "original_input_pin_invalid";
/// Bytes per pinned file `F` (§2): the largest retrieval cap any fetcher uses.
pub(in crate::research::confirmation_inputs) const FILE_BYTES: u64 = 67_108_864;
/// Joint pinned bytes `J` (§2): every distinct file plus `48n`.
pub(in crate::research::confirmation_inputs) const JOINT_PINNED_BYTES: u64 = 268_435_456;
const CANDLE_BYTES: u64 = 48;
const MAX_CANDLES: i64 = 1_000_000;
const MAX_RAW_FILES: usize = 1024;
const MAX_RESULT_ARTIFACTS: usize = 4096;
const RESULT_EXTENSION: &str = "json";

fn invalid() -> AppError {
    AppError::Other(DIAGNOSTIC.into())
}

// ------------------------------------------------------------ stages and tap

/// The fixed stage order of §3.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    Measure,
    Gate,
    Candles,
    OccupiedSupport,
    Files,
    Finish,
}

impl Stage {
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::Measure => "measure",
            Stage::Gate => "gate",
            Stage::Candles => "candles",
            Stage::OccupiedSupport => "occupied_support",
            Stage::Files => "files",
            Stage::Finish => "finish",
        }
    }
}

fn enter(stage: Stage) {
    #[cfg(test)]
    probe::STAGE.with(|s| s.set(Some(stage)));
    let _ = stage;
}

/// A refusal reason exists only in the test tap; the caller sees one diagnostic.
fn refuse(reason: &'static str) -> AppError {
    #[cfg(test)]
    probe::REASON.with(|r| r.set(Some(reason)));
    let _ = reason;
    invalid()
}

fn require(ok: bool, reason: &'static str) -> AppResult<()> {
    if ok {
        Ok(())
    } else {
        Err(refuse(reason))
    }
}

/// Counted where the work happens, never from a formula.
mod count {
    pub(super) fn opened() {
        #[cfg(test)]
        super::probe::COUNTS.with(|c| {
            let mut v = c.get();
            v.opened += 1;
            c.set(v);
        });
    }
    pub(super) fn allocated(_n: usize) {
        #[cfg(test)]
        super::probe::COUNTS.with(|c| {
            let mut v = c.get();
            v.allocated += _n;
            c.set(v);
        });
    }
    pub(super) fn hashed(_n: usize) {
        #[cfg(test)]
        super::probe::COUNTS.with(|c| {
            let mut v = c.get();
            v.hashed += _n;
            c.set(v);
        });
    }
    pub(super) fn hashed_dataset(_n: usize) {
        #[cfg(test)]
        super::probe::COUNTS.with(|c| {
            let mut v = c.get();
            v.hashed_dataset += _n;
            c.set(v);
        });
    }
    pub(super) fn candle() {
        #[cfg(test)]
        super::probe::COUNTS.with(|c| {
            let mut v = c.get();
            v.candles += 1;
            c.set(v);
        });
    }
}

#[cfg(test)]
pub(crate) mod probe {
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    pub(crate) struct Counts {
        pub(crate) opened: usize,
        pub(crate) allocated: usize,
        pub(crate) hashed: usize,
        /// Candle rows decoded from the workspace.
        pub(crate) candles: usize,
        /// Bytes of the `dataset-content-v2` preimage hashed.
        pub(crate) hashed_dataset: usize,
    }

    thread_local! {
        pub(crate) static STAGE: Cell<Option<super::Stage>> = const { Cell::new(None) };
        pub(crate) static REASON: Cell<Option<&'static str>> = const { Cell::new(None) };
        pub(crate) static COUNTS: Cell<Counts> = const {
            Cell::new(Counts {
                opened: 0,
                allocated: 0,
                hashed: 0,
                candles: 0,
                hashed_dataset: 0,
            })
        };
    }

    pub(crate) fn reset() {
        STAGE.with(|s| s.set(None));
        REASON.with(|r| r.set(None));
        COUNTS.with(|c| c.set(Counts::default()));
    }
    pub(crate) fn stage() -> Option<super::Stage> {
        STAGE.with(Cell::get)
    }
    pub(crate) fn reason() -> Option<&'static str> {
        REASON.with(Cell::get)
    }
    pub(crate) fn counts() -> Counts {
        COUNTS.with(Cell::get)
    }

    type Hook = Box<dyn FnMut(&std::path::Path)>;
    thread_local! {
        static AFTER_LENGTH_CHECK: std::cell::RefCell<Option<Hook>> =
            const { std::cell::RefCell::new(None) };
    }
    /// Runs `hook` on every file after its handle passed the length check and
    /// its buffer was reserved, until `clear_hook`: a file that changes under
    /// the reader.
    pub(crate) fn after_length_check(hook: impl FnMut(&std::path::Path) + 'static) {
        AFTER_LENGTH_CHECK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    }
    pub(crate) fn clear_hook() {
        AFTER_LENGTH_CHECK.with(|h| *h.borrow_mut() = None);
    }
    pub(super) fn length_checked(path: &std::path::Path) {
        AFTER_LENGTH_CHECK.with(|h| {
            if let Some(hook) = h.borrow_mut().as_mut() {
                hook(path);
            }
        });
    }
}

/// Test builds only: the binary's allocator, counting this thread's live heap
/// bytes while a measurement is on, so the guard measures scratch rather than
/// computing it from a formula (§9). Off, it only forwards to the system.
#[cfg(test)]
pub(crate) mod scratch {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    struct Counting;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static LIVE: Cell<i64> = const { Cell::new(0) };
        static PEAK: Cell<i64> = const { Cell::new(0) };
    }

    fn track(delta: i64) {
        let _ = ON.try_with(|on| {
            if on.get() {
                let _ = LIVE.try_with(|live| {
                    let now = live.get() + delta;
                    live.set(now);
                    let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
                });
            }
        });
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                track(layout.size() as i64);
            }
            p
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(layout) };
            if !p.is_null() {
                track(layout.size() as i64);
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            unsafe { System.dealloc(p, layout) };
            track(-(layout.size() as i64));
        }
        unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // A moving realloc holds both blocks at once; count that peak.
            track(new_size as i64);
            let q = unsafe { System.realloc(p, layout, new_size) };
            if q.is_null() {
                track(-(new_size as i64));
            } else {
                track(-(layout.size() as i64));
            }
            q
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// Runs `f` with counting on: its result, the highest live heap bytes
    /// reached above the start, and the bytes still live at the end.
    pub(crate) fn measure<T>(f: impl FnOnce() -> T) -> (T, u64, i64) {
        LIVE.with(|l| l.set(0));
        PEAK.with(|p| p.set(0));
        ON.with(|on| on.set(true));
        let result = f();
        ON.with(|on| on.set(false));
        let peak = PEAK.with(Cell::get).max(0) as u64;
        (result, peak, LIVE.with(Cell::get))
    }
}

// ------------------------------------------------------------ measure and gate

/// A captured row that names a pinned path (§6: "every row naming the path").
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::research::confirmation_inputs) enum RowName {
    /// A `market_raw_provenance` row by id.
    Raw(i64),
    /// A `research_artifacts` row by id.
    Result(i64),
}

/// One distinct pinned path, as every row naming it agrees.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct FileBinding {
    path: String,
    sha256: String,
    byte_len: u64,
    names: Vec<RowName>,
}

impl FileBinding {
    pub(in crate::research::confirmation_inputs) fn path(&self) -> &str {
        &self.path
    }
    pub(in crate::research::confirmation_inputs) fn sha256(&self) -> &str {
        &self.sha256
    }
    pub(in crate::research::confirmation_inputs) fn byte_len(&self) -> u64 {
        self.byte_len
    }
    /// Every row naming the path, ascending.
    pub(in crate::research::confirmation_inputs) fn names(&self) -> &[RowName] {
        &self.names
    }
}

/// What `measure` and `gate` admitted: the distinct files in ascending path
/// byte order and the totals of §2.2.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct FilePlan {
    files: Vec<FileBinding>,
    file_bytes: u64,
    candle_count: u64,
    pinned_bytes: u64,
}

impl FilePlan {
    pub(in crate::research::confirmation_inputs) fn files(&self) -> &[FileBinding] {
        &self.files
    }
    pub(in crate::research::confirmation_inputs) fn file_bytes(&self) -> u64 {
        self.file_bytes
    }
    pub(in crate::research::confirmation_inputs) fn candle_count(&self) -> u64 {
        self.candle_count
    }
    /// `Pin = Σ byte_len + 48n`.
    pub(in crate::research::confirmation_inputs) fn pinned_bytes(&self) -> u64 {
        self.pinned_bytes
    }
}

fn lower_hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<sha[..2]>/<sha>.<extension>` with a lower-hex hash, nothing else.
fn store_path(sha256: &str, extension: &str, path: &str) -> bool {
    lower_hex64(sha256) && path == format!("{}/{}.{}", &sha256[..2], sha256, extension)
}

type Measured = BTreeMap<String, (String, u64, Vec<RowName>)>;

fn bind(
    files: &mut Measured,
    path: &str,
    sha256: &str,
    byte_len: i64,
    name: RowName,
) -> AppResult<()> {
    let byte_len = u64::try_from(byte_len).map_err(|_| refuse("pin_row_shape_invalid"))?;
    match files.get_mut(path) {
        Some(existing) => {
            require(
                existing.0 == sha256 && existing.1 == byte_len,
                "pin_row_shape_invalid",
            )?;
            existing.2.push(name);
            Ok(())
        }
        None => {
            files.insert(path.to_owned(), (sha256.to_owned(), byte_len, vec![name]));
            Ok(())
        }
    }
}

/// Stages 1 and 2 for the files: the captured rows only, no file opened, no
/// candle read, no pinned buffer allocated.
pub(in crate::research::confirmation_inputs) fn plan_files(
    rows: &SourceRowsObservation,
) -> AppResult<FilePlan> {
    enter(Stage::Measure);
    let files = measure(rows)?;
    let candles = rows.dataset.candle_count;

    enter(Stage::Gate);
    let over = || refuse("pin_budget_exceeded");
    require(
        rows.provenance.len() <= MAX_RAW_FILES
            && rows.artifacts.len() <= MAX_RESULT_ARTIFACTS
            && candles <= MAX_CANDLES,
        "pin_budget_exceeded",
    )?;
    let mut file_bytes = 0u64;
    for (_, byte_len, _) in files.values() {
        require(*byte_len <= FILE_BYTES, "pin_budget_exceeded")?;
        file_bytes = file_bytes.checked_add(*byte_len).ok_or_else(over)?;
    }
    let candle_count = candles as u64;
    let pinned_bytes = candle_count
        .checked_mul(CANDLE_BYTES)
        .and_then(|c| c.checked_add(file_bytes))
        .ok_or_else(over)?;
    require(pinned_bytes <= JOINT_PINNED_BYTES, "pin_budget_exceeded")?;
    Ok(FilePlan {
        files: file_bindings(files),
        file_bytes,
        candle_count,
        pinned_bytes,
    })
}

fn file_bindings(files: Measured) -> Vec<FileBinding> {
    files
        .into_iter()
        .map(|(path, (sha256, byte_len, mut names))| {
            names.sort_unstable();
            FileBinding {
                path,
                sha256,
                byte_len,
                names,
            }
        })
        .collect()
}

/// The row checks of `measure`, shared with the final recheck.
fn measure(rows: &SourceRowsObservation) -> AppResult<Measured> {
    let mut files = Measured::new();
    for p in &rows.provenance {
        let extension = RAW_MEDIA_TYPES
            .iter()
            .find(|(media, _)| *media == p.raw_media_type)
            .map(|(_, extension)| *extension);
        require(
            extension.is_some_and(|e| store_path(&p.raw_sha256, e, &p.raw_artifact_path)),
            "pin_row_shape_invalid",
        )?;
        bind(
            &mut files,
            &p.raw_artifact_path,
            &p.raw_sha256,
            p.raw_byte_len,
            RowName::Raw(p.id),
        )?;
    }
    for a in &rows.artifacts {
        require(
            (a.kind == CANDIDATE_RESULT_VERSION || a.kind == CANDIDATE_RESULT_VERSION_V2)
                && store_path(&a.sha256, RESULT_EXTENSION, &a.relative_path),
            "pin_row_shape_invalid",
        )?;
        bind(
            &mut files,
            &a.relative_path,
            &a.sha256,
            a.byte_len,
            RowName::Result(a.id),
        )?;
    }
    require(rows.dataset.candle_count >= 1, "pin_row_shape_invalid")?;
    Ok(files)
}

// ------------------------------------------------------------ candles

/// What `occupied_support` takes from the verified market preparation: the
/// validated calendar and the instrument's listing window and suspensions.
pub(in crate::research::confirmation_inputs) struct Support<'a> {
    pub(in crate::research::confirmation_inputs) calendar: &'a SessionCalendar,
    pub(in crate::research::confirmation_inputs) listed_from: Option<i64>,
    pub(in crate::research::confirmation_inputs) delisted_at: Option<i64>,
    pub(in crate::research::confirmation_inputs) suspensions: &'a [Suspension],
}

/// The dataset's normalized candles, read once and owned.
#[derive(Debug)]
pub(in crate::research::confirmation_inputs) struct PinnedCandles {
    // `Arc::from(Vec)` would copy every candle; wrapping the vector moves it.
    candles: Arc<Vec<Candle>>,
}

impl PinnedCandles {
    pub(in crate::research::confirmation_inputs) fn candles(&self) -> &[Candle] {
        &self.candles
    }
}

/// Stages 3 and 4, after `plan_files` and before `pin_files`. `conn` must not
/// be inside a transaction: pinning never extends a caller's transaction.
pub(in crate::research::confirmation_inputs) fn pin_candles(
    conn: &Connection,
    rows: &SourceRowsObservation,
    plan: &FilePlan,
    support: &Support<'_>,
) -> AppResult<PinnedCandles> {
    enter(Stage::Candles);
    let candles = read_candles(conn, rows, plan.candle_count)?;
    enter(Stage::OccupiedSupport);
    occupied_support(rows, &candles, support)?;
    Ok(PinnedCandles {
        candles: Arc::new(candles),
    })
}

fn read_candles(conn: &Connection, rows: &SourceRowsObservation, n: u64) -> AppResult<Vec<Candle>> {
    let unavailable = |_| refuse("pin_candles_unavailable");
    require(conn.is_autocommit(), "pin_candles_unavailable")?;
    let d = &rows.dataset;
    require(n == d.candle_count as u64, "pin_candle_count_mismatch")?;
    let len = usize::try_from(n).map_err(|_| refuse("pin_candle_count_mismatch"))?;
    let decoded = {
        let tx = conn.unchecked_transaction().map_err(unavailable)?;
        let mut statement = tx
            .prepare(
                "SELECT timestamp, open, high, low, close, volume FROM candles
                 WHERE dataset_id = ?1 ORDER BY timestamp ASC LIMIT ?2",
            )
            .map_err(unavailable)?;
        let mut found = statement
            .query(rusqlite::params![d.id, n as i64 + 1])
            .map_err(unavailable)?;
        let mut decoded = Vec::new();
        decoded
            .try_reserve_exact(len)
            .map_err(|_| refuse("pin_candles_unavailable"))?;
        while let Some(r) = found.next().map_err(unavailable)? {
            count::candle();
            // One row past `n` is enough to refuse; it is never kept.
            require(decoded.len() < len, "pin_candle_count_mismatch")?;
            decoded.push(Candle {
                timestamp: r.get(0).map_err(unavailable)?,
                open: r.get(1).map_err(unavailable)?,
                high: r.get(2).map_err(unavailable)?,
                low: r.get(3).map_err(unavailable)?,
                close: r.get(4).map_err(unavailable)?,
                volume: r.get(5).map_err(unavailable)?,
            });
        }
        drop(found);
        drop(statement);
        tx.rollback().map_err(unavailable)?;
        decoded
    };
    require(decoded.len() == len, "pin_candle_count_mismatch")?;
    // The original normalization; the decoded rows go before the hash.
    let normalized =
        normalize_dataset_candles(&decoded).map_err(|_| refuse("pin_dataset_hash_mismatch"))?;
    drop(decoded);
    // A legacy or any other value is a mismatch with no special case.
    let hash = dataset_content_hash(d, &normalized);
    require(
        hash.is_some_and(|h| h == d.dataset_hash),
        "pin_dataset_hash_mismatch",
    )?;
    Ok(normalized)
}

/// The `dataset-content-v2` hash of the captured dataset row over candles that
/// `normalize_dataset_candles` already normalized, streamed into the hasher.
/// `identity.rs` is source-pinned and builds the whole preimage in a growing
/// vector (up to three times its size at once); streaming hashes the same bytes
/// with no scratch. Every positive control compares it with the original hash.
fn dataset_content_hash(d: &super::DatasetRow, normalized: &[Candle]) -> Option<String> {
    struct Stream {
        hasher: Sha256,
        bytes: usize,
    }
    impl Stream {
        fn put(&mut self, bytes: &[u8]) {
            self.hasher.update(bytes);
            self.bytes += bytes.len();
        }
        fn text(&mut self, value: &str) -> Option<()> {
            self.put(&u32::try_from(value.len()).ok()?.to_be_bytes());
            self.put(value.as_bytes());
            Some(())
        }
        fn number(&mut self, value: f64) -> Option<()> {
            if !value.is_finite() {
                return None;
            }
            let value = if value == 0.0 { 0.0 } else { value };
            self.put(&value.to_bits().to_be_bytes());
            Some(())
        }
    }
    for value in [&d.exchange, &d.symbol, &d.interval] {
        if value.is_empty() || value.trim() != value.as_str() {
            return None;
        }
    }
    let (first, last) = (normalized.first()?, normalized.last()?);
    if d.candle_count != normalized.len() as i64
        || d.start_time != first.timestamp
        || d.end_time != last.timestamp
    {
        return None;
    }
    let mut s = Stream {
        hasher: Sha256::new(),
        bytes: 0,
    };
    s.put(DATASET_HASH_VERSION.as_bytes());
    s.put(&[0]);
    s.text(DATASET_FIELD_MAPPING_VERSION)?;
    s.text(&d.exchange)?;
    s.text(&d.symbol)?;
    s.text(&d.interval)?;
    s.put(&d.start_time.to_be_bytes());
    s.put(&d.end_time.to_be_bytes());
    s.put(&u32::try_from(normalized.len()).ok()?.to_be_bytes());
    for c in normalized {
        s.put(&c.timestamp.to_be_bytes());
        for value in [c.open, c.high, c.low, c.close, c.volume] {
            s.number(value)?;
        }
    }
    count::hashed_dataset(s.bytes);
    Some(format!(
        "{DATASET_HASH_VERSION}:{}",
        hex::encode(s.hasher.finalize())
    ))
}

fn occupied_support(
    rows: &SourceRowsObservation,
    candles: &[Candle],
    support: &Support<'_>,
) -> AppResult<()> {
    let mismatch = "pin_occupied_support_mismatch";
    let s = &rows.snapshot;
    let expected = expected_bar_starts(&ExpectedRangeRequest {
        calendar: support.calendar,
        interval: &s.interval,
        from_ms: rows.dataset.start_time,
        to_ms_exclusive: rows.dataset.end_time.saturating_add(1),
        listed_from_ms: support.listed_from,
        delisted_at_ms: support.delisted_at,
        suspensions: support.suspensions,
    });
    require(expected.issue.is_none(), mismatch)?;
    require(
        expected.timestamps.len() == candles.len()
            && expected
                .timestamps
                .iter()
                .zip(candles)
                .all(|(e, c)| *e == c.timestamp),
        mismatch,
    )?;
    let observed: Vec<i64> = candles.iter().map(|c| c.timestamp).collect();
    let report = audit_coverage(&CoverageRequest {
        interval: &s.interval,
        expected: &expected.timestamps,
        observed: &observed,
        as_of_ms: s.as_of,
    });
    drop(expected);
    drop(observed);
    let report = serde_json::to_value(&report).map_err(|_| refuse(mismatch))?;
    let captured: serde_json::Value =
        serde_json::from_slice(s.coverage_json.as_bytes()).map_err(|_| refuse(mismatch))?;
    require(report == captured, mismatch)
}

// ------------------------------------------------------------ files

/// One pinned file: the bytes whose hash and length its rows name, as read once.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct PinnedFile {
    sha256: String,
    // Moved, never copied: `Arc<[u8]>::from(Vec)` would hold the file twice.
    bytes: Arc<Vec<u8>>,
}

impl PinnedFile {
    pub(in crate::research::confirmation_inputs) fn sha256(&self) -> &str {
        &self.sha256
    }
    pub(in crate::research::confirmation_inputs) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Every pinned file by store-relative path. Owned and never changed; it
/// claims nothing about the store after the reads (§5).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct PinnedFiles {
    files: BTreeMap<String, PinnedFile>,
}

impl PinnedFiles {
    pub(in crate::research::confirmation_inputs) fn get(&self, path: &str) -> Option<&PinnedFile> {
        self.files.get(path)
    }
    pub(in crate::research::confirmation_inputs) fn len(&self) -> usize {
        self.files.len()
    }
    pub(in crate::research::confirmation_inputs) fn byte_len(&self) -> u64 {
        self.files.values().map(|f| f.bytes.len() as u64).sum()
    }
}

/// Stage 5: read every planned file. All or nothing: on refusal every buffer
/// read so far is dropped.
pub(in crate::research::confirmation_inputs) fn pin_files(
    store: &ArtifactStore,
    plan: &FilePlan,
) -> AppResult<PinnedFiles> {
    enter(Stage::Files);
    let mut files = BTreeMap::new();
    for binding in &plan.files {
        let bytes = read_one(store.root(), binding)?;
        files.insert(
            binding.path.clone(),
            PinnedFile {
                sha256: binding.sha256.clone(),
                bytes,
            },
        );
    }
    Ok(PinnedFiles { files })
}

// ------------------------------------------------------------ operation and recheck

/// The dataset binding of §6: the `datasets` row the candles were pinned for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct DatasetBinding {
    id: i64,
    dataset_hash: String,
    candle_count: i64,
    start_time: i64,
    end_time: i64,
    exchange: String,
    symbol: String,
    interval: String,
}

impl DatasetBinding {
    fn of(rows: &SourceRowsObservation) -> Self {
        let d = &rows.dataset;
        Self {
            id: d.id,
            dataset_hash: d.dataset_hash.clone(),
            candle_count: d.candle_count,
            start_time: d.start_time,
            end_time: d.end_time,
            exchange: d.exchange.clone(),
            symbol: d.symbol.clone(),
            interval: d.interval.clone(),
        }
    }
}

/// Every input pinned for one original source graph (§3 stage 6). Exists only
/// after every stage passed; owned and never changed.
#[derive(Debug)]
pub(in crate::research::confirmation_inputs) struct PinnedInputs {
    dataset: DatasetBinding,
    bindings: Vec<FileBinding>,
    candles: PinnedCandles,
    files: PinnedFiles,
    pinned_bytes: u64,
}

impl PinnedInputs {
    pub(in crate::research::confirmation_inputs) fn candles(&self) -> &[Candle] {
        self.candles.candles()
    }
    pub(in crate::research::confirmation_inputs) fn files(&self) -> &PinnedFiles {
        &self.files
    }
    pub(in crate::research::confirmation_inputs) fn bindings(&self) -> &[FileBinding] {
        &self.bindings
    }
    /// `Pin = Σ byte_len + 48n`, as gated.
    pub(in crate::research::confirmation_inputs) fn pinned_bytes(&self) -> u64 {
        self.pinned_bytes
    }
}

/// The pinning operation: §3 stages 1 to 6 in their fixed order, after the
/// original market consumer verified `rows` and handed over `support`. `conn`
/// must not be inside a transaction; the caller holds no registry or writer
/// lock. All or nothing, one static diagnostic.
pub(in crate::research::confirmation_inputs) fn pin_inputs(
    conn: &Connection,
    store: &ArtifactStore,
    rows: &SourceRowsObservation,
    support: &Support<'_>,
) -> AppResult<PinnedInputs> {
    let plan = plan_files(rows)?;
    let candles = pin_candles(conn, rows, &plan, support)?;
    let files = pin_files(store, &plan)?;
    enter(Stage::Finish);
    Ok(PinnedInputs {
        dataset: DatasetBinding::of(rows),
        bindings: plan.files,
        candles,
        files,
        pinned_bytes: plan.pinned_bytes,
    })
}

/// §6, run by the composed final guard after `recheck_source_rows_in` accepted
/// the recaptured graph: the pinned bindings must equal those derived from it.
/// No file is re-hashed or re-stated and no candle reread.
pub(in crate::research::confirmation_inputs) fn recheck_pinned(
    pinned: &PinnedInputs,
    rechecked: &SourceRowsObservation,
) -> AppResult<()> {
    let stale = |_| refuse("pin_stale");
    let files = measure(rechecked).map_err(stale)?;
    require(
        DatasetBinding::of(rechecked) == pinned.dataset && file_bindings(files) == pinned.bindings,
        "pin_stale",
    )
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn open_read(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK on these targets: a path replaced by a FIFO after the
    // metadata check cannot block the open.
    OpenOptions::new()
        .read(true)
        .custom_flags(0o4000)
        .open(path)
}

#[cfg(target_os = "macos")]
fn open_read(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(0x0004)
        .open(path)
}

#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
fn open_read(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(path)
}

fn read_one(root: &Path, binding: &FileBinding) -> AppResult<Arc<Vec<u8>>> {
    let unavailable = |_| refuse("pin_file_unavailable");
    // The form check of `measure` leaves exactly two normal components.
    let (dir, name) = binding.path.split_once('/').ok_or_else(invalid)?;
    let path = root.join(dir).join(name);
    let found = fs::symlink_metadata(&path).map_err(unavailable)?;
    require(found.file_type().is_file(), "pin_file_unavailable")?;
    let mut file = open_read(&path).map_err(unavailable)?;
    count::opened();
    let opened = file.metadata().map_err(unavailable)?;
    require(opened.is_file(), "pin_file_unavailable")?;
    require(opened.len() == binding.byte_len, "pin_file_length_mismatch")?;
    let len = usize::try_from(binding.byte_len).map_err(|_| refuse("pin_budget_exceeded"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| refuse("pin_file_unavailable"))?;
    bytes.resize(len, 0);
    count::allocated(len);
    #[cfg(test)]
    probe::length_checked(&path);
    file.read_exact(&mut bytes)
        .map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => refuse("pin_file_length_mismatch"),
            _ => refuse("pin_file_unavailable"),
        })?;
    let mut extra = [0u8; 1];
    loop {
        match file.read(&mut extra) {
            Ok(0) => break,
            Ok(_) => return Err(refuse("pin_file_length_mismatch")),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(refuse("pin_file_unavailable")),
        }
    }
    drop(file);
    count::hashed(bytes.len());
    require(
        hex::encode(Sha256::digest(&bytes)) == binding.sha256,
        "pin_file_hash_mismatch",
    )?;
    Ok(Arc::new(bytes))
}

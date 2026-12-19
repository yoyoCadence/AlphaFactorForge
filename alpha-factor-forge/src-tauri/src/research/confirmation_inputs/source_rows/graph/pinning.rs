//! P13c-4b-3a bounded pinned file reader
//! (docs/plans/research-original-input-pinning-v1.md §2, §3, §4 files, §5).
//!
//! Reads the raw provenance files and the attempt result artifacts that the
//! sealed row graph names, into owned immutable buffers. `measure` and `gate`
//! look only at the captured rows; `files` opens one file at a time in ascending
//! path byte order, checks its length on the open handle before allocating,
//! reads exactly that many bytes plus one end-of-file read, and hashes the
//! buffer. Only the buffers are claimed: nothing about the files after the read.
//! `ArtifactStore::read` is never used. Every refusal is the one static
//! `original_input_pin_invalid`.
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::SourceRowsObservation;
use crate::error::{AppError, AppResult};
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

/// The fixed stage order of §3 (stages 3 and 4 belong to candle pinning).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    Measure,
    Gate,
    Files,
}

impl Stage {
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::Measure => "measure",
            Stage::Gate => "gate",
            Stage::Files => "files",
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
}

#[cfg(test)]
pub(crate) mod probe {
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    pub(crate) struct Counts {
        pub(crate) opened: usize,
        pub(crate) allocated: usize,
        pub(crate) hashed: usize,
    }

    thread_local! {
        pub(crate) static STAGE: Cell<Option<super::Stage>> = const { Cell::new(None) };
        pub(crate) static REASON: Cell<Option<&'static str>> = const { Cell::new(None) };
        pub(crate) static COUNTS: Cell<Counts> = const {
            Cell::new(Counts { opened: 0, allocated: 0, hashed: 0 })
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

// ------------------------------------------------------------ measure and gate

/// One distinct pinned path, as every row naming it agrees.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct FileBinding {
    path: String,
    sha256: String,
    byte_len: u64,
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

fn bind(
    files: &mut BTreeMap<String, (String, u64)>,
    path: &str,
    sha256: &str,
    byte_len: i64,
) -> AppResult<()> {
    let byte_len = u64::try_from(byte_len).map_err(|_| refuse("pin_row_shape_invalid"))?;
    match files.get(path) {
        Some(existing) => require(
            existing.0 == sha256 && existing.1 == byte_len,
            "pin_row_shape_invalid",
        ),
        None => {
            files.insert(path.to_owned(), (sha256.to_owned(), byte_len));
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
    let mut files = BTreeMap::new();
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
        )?;
    }
    for a in &rows.artifacts {
        require(
            (a.kind == CANDIDATE_RESULT_VERSION || a.kind == CANDIDATE_RESULT_VERSION_V2)
                && store_path(&a.sha256, RESULT_EXTENSION, &a.relative_path),
            "pin_row_shape_invalid",
        )?;
        bind(&mut files, &a.relative_path, &a.sha256, a.byte_len)?;
    }
    let candles = rows.dataset.candle_count;
    require(candles >= 1, "pin_row_shape_invalid")?;

    enter(Stage::Gate);
    let over = || refuse("pin_budget_exceeded");
    require(
        rows.provenance.len() <= MAX_RAW_FILES
            && rows.artifacts.len() <= MAX_RESULT_ARTIFACTS
            && candles <= MAX_CANDLES,
        "pin_budget_exceeded",
    )?;
    let mut file_bytes = 0u64;
    for (_, byte_len) in files.values() {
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
        files: files
            .into_iter()
            .map(|(path, (sha256, byte_len))| FileBinding {
                path,
                sha256,
                byte_len,
            })
            .collect(),
        file_bytes,
        candle_count,
        pinned_bytes,
    })
}

// ------------------------------------------------------------ files

/// One pinned file: the bytes whose hash and length its rows name, as read once.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct PinnedFile {
    sha256: String,
    bytes: Arc<[u8]>,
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

fn read_one(root: &Path, binding: &FileBinding) -> AppResult<Arc<[u8]>> {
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
    Ok(Arc::from(bytes))
}

//! P13c-4b-2c-5b-1 — bounded original trial registry rows capture
//! (docs/plans/research-original-trial-registry-capture-v1.md).
//!
//! One zero-argument read on an already open `TrialLedger`: the fixed twelve
//! main-schema trial tables and all their fifty-six columns, exactly as stored,
//! in one pinned DEFERRED snapshot of that handle's own connection. Success
//! means bounded original SQL shape/bytes were observed. It is not a verified
//! chain, a current binding, an admission count or a source authority, and it
//! is never converted into one here. The frozen catalog
//! (`fixtures/research/original-trial-registry-capture-v1.json`) is test-only
//! conformance data; the specification below is compiled in, never loaded.
//!
//! Order of work: refuse a caller's active transaction; open one owned
//! DEFERRED transaction; bounded schema gate; global record pass with
//! remaining+1 probes; migration set check; then guarded typed reads, each
//! text checked against the remaining retained-byte budget before its owned
//! copy and each JSON document parsed with the remaining aggregate node budget
//! by the existing `OriginalJson` carrier. Any failure drops every partial row
//! and returns one static diagnostic.

use rusqlite::types::ValueRef;
use rusqlite::{params, Row, Transaction, TransactionBehavior};

use super::{LedgerError, TrialLedger};
use crate::research::confirmation_inputs::original_json::OriginalJson;

/// The single diagnostic of every refusal: no table, cell or payload detail.
pub(in crate::research) const CAPTURE_REFUSED: &str = "original_trial_registry_capture_refused";

const MAX_SCHEMA_RECORDS: usize = 1024;
const MAX_SCHEMA_UTF8_BYTES: usize = 1024 * 1024;
const MAX_SCHEMA_CELL_UTF8_BYTES: usize = 4096;
const MAX_INDEXES_PER_TABLE: usize = 32;
/// R: records across all twelve tables, migrations and metadata included.
const MAX_RECORDS: usize = 10_000;
const MAX_TEXT_UTF8_BYTES: usize = 4096;
const MAX_JSON_UTF8_BYTES: usize = 4 * 1024 * 1024;
/// B: every retained non-NULL TEXT/JSON cell, charged once per cell.
const MAX_RETAINED_UTF8_BYTES: usize = 32 * 1024 * 1024;
/// J: every retained JSON document's value/container nodes.
const MAX_AGGREGATE_JSON_NODES: usize = 262_144;

const KNOWN_MIGRATIONS: [&str; 7] = [
    "0001_trial_ledger",
    "0002_origin_genesis",
    "0003_family_protocol_upgrades",
    "0004_alpha_reservations",
    "0005_alpha_history_provenance",
    "0006_confirmation_history",
    "0007_confirmation_source_witness",
];

const TRIAL_KINDS: [&str; 6] = [
    "hypothesis",
    "variant",
    "diagnostic",
    "benchmark",
    "reproduction",
    "legacy",
];

// ------------------------------------------------------------ specification

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// Non-NULL UTF-8 TEXT, at most `MAX_TEXT_UTF8_BYTES`.
    Text,
    /// SQL NULL or `Text`.
    NullableText,
    /// Non-NULL TEXT holding one original JSON document.
    Json,
    /// SQL NULL or `Json`; SQL NULL stays distinct from JSON `null`.
    NullableJson,
    /// INTEGER storage class within the inclusive bounds (native i64 above).
    Integer(i64, i64),
    /// Non-NULL TEXT, exactly one of the six original trial kinds.
    TrialKind,
}

struct Column {
    name: &'static str,
    declared_type: &'static str,
    not_null: i64,
    default_sql: Option<&'static str>,
    primary_key_ordinal: i64,
    cell: Cell,
}

struct Table {
    name: &'static str,
    columns: &'static [Column],
    /// Complete keys that must be backed by a unique, non-partial index with
    /// BINARY key collation. A rowid-alias INTEGER PRIMARY KEY needs none.
    unique_keys: &'static [&'static [&'static str]],
    /// The primary key is a rowid alias (single INTEGER PRIMARY KEY column).
    rowid_alias_key: bool,
    /// Complete ordered unique key, by column position.
    order: &'static [usize],
}

const fn col(
    name: &'static str,
    declared_type: &'static str,
    not_null: i64,
    primary_key_ordinal: i64,
    cell: Cell,
) -> Column {
    Column {
        name,
        declared_type,
        not_null,
        default_sql: None,
        primary_key_ordinal,
        cell,
    }
}

const TABLES: [Table; 12] = [
    Table {
        name: "registry_migrations",
        columns: &[
            col("version", "TEXT", 0, 1, Cell::Text),
            Column {
                name: "applied_at",
                declared_type: "TEXT",
                not_null: 1,
                default_sql: Some("datetime('now')"),
                primary_key_ordinal: 0,
                cell: Cell::Text,
            },
        ],
        unique_keys: &[&["version"]],
        rowid_alias_key: false,
        order: &[0],
    },
    Table {
        name: "registry_meta",
        columns: &[
            col("key", "TEXT", 0, 1, Cell::Text),
            col("value", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["key"]],
        rowid_alias_key: false,
        order: &[0],
    },
    Table {
        name: "trial_families",
        columns: &[
            col("family_id", "TEXT", 0, 1, Cell::Text),
            col("family_key", "TEXT", 1, 0, Cell::Json),
            col("protocol_json", "TEXT", 0, 0, Cell::NullableJson),
            col("created_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["family_id"]],
        rowid_alias_key: false,
        order: &[0],
    },
    Table {
        name: "trial_batches",
        columns: &[
            col("batch_id", "TEXT", 0, 1, Cell::Text),
            col("family_id", "TEXT", 0, 0, Cell::NullableText),
            col("members_json", "TEXT", 1, 0, Cell::Json),
            col("origin_registry_id", "TEXT", 1, 0, Cell::Text),
            col("created_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["batch_id"]],
        rowid_alias_key: false,
        order: &[0],
    },
    Table {
        name: "trial_events",
        columns: &[
            col("event_id", "TEXT", 0, 1, Cell::Text),
            col("seq", "INTEGER", 1, 0, Cell::Integer(1, i64::MAX)),
            col("chain", "TEXT", 1, 0, Cell::Text),
            col("family_id", "TEXT", 0, 0, Cell::NullableText),
            col("idempotency_key", "TEXT", 1, 0, Cell::Text),
            col("kind", "TEXT", 1, 0, Cell::TrialKind),
            col("effective", "INTEGER", 1, 0, Cell::Integer(0, 1)),
            col("batch_id", "TEXT", 1, 0, Cell::Text),
            col("payload_json", "TEXT", 1, 0, Cell::Json),
            col("origin_registry_id", "TEXT", 1, 0, Cell::Text),
            col("registered_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["event_id"], &["seq"], &["idempotency_key"]],
        rowid_alias_key: false,
        order: &[1, 0],
    },
    Table {
        name: "batch_receipts",
        columns: &[
            col("batch_id", "TEXT", 1, 1, Cell::Text),
            col("receipt_registry_id", "TEXT", 1, 2, Cell::Text),
            col(
                "family_effective_before",
                "INTEGER",
                1,
                0,
                Cell::Integer(0, i64::MAX),
            ),
            col(
                "batch_effective_trials",
                "INTEGER",
                1,
                0,
                Cell::Integer(0, i64::MAX),
            ),
        ],
        unique_keys: &[&["batch_id", "receipt_registry_id"]],
        rowid_alias_key: false,
        order: &[0, 1],
    },
    Table {
        name: "family_protocol_upgrades",
        columns: &[
            col("family_id", "TEXT", 1, 1, Cell::Text),
            col(
                "tests_per_trial",
                "INTEGER",
                1,
                2,
                Cell::Integer(2, i64::MAX),
            ),
            col("protocol_json", "TEXT", 1, 0, Cell::Json),
            col("recorded_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["family_id", "tests_per_trial"]],
        rowid_alias_key: false,
        order: &[0, 1],
    },
    Table {
        name: "origin_genesis",
        columns: &[
            col("origin_registry_id", "TEXT", 0, 1, Cell::Text),
            col("recorded_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["origin_registry_id"]],
        rowid_alias_key: false,
        order: &[0],
    },
    Table {
        name: "origin_checkpoints",
        columns: &[
            col("origin_registry_id", "TEXT", 1, 1, Cell::Text),
            col("origin_seq", "INTEGER", 1, 2, Cell::Integer(1, i64::MAX)),
            col("event_id", "TEXT", 1, 0, Cell::Text),
            col("origin_chain", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[&["origin_registry_id", "origin_seq"]],
        rowid_alias_key: false,
        order: &[0, 1],
    },
    Table {
        name: "registry_imports",
        columns: &[
            col("import_id", "INTEGER", 0, 1, Cell::Integer(1, i64::MAX)),
            col("source_registry_id", "TEXT", 1, 0, Cell::Text),
            col("file_sha256", "TEXT", 1, 0, Cell::Text),
            col("head_seq", "INTEGER", 1, 0, Cell::Integer(0, i64::MAX)),
            col("head_chain", "TEXT", 1, 0, Cell::Text),
            col("added_events", "INTEGER", 1, 0, Cell::Integer(0, i64::MAX)),
            col(
                "skipped_events",
                "INTEGER",
                1,
                0,
                Cell::Integer(0, i64::MAX),
            ),
            col("conflicts", "INTEGER", 1, 0, Cell::Integer(0, i64::MAX)),
            col("imported_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[],
        rowid_alias_key: true,
        order: &[0],
    },
    Table {
        name: "family_conflicts",
        columns: &[
            col("conflict_id", "INTEGER", 0, 1, Cell::Integer(1, i64::MAX)),
            col("family_id", "TEXT", 1, 0, Cell::Text),
            col("kind", "TEXT", 1, 0, Cell::Text),
            col("detail_json", "TEXT", 1, 0, Cell::Json),
            col("recorded_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[],
        rowid_alias_key: true,
        order: &[0],
    },
    Table {
        name: "registry_conflicts",
        columns: &[
            col("conflict_id", "INTEGER", 0, 1, Cell::Integer(1, i64::MAX)),
            col("origin_registry_id", "TEXT", 1, 0, Cell::Text),
            col("detail_json", "TEXT", 1, 0, Cell::Json),
            col("recorded_at", "TEXT", 1, 0, Cell::Text),
        ],
        unique_keys: &[],
        rowid_alias_key: true,
        order: &[0],
    },
];

// ------------------------------------------------------------ refusal

/// Internal refusal. Every cause, SQLite errors included, leaves the method as
/// the same static `StateInvalid`; partial rows are dropped with it.
struct Refused;

impl From<rusqlite::Error> for Refused {
    fn from(_: rusqlite::Error) -> Self {
        Refused
    }
}

fn refused() -> LedgerError {
    LedgerError::StateInvalid(CAPTURE_REFUSED.into())
}

/// Test-only scheduling hook: runs once, on the capturing thread, after the
/// global record pass and before any data row is read, inside the pinned
/// snapshot. Never compiled into the application.
#[cfg(test)]
pub(super) mod test_hooks {
    thread_local! {
        pub(in crate::research) static AFTER_RECORD_PASS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            std::cell::RefCell::new(None);
    }

    pub(super) fn after_record_pass() {
        let callback = AFTER_RECORD_PASS.with(|slot| slot.borrow_mut().take());
        if let Some(callback) = callback {
            callback();
        }
    }
}

// ------------------------------------------------------------ the capture

/// The retained structural usage of one capture. Copies only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::research) struct CaptureUsage {
    records: usize,
    retained_utf8_bytes: usize,
    json_nodes: usize,
}

impl CaptureUsage {
    pub(in crate::research) fn records(&self) -> usize {
        self.records
    }
    pub(in crate::research) fn retained_utf8_bytes(&self) -> usize {
        self.retained_utf8_bytes
    }
    pub(in crate::research) fn json_nodes(&self) -> usize {
        self.json_nodes
    }
}

/// Bounded original SQL shape/bytes of the twelve trial tables, observed
/// through one open handle in one historical snapshot. No hash, chain, kind,
/// protocol, FK, current-binding or admission claim; empty tables are not
/// known-empty history. Deliberately no Debug/serde/Default/Clone.
pub(in crate::research) struct OriginalTrialRegistryRowsCapture {
    migrations: Vec<MigrationRow>,
    meta: Vec<MetaRow>,
    families: Vec<FamilyRow>,
    batches: Vec<BatchRow>,
    events: Vec<EventRow>,
    receipts: Vec<ReceiptRow>,
    upgrades: Vec<UpgradeRow>,
    origin_genesis: Vec<GenesisRow>,
    origin_checkpoints: Vec<CheckpointRow>,
    imports: Vec<ImportRow>,
    family_conflicts: Vec<FamilyConflictRow>,
    registry_conflicts: Vec<RegistryConflictRow>,
    /// Index of the unique `registry_meta` row whose key is `registry_id`.
    registry_id_row: usize,
    usage: CaptureUsage,
}

impl OriginalTrialRegistryRowsCapture {
    /// Borrowed from the retained metadata row; never allocated again.
    pub(in crate::research) fn registry_id(&self) -> &str {
        self.meta[self.registry_id_row].value()
    }
    pub(in crate::research) fn usage(&self) -> CaptureUsage {
        self.usage
    }
    pub(in crate::research) fn registry_migrations(&self) -> &[MigrationRow] {
        &self.migrations
    }
    pub(in crate::research) fn registry_meta(&self) -> &[MetaRow] {
        &self.meta
    }
    pub(in crate::research) fn trial_families(&self) -> &[FamilyRow] {
        &self.families
    }
    pub(in crate::research) fn trial_batches(&self) -> &[BatchRow] {
        &self.batches
    }
    pub(in crate::research) fn trial_events(&self) -> &[EventRow] {
        &self.events
    }
    pub(in crate::research) fn batch_receipts(&self) -> &[ReceiptRow] {
        &self.receipts
    }
    pub(in crate::research) fn family_protocol_upgrades(&self) -> &[UpgradeRow] {
        &self.upgrades
    }
    pub(in crate::research) fn origin_genesis(&self) -> &[GenesisRow] {
        &self.origin_genesis
    }
    pub(in crate::research) fn origin_checkpoints(&self) -> &[CheckpointRow] {
        &self.origin_checkpoints
    }
    pub(in crate::research) fn registry_imports(&self) -> &[ImportRow] {
        &self.imports
    }
    pub(in crate::research) fn family_conflicts(&self) -> &[FamilyConflictRow] {
        &self.family_conflicts
    }
    pub(in crate::research) fn registry_conflicts(&self) -> &[RegistryConflictRow] {
        &self.registry_conflicts
    }
}

// ------------------------------------------------------------ typed rows

/// One checked cell before it is moved into its typed row.
enum CellValue {
    Null,
    Integer(i64),
    Text(Box<str>),
    Json(OriginalJson),
}

struct Cells(std::vec::IntoIter<CellValue>);

impl Cells {
    fn text(&mut self) -> Result<Box<str>, Refused> {
        match self.0.next() {
            Some(CellValue::Text(text)) => Ok(text),
            _ => Err(Refused),
        }
    }
    fn nullable_text(&mut self) -> Result<Option<Box<str>>, Refused> {
        match self.0.next() {
            Some(CellValue::Text(text)) => Ok(Some(text)),
            Some(CellValue::Null) => Ok(None),
            _ => Err(Refused),
        }
    }
    fn json(&mut self) -> Result<OriginalJson, Refused> {
        match self.0.next() {
            Some(CellValue::Json(json)) => Ok(json),
            _ => Err(Refused),
        }
    }
    fn nullable_json(&mut self) -> Result<Option<OriginalJson>, Refused> {
        match self.0.next() {
            Some(CellValue::Json(json)) => Ok(Some(json)),
            Some(CellValue::Null) => Ok(None),
            _ => Err(Refused),
        }
    }
    fn integer(&mut self) -> Result<i64, Refused> {
        match self.0.next() {
            Some(CellValue::Integer(value)) => Ok(value),
            _ => Err(Refused),
        }
    }
    fn end(mut self) -> Result<(), Refused> {
        match self.0.next() {
            None => Ok(()),
            Some(_) => Err(Refused),
        }
    }
}

/// `registry_migrations`
pub(in crate::research) struct MigrationRow {
    version: Box<str>,
    applied_at: Box<str>,
}

impl MigrationRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            version: c.text()?,
            applied_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn version(&self) -> &str {
        &self.version
    }
    pub(in crate::research) fn applied_at(&self) -> &str {
        &self.applied_at
    }
}

/// `registry_meta`; every key/value is opaque text.
pub(in crate::research) struct MetaRow {
    key: Box<str>,
    value: Box<str>,
}

impl MetaRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            key: c.text()?,
            value: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn key(&self) -> &str {
        &self.key
    }
    pub(in crate::research) fn value(&self) -> &str {
        &self.value
    }
}

/// `trial_families`
pub(in crate::research) struct FamilyRow {
    family_id: Box<str>,
    family_key: OriginalJson,
    protocol_json: Option<OriginalJson>,
    created_at: Box<str>,
}

impl FamilyRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            family_id: c.text()?,
            family_key: c.json()?,
            protocol_json: c.nullable_json()?,
            created_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn family_id(&self) -> &str {
        &self.family_id
    }
    pub(in crate::research) fn family_key(&self) -> &OriginalJson {
        &self.family_key
    }
    pub(in crate::research) fn protocol_json(&self) -> Option<&OriginalJson> {
        self.protocol_json.as_ref()
    }
    pub(in crate::research) fn created_at(&self) -> &str {
        &self.created_at
    }
}

/// `trial_batches`
pub(in crate::research) struct BatchRow {
    batch_id: Box<str>,
    family_id: Option<Box<str>>,
    members_json: OriginalJson,
    origin_registry_id: Box<str>,
    created_at: Box<str>,
}

impl BatchRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            batch_id: c.text()?,
            family_id: c.nullable_text()?,
            members_json: c.json()?,
            origin_registry_id: c.text()?,
            created_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn batch_id(&self) -> &str {
        &self.batch_id
    }
    pub(in crate::research) fn family_id(&self) -> Option<&str> {
        self.family_id.as_deref()
    }
    pub(in crate::research) fn members_json(&self) -> &OriginalJson {
        &self.members_json
    }
    pub(in crate::research) fn origin_registry_id(&self) -> &str {
        &self.origin_registry_id
    }
    pub(in crate::research) fn created_at(&self) -> &str {
        &self.created_at
    }
}

/// `trial_events`
pub(in crate::research) struct EventRow {
    event_id: Box<str>,
    seq: i64,
    chain: Box<str>,
    family_id: Option<Box<str>>,
    idempotency_key: Box<str>,
    kind: Box<str>,
    effective: i64,
    batch_id: Box<str>,
    payload_json: OriginalJson,
    origin_registry_id: Box<str>,
    registered_at: Box<str>,
}

impl EventRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            event_id: c.text()?,
            seq: c.integer()?,
            chain: c.text()?,
            family_id: c.nullable_text()?,
            idempotency_key: c.text()?,
            kind: c.text()?,
            effective: c.integer()?,
            batch_id: c.text()?,
            payload_json: c.json()?,
            origin_registry_id: c.text()?,
            registered_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn event_id(&self) -> &str {
        &self.event_id
    }
    pub(in crate::research) fn seq(&self) -> i64 {
        self.seq
    }
    pub(in crate::research) fn chain(&self) -> &str {
        &self.chain
    }
    pub(in crate::research) fn family_id(&self) -> Option<&str> {
        self.family_id.as_deref()
    }
    pub(in crate::research) fn idempotency_key(&self) -> &str {
        &self.idempotency_key
    }
    pub(in crate::research) fn kind(&self) -> &str {
        &self.kind
    }
    pub(in crate::research) fn effective(&self) -> i64 {
        self.effective
    }
    pub(in crate::research) fn batch_id(&self) -> &str {
        &self.batch_id
    }
    pub(in crate::research) fn payload_json(&self) -> &OriginalJson {
        &self.payload_json
    }
    pub(in crate::research) fn origin_registry_id(&self) -> &str {
        &self.origin_registry_id
    }
    pub(in crate::research) fn registered_at(&self) -> &str {
        &self.registered_at
    }
}

/// `batch_receipts`; counts are retained audit values only.
pub(in crate::research) struct ReceiptRow {
    batch_id: Box<str>,
    receipt_registry_id: Box<str>,
    family_effective_before: i64,
    batch_effective_trials: i64,
}

impl ReceiptRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            batch_id: c.text()?,
            receipt_registry_id: c.text()?,
            family_effective_before: c.integer()?,
            batch_effective_trials: c.integer()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn batch_id(&self) -> &str {
        &self.batch_id
    }
    pub(in crate::research) fn receipt_registry_id(&self) -> &str {
        &self.receipt_registry_id
    }
    pub(in crate::research) fn family_effective_before(&self) -> i64 {
        self.family_effective_before
    }
    pub(in crate::research) fn batch_effective_trials(&self) -> i64 {
        self.batch_effective_trials
    }
}

/// `family_protocol_upgrades`
pub(in crate::research) struct UpgradeRow {
    family_id: Box<str>,
    tests_per_trial: i64,
    protocol_json: OriginalJson,
    recorded_at: Box<str>,
}

impl UpgradeRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            family_id: c.text()?,
            tests_per_trial: c.integer()?,
            protocol_json: c.json()?,
            recorded_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn family_id(&self) -> &str {
        &self.family_id
    }
    pub(in crate::research) fn tests_per_trial(&self) -> i64 {
        self.tests_per_trial
    }
    pub(in crate::research) fn protocol_json(&self) -> &OriginalJson {
        &self.protocol_json
    }
    pub(in crate::research) fn recorded_at(&self) -> &str {
        &self.recorded_at
    }
}

/// `origin_genesis`
pub(in crate::research) struct GenesisRow {
    origin_registry_id: Box<str>,
    recorded_at: Box<str>,
}

impl GenesisRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            origin_registry_id: c.text()?,
            recorded_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn origin_registry_id(&self) -> &str {
        &self.origin_registry_id
    }
    pub(in crate::research) fn recorded_at(&self) -> &str {
        &self.recorded_at
    }
}

/// `origin_checkpoints`
pub(in crate::research) struct CheckpointRow {
    origin_registry_id: Box<str>,
    origin_seq: i64,
    event_id: Box<str>,
    origin_chain: Box<str>,
}

impl CheckpointRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            origin_registry_id: c.text()?,
            origin_seq: c.integer()?,
            event_id: c.text()?,
            origin_chain: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn origin_registry_id(&self) -> &str {
        &self.origin_registry_id
    }
    pub(in crate::research) fn origin_seq(&self) -> i64 {
        self.origin_seq
    }
    pub(in crate::research) fn event_id(&self) -> &str {
        &self.event_id
    }
    pub(in crate::research) fn origin_chain(&self) -> &str {
        &self.origin_chain
    }
}

/// `registry_imports`
pub(in crate::research) struct ImportRow {
    import_id: i64,
    source_registry_id: Box<str>,
    file_sha256: Box<str>,
    head_seq: i64,
    head_chain: Box<str>,
    added_events: i64,
    skipped_events: i64,
    conflicts: i64,
    imported_at: Box<str>,
}

impl ImportRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            import_id: c.integer()?,
            source_registry_id: c.text()?,
            file_sha256: c.text()?,
            head_seq: c.integer()?,
            head_chain: c.text()?,
            added_events: c.integer()?,
            skipped_events: c.integer()?,
            conflicts: c.integer()?,
            imported_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn import_id(&self) -> i64 {
        self.import_id
    }
    pub(in crate::research) fn source_registry_id(&self) -> &str {
        &self.source_registry_id
    }
    pub(in crate::research) fn file_sha256(&self) -> &str {
        &self.file_sha256
    }
    pub(in crate::research) fn head_seq(&self) -> i64 {
        self.head_seq
    }
    pub(in crate::research) fn head_chain(&self) -> &str {
        &self.head_chain
    }
    pub(in crate::research) fn added_events(&self) -> i64 {
        self.added_events
    }
    pub(in crate::research) fn skipped_events(&self) -> i64 {
        self.skipped_events
    }
    pub(in crate::research) fn conflicts(&self) -> i64 {
        self.conflicts
    }
    pub(in crate::research) fn imported_at(&self) -> &str {
        &self.imported_at
    }
}

/// `family_conflicts`
pub(in crate::research) struct FamilyConflictRow {
    conflict_id: i64,
    family_id: Box<str>,
    kind: Box<str>,
    detail_json: OriginalJson,
    recorded_at: Box<str>,
}

impl FamilyConflictRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            conflict_id: c.integer()?,
            family_id: c.text()?,
            kind: c.text()?,
            detail_json: c.json()?,
            recorded_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn conflict_id(&self) -> i64 {
        self.conflict_id
    }
    pub(in crate::research) fn family_id(&self) -> &str {
        &self.family_id
    }
    pub(in crate::research) fn kind(&self) -> &str {
        &self.kind
    }
    pub(in crate::research) fn detail_json(&self) -> &OriginalJson {
        &self.detail_json
    }
    pub(in crate::research) fn recorded_at(&self) -> &str {
        &self.recorded_at
    }
}

/// `registry_conflicts`
pub(in crate::research) struct RegistryConflictRow {
    conflict_id: i64,
    origin_registry_id: Box<str>,
    detail_json: OriginalJson,
    recorded_at: Box<str>,
}

impl RegistryConflictRow {
    fn from_cells(mut c: Cells) -> Result<Self, Refused> {
        let row = Self {
            conflict_id: c.integer()?,
            origin_registry_id: c.text()?,
            detail_json: c.json()?,
            recorded_at: c.text()?,
        };
        c.end()?;
        Ok(row)
    }
    pub(in crate::research) fn conflict_id(&self) -> i64 {
        self.conflict_id
    }
    pub(in crate::research) fn origin_registry_id(&self) -> &str {
        &self.origin_registry_id
    }
    pub(in crate::research) fn detail_json(&self) -> &OriginalJson {
        &self.detail_json
    }
    pub(in crate::research) fn recorded_at(&self) -> &str {
        &self.recorded_at
    }
}

// ------------------------------------------------------------ entry

impl TrialLedger {
    /// The sole capture entry (contract §2). Uses this handle's actual
    /// connection under its mutex; refuses, without ending it, a transaction
    /// already active on that connection; owns one DEFERRED read transaction
    /// and finishes only that. Every path releases the mutex on return.
    pub(in crate::research) fn capture_original_trial_rows(
        &self,
    ) -> Result<OriginalTrialRegistryRowsCapture, LedgerError> {
        let mut conn = self.conn.lock().map_err(|_| refused())?;
        if !conn.is_autocommit() {
            return Err(refused());
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|_| refused())?;
        match capture_in(&tx, &self.registry_id) {
            Ok(capture) => {
                tx.commit().map_err(|_| refused())?;
                Ok(capture)
            }
            // Dropping the transaction rolls back only this read transaction.
            Err(Refused) => Err(refused()),
        }
    }
}

fn capture_in(
    tx: &Transaction<'_>,
    observed_registry_id: &str,
) -> Result<OriginalTrialRegistryRowsCapture, Refused> {
    check_schema(tx)?;
    let counts = count_records(tx)?;
    check_migrations(tx)?;
    #[cfg(test)]
    test_hooks::after_record_pass();

    let mut budget = Budget::new(counts.iter().sum());
    let mut tables: Vec<Vec<Cells>> = Vec::with_capacity(TABLES.len());
    for (table, &count) in TABLES.iter().zip(counts.iter()) {
        tables.push(read_table(tx, table, count, &mut budget)?);
    }
    let mut tables = tables.into_iter();
    let mut next = || tables.next().ok_or(Refused);
    let migrations = typed(next()?, MigrationRow::from_cells)?;
    let meta = typed(next()?, MetaRow::from_cells)?;
    let families = typed(next()?, FamilyRow::from_cells)?;
    let batches = typed(next()?, BatchRow::from_cells)?;
    let events = typed(next()?, EventRow::from_cells)?;
    let receipts = typed(next()?, ReceiptRow::from_cells)?;
    let upgrades = typed(next()?, UpgradeRow::from_cells)?;
    let origin_genesis = typed(next()?, GenesisRow::from_cells)?;
    let origin_checkpoints = typed(next()?, CheckpointRow::from_cells)?;
    let imports = typed(next()?, ImportRow::from_cells)?;
    let family_conflicts = typed(next()?, FamilyConflictRow::from_cells)?;
    let registry_conflicts = typed(next()?, RegistryConflictRow::from_cells)?;

    // Exactly one registry_id row (the key is unique) naming this handle.
    let mut registry_id_row = None;
    for (index, row) in meta.iter().enumerate() {
        if row.key() == "registry_id" {
            if registry_id_row.is_some() {
                return Err(Refused);
            }
            registry_id_row = Some(index);
        }
    }
    let registry_id_row = registry_id_row.ok_or(Refused)?;
    if meta[registry_id_row].value() != observed_registry_id {
        return Err(Refused);
    }
    Ok(OriginalTrialRegistryRowsCapture {
        migrations,
        meta,
        families,
        batches,
        events,
        receipts,
        upgrades,
        origin_genesis,
        origin_checkpoints,
        imports,
        family_conflicts,
        registry_conflicts,
        registry_id_row,
        usage: budget.usage,
    })
}

fn typed<T>(rows: Vec<Cells>, build: fn(Cells) -> Result<T, Refused>) -> Result<Vec<T>, Refused> {
    let mut output = Vec::with_capacity(rows.len());
    for cells in rows {
        output.push(build(cells)?);
    }
    Ok(output)
}

// ------------------------------------------------------------ schema gate

/// Transient schema metadata counters; never part of the retained usage.
struct SchemaBudget {
    records: usize,
    utf8_bytes: usize,
}

impl SchemaBudget {
    fn record(&mut self) -> Result<(), Refused> {
        self.records = self.records.checked_add(1).ok_or(Refused)?;
        if self.records > MAX_SCHEMA_RECORDS {
            return Err(Refused);
        }
        Ok(())
    }

    /// A borrowed metadata cell: SQL NULL, or UTF-8 TEXT within the per-cell
    /// and total limits. Returns `None` for SQL NULL.
    fn text<'a>(&mut self, value: ValueRef<'a>) -> Result<Option<&'a str>, Refused> {
        let raw = match value {
            ValueRef::Null => return Ok(None),
            ValueRef::Text(raw) => raw,
            _ => return Err(Refused),
        };
        if raw.len() > MAX_SCHEMA_CELL_UTF8_BYTES {
            return Err(Refused);
        }
        let total = self.utf8_bytes.checked_add(raw.len()).ok_or(Refused)?;
        if total > MAX_SCHEMA_UTF8_BYTES {
            return Err(Refused);
        }
        let text = std::str::from_utf8(raw).map_err(|_| Refused)?;
        self.utf8_bytes = total;
        Ok(Some(text))
    }

    fn required_text<'a>(&mut self, value: ValueRef<'a>) -> Result<&'a str, Refused> {
        self.text(value)?.ok_or(Refused)
    }
}

fn integer(value: ValueRef<'_>) -> Result<i64, Refused> {
    match value {
        ValueRef::Integer(value) => Ok(value),
        _ => Err(Refused),
    }
}

/// Every lookup names `main` explicitly: TEMP or attached objects with the
/// same names are never inputs (an unqualified table_xinfo resolves TEMP first).
fn check_schema(tx: &Transaction<'_>) -> Result<(), Refused> {
    let mut budget = SchemaBudget {
        records: 0,
        utf8_bytes: 0,
    };
    for table in &TABLES {
        check_table_flags(tx, table, &mut budget)?;
        check_columns(tx, table, &mut budget)?;
        check_unique_keys(tx, table, &mut budget)?;
    }
    Ok(())
}

fn check_table_flags(
    tx: &Transaction<'_>,
    table: &Table,
    budget: &mut SchemaBudget,
) -> Result<(), Refused> {
    let mut statement = tx.prepare(
        "SELECT schema, name, type, ncol, wr, strict FROM pragma_table_list(?1)
          WHERE schema = 'main' LIMIT 2",
    )?;
    let mut rows = statement.query(params![table.name])?;
    let row = rows.next()?.ok_or(Refused)?;
    budget.record()?;
    let ordinary = budget.required_text(row.get_ref(0)?)? == "main"
        && budget.required_text(row.get_ref(1)?)? == table.name
        && budget.required_text(row.get_ref(2)?)? == "table"
        && integer(row.get_ref(3)?)? == table.columns.len() as i64
        && integer(row.get_ref(4)?)? == 0
        && integer(row.get_ref(5)?)? == 0;
    if !ordinary || rows.next()?.is_some() {
        return Err(Refused);
    }
    Ok(())
}

fn check_columns(
    tx: &Transaction<'_>,
    table: &Table,
    budget: &mut SchemaBudget,
) -> Result<(), Refused> {
    // table_xinfo includes hidden/generated columns, so an extra one shows.
    let mut statement = tx.prepare(
        "SELECT cid, name, type, \"notnull\", dflt_value, pk, hidden
           FROM pragma_table_xinfo(?1, 'main') ORDER BY cid LIMIT ?2",
    )?;
    let mut rows = statement.query(params![table.name, (table.columns.len() + 1) as i64])?;
    for (position, column) in table.columns.iter().enumerate() {
        let row = rows.next()?.ok_or(Refused)?;
        budget.record()?;
        let matches = integer(row.get_ref(0)?)? == position as i64
            && budget.required_text(row.get_ref(1)?)? == column.name
            && budget.required_text(row.get_ref(2)?)? == column.declared_type
            && integer(row.get_ref(3)?)? == column.not_null
            && budget.text(row.get_ref(4)?)? == column.default_sql
            && integer(row.get_ref(5)?)? == column.primary_key_ordinal
            && integer(row.get_ref(6)?)? == 0;
        if !matches {
            return Err(Refused);
        }
    }
    if rows.next()?.is_some() {
        return Err(Refused);
    }
    Ok(())
}

fn check_unique_keys(
    tx: &Transaction<'_>,
    table: &Table,
    budget: &mut SchemaBudget,
) -> Result<(), Refused> {
    if table.rowid_alias_key {
        // A single INTEGER PRIMARY KEY of an ordinary rowid table (wr=0 and
        // the exact declared type were checked above) is the rowid itself.
        let key: Vec<&str> = table
            .columns
            .iter()
            .filter(|c| c.primary_key_ordinal > 0)
            .map(|c| c.name)
            .collect();
        let only = table.columns.iter().find(|c| c.primary_key_ordinal == 1);
        if key.len() != 1 || only.map(|c| c.declared_type) != Some("INTEGER") {
            return Err(Refused);
        }
    }
    // Bounded index list; only unique, non-partial indexes are candidates.
    let mut candidates: Vec<(String, bool)> = Vec::new();
    {
        let mut statement = tx.prepare(
            "SELECT name, \"unique\", origin, partial FROM pragma_index_list(?1, 'main')
              ORDER BY seq LIMIT ?2",
        )?;
        let mut rows = statement.query(params![table.name, (MAX_INDEXES_PER_TABLE + 1) as i64])?;
        let mut indexes = 0usize;
        while let Some(row) = rows.next()? {
            indexes += 1;
            if indexes > MAX_INDEXES_PER_TABLE {
                return Err(Refused);
            }
            budget.record()?;
            let name = budget.required_text(row.get_ref(0)?)?;
            let unique = integer(row.get_ref(1)?)?;
            let origin = budget.required_text(row.get_ref(2)?)?;
            let partial = integer(row.get_ref(3)?)?;
            if unique == 1 && partial == 0 {
                candidates.push((name.to_owned(), origin == "pk"));
            }
        }
    }
    let primary: Vec<&str> = {
        let mut key: Vec<&Column> = table
            .columns
            .iter()
            .filter(|c| c.primary_key_ordinal > 0)
            .collect();
        key.sort_by_key(|c| c.primary_key_ordinal);
        key.iter().map(|c| c.name).collect()
    };
    for required in table.unique_keys {
        let is_primary = *required == primary.as_slice();
        let mut found = false;
        for (name, primary_origin) in &candidates {
            if is_primary && !primary_origin {
                continue;
            }
            if index_key_matches(tx, name, required, budget)? {
                found = true;
                break;
            }
        }
        if !found {
            return Err(Refused);
        }
    }
    Ok(())
}

/// The index's key columns (key=1, in seqno order) are exactly `required`,
/// each with BINARY collation.
fn index_key_matches(
    tx: &Transaction<'_>,
    index: &str,
    required: &[&str],
    budget: &mut SchemaBudget,
) -> Result<bool, Refused> {
    let mut statement = tx.prepare(
        "SELECT name, coll, key FROM pragma_index_xinfo(?1, 'main') ORDER BY seqno LIMIT ?2",
    )?;
    let remaining = MAX_SCHEMA_RECORDS.saturating_sub(budget.records) + 1;
    let mut rows = statement.query(params![index, remaining as i64])?;
    let mut keys = 0usize;
    let mut matches = true;
    while let Some(row) = rows.next()? {
        budget.record()?;
        if integer(row.get_ref(2)?)? != 1 {
            continue;
        }
        let name = budget.required_text(row.get_ref(0)?)?;
        let collation = budget.required_text(row.get_ref(1)?)?;
        if required.get(keys) != Some(&name) || collation != "BINARY" {
            matches = false;
        }
        keys += 1;
    }
    Ok(matches && keys == required.len())
}

// ------------------------------------------------------------ record pass

/// Global R pass over the fixed named tables, each probed with the remaining
/// capacity + 1 before any data cell is read or copied.
fn count_records(tx: &Transaction<'_>) -> Result<[usize; 12], Refused> {
    let mut counts = [0usize; 12];
    let mut total = 0usize;
    for (index, table) in TABLES.iter().enumerate() {
        let remaining = MAX_RECORDS - total;
        let sql = format!("SELECT 1 FROM main.{} LIMIT ?1", table.name);
        let mut statement = tx.prepare(&sql)?;
        let mut rows = statement.query(params![(remaining + 1) as i64])?;
        let mut count = 0usize;
        while rows.next()?.is_some() {
            count += 1;
            if count > remaining {
                return Err(Refused);
            }
        }
        counts[index] = count;
        total += count;
    }
    Ok(counts)
}

/// All seven known migration versions exactly once, nothing else, before any
/// data row is constructed. Borrowed comparisons only.
fn check_migrations(tx: &Transaction<'_>) -> Result<(), Refused> {
    let mut statement = tx.prepare(
        "SELECT CASE WHEN typeof(version) = 'text' AND length(CAST(version AS BLOB)) <= ?1
                     THEN version END
           FROM main.registry_migrations ORDER BY version COLLATE BINARY LIMIT ?2",
    )?;
    let mut rows = statement.query(params![
        MAX_TEXT_UTF8_BYTES as i64,
        (KNOWN_MIGRATIONS.len() + 1) as i64
    ])?;
    for known in KNOWN_MIGRATIONS {
        let row = rows.next()?.ok_or(Refused)?;
        match row.get_ref(0)? {
            ValueRef::Text(raw) if raw == known.as_bytes() => {}
            _ => return Err(Refused),
        }
    }
    if rows.next()?.is_some() {
        return Err(Refused);
    }
    Ok(())
}

// ------------------------------------------------------------ data pass

struct Budget {
    /// Records the global pass admitted; the data pass may not exceed them.
    records_admitted: usize,
    usage: CaptureUsage,
}

impl Budget {
    fn new(records_admitted: usize) -> Self {
        Self {
            records_admitted,
            usage: CaptureUsage {
                records: 0,
                retained_utf8_bytes: 0,
                json_nodes: 0,
            },
        }
    }

    fn record(&mut self) -> Result<(), Refused> {
        let total = self.usage.records.checked_add(1).ok_or(Refused)?;
        if total > self.records_admitted || total > MAX_RECORDS {
            return Err(Refused);
        }
        self.usage.records = total;
        Ok(())
    }

    fn retained_after(&self, bytes: usize) -> Result<usize, Refused> {
        match self.usage.retained_utf8_bytes.checked_add(bytes) {
            Some(total) if total <= MAX_RETAINED_UTF8_BYTES => Ok(total),
            _ => Err(Refused),
        }
    }

    /// Exact borrowed length and remaining B are checked before the copy.
    fn text(&mut self, raw: &[u8]) -> Result<Box<str>, Refused> {
        if raw.len() > MAX_TEXT_UTF8_BYTES {
            return Err(Refused);
        }
        let total = self.retained_after(raw.len())?;
        let text = std::str::from_utf8(raw).map_err(|_| Refused)?;
        let owned: Box<str> = text.into();
        self.usage.retained_utf8_bytes = total;
        Ok(owned)
    }

    /// Remaining B is checked first; the unchanged carrier then checks bytes,
    /// UTF-8, depth, decoded keys/duplicates and min(remaining J, per-document
    /// limit) before its sole owned copy. Both counters change only after.
    fn json(&mut self, raw: &[u8]) -> Result<OriginalJson, Refused> {
        if raw.len() > MAX_JSON_UTF8_BYTES {
            return Err(Refused);
        }
        let bytes = self.retained_after(raw.len())?;
        let remaining_nodes = MAX_AGGREGATE_JSON_NODES
            .checked_sub(self.usage.json_nodes)
            .ok_or(Refused)?;
        let json =
            OriginalJson::parse_with_node_limit(raw, remaining_nodes).map_err(|_| Refused)?;
        let nodes = self
            .usage
            .json_nodes
            .checked_add(json.node_count())
            .ok_or(Refused)?;
        if nodes > MAX_AGGREGATE_JSON_NODES {
            return Err(Refused);
        }
        self.usage.retained_utf8_bytes = bytes;
        self.usage.json_nodes = nodes;
        Ok(json)
    }
}

/// Each logical cell is a validity marker followed by its guarded value, so
/// oversized or wrongly typed values never cross SQLite's projection boundary.
fn guard_sql(column: &Column) -> String {
    let name = column.name;
    let text = |limit: usize| {
        format!("typeof({name}) = 'text' AND length(CAST({name} AS BLOB)) <= {limit}")
    };
    let condition = match column.cell {
        Cell::Text | Cell::TrialKind => text(MAX_TEXT_UTF8_BYTES),
        Cell::NullableText => format!("{name} IS NULL OR ({})", text(MAX_TEXT_UTF8_BYTES)),
        Cell::Json => text(MAX_JSON_UTF8_BYTES),
        Cell::NullableJson => format!("{name} IS NULL OR ({})", text(MAX_JSON_UTF8_BYTES)),
        Cell::Integer(minimum, maximum) => {
            format!("typeof({name}) = 'integer' AND {name} BETWEEN {minimum} AND {maximum}")
        }
    };
    format!("CASE WHEN {condition} THEN 1 ELSE 0 END, CASE WHEN {condition} THEN {name} END")
}

fn order_sql(table: &Table) -> String {
    table
        .order
        .iter()
        .map(|&position| {
            let column = &table.columns[position];
            match column.cell {
                Cell::Integer(..) => column.name.to_owned(),
                _ => format!("{} COLLATE BINARY", column.name),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn read_table(
    tx: &Transaction<'_>,
    table: &Table,
    counted: usize,
    budget: &mut Budget,
) -> Result<Vec<Cells>, Refused> {
    let projection = table
        .columns
        .iter()
        .map(guard_sql)
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT {projection} FROM main.{} ORDER BY {} LIMIT ?1",
        table.name,
        order_sql(table)
    );
    let mut statement = tx.prepare(&sql)?;
    let mut rows = statement.query(params![(counted + 1) as i64])?;
    let mut output: Vec<Cells> = Vec::with_capacity(counted);
    let mut previous_key: Option<Vec<KeyPart>> = None;
    while let Some(row) = rows.next()? {
        if output.len() == counted {
            return Err(Refused);
        }
        budget.record()?;
        let mut values = Vec::with_capacity(table.columns.len());
        for (position, column) in table.columns.iter().enumerate() {
            values.push(read_cell(row, position, column, budget)?);
        }
        let key: Vec<KeyPart> = table
            .order
            .iter()
            .map(|&position| key_part(&values[position]))
            .collect::<Result<_, _>>()?;
        // The fixed unique order must be strictly increasing; NULL keys and
        // duplicates were refused, so any non-increase is a broken key.
        if previous_key
            .as_ref()
            .is_some_and(|previous| previous >= &key)
        {
            return Err(Refused);
        }
        previous_key = Some(key);
        output.push(Cells(values.into_iter()));
    }
    if output.len() != counted {
        return Err(Refused);
    }
    Ok(output)
}

fn marked<'a>(row: &'a Row<'_>, position: usize) -> Result<ValueRef<'a>, Refused> {
    if !matches!(row.get_ref(2 * position)?, ValueRef::Integer(1)) {
        return Err(Refused);
    }
    Ok(row.get_ref(2 * position + 1)?)
}

fn read_cell(
    row: &Row<'_>,
    position: usize,
    column: &Column,
    budget: &mut Budget,
) -> Result<CellValue, Refused> {
    let value = marked(row, position)?;
    match (column.cell, value) {
        (Cell::NullableText | Cell::NullableJson, ValueRef::Null) => Ok(CellValue::Null),
        (Cell::Text | Cell::NullableText, ValueRef::Text(raw)) => {
            Ok(CellValue::Text(budget.text(raw)?))
        }
        (Cell::TrialKind, ValueRef::Text(raw)) => {
            if !TRIAL_KINDS.iter().any(|kind| kind.as_bytes() == raw) {
                return Err(Refused);
            }
            Ok(CellValue::Text(budget.text(raw)?))
        }
        (Cell::Json | Cell::NullableJson, ValueRef::Text(raw)) => {
            Ok(CellValue::Json(budget.json(raw)?))
        }
        (Cell::Integer(minimum, maximum), ValueRef::Integer(value))
            if (minimum..=maximum).contains(&value) =>
        {
            Ok(CellValue::Integer(value))
        }
        _ => Err(Refused),
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum KeyPart {
    Integer(i64),
    Bytes(Vec<u8>),
}

fn key_part(value: &CellValue) -> Result<KeyPart, Refused> {
    match value {
        CellValue::Integer(value) => Ok(KeyPart::Integer(*value)),
        CellValue::Text(text) => Ok(KeyPart::Bytes(text.as_bytes().to_vec())),
        CellValue::Null | CellValue::Json(_) => Err(Refused),
    }
}

#[cfg(test)]
#[path = "trial_ledger_capture_controls.rs"]
mod controls;

//! P13c-4b-2c-5b design-2b bounded trial consumer
//! (docs/plans/research-original-trial-consumer-v1.md).
//!
//! One composed operation over the sealed workspace graph and the sealed
//! registry capture. It measures the whole registry and the whole target from
//! retained lengths and node counts, adds its documents to the joint
//! preparation gate and its work to the whole-stage reservation, and only after
//! the existing lineage, warmup and market stages runs the `verify_chain`
//! equivalent over every event and batch, then the corpus link order on the
//! admission's batch. No SQL, no registry handle, no producer call. Every
//! refusal is the one static `original_trial_invalid`.
use std::cmp::Ordering;
use std::io::Write as _;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::market::{self, measure};
use super::{
    OriginalMarketProjectionObservation, OriginalWarmupObservation, PreparedOriginalLineage,
    SourceRowsObservation, Work,
};
use crate::error::{AppError, AppResult};
use crate::research::trial_ledger::{
    CapturedBatchRow, CapturedEventRow, OriginalTrialRegistryRowsCapture,
};

mod split;

const DIAGNOSTIC: &str = "original_trial_invalid";
const GENESIS_PREFIX: &[u8] = b"trial-ledger-v1:genesis:";
const EVENT_PREFIX: &str = "trial-event-v1:";
const BATCH_PREFIX: &str = "trial-batch-v1:";
const FAMILY_PREFIX: &str = "trial-family-v1:";
const SPLIT_PREFIX: &str = "trial-split-v1:";
const PAYLOAD_KEYS: [&str; 19] = [
    "benchmarkId",
    "benchmarkParamsHash",
    "candidateIndex",
    "datasetHash",
    "effective",
    "engineFingerprintHash",
    "familyId",
    "hypothesisHash",
    "idempotencyKey",
    "kind",
    "legacyAttemptKey",
    "reproductionOf",
    "requestId",
    "seedsHash",
    "snapshotId",
    "splitHash",
    "strategyHash",
    "version",
    "workspaceId",
];

fn invalid() -> AppError {
    AppError::Other(DIAGNOSTIC.into())
}
fn add(a: usize, b: usize) -> AppResult<usize> {
    a.checked_add(b).ok_or_else(invalid)
}
fn mul(a: usize, b: usize) -> AppResult<usize> {
    a.checked_mul(b).ok_or_else(invalid)
}

// ------------------------------------------------------------ stages and tap

/// The fixed stage order of §2.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    Measure,
    JointGate,
    Reserve,
    WarmupMarketVerify,
    GlobalValidation,
    Conflicts,
    AdmissionBatch,
    Origin,
    Kind,
    Identity,
    MarketLinks,
    Membership,
    AttemptLinks,
    Finish,
}

impl Stage {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::Measure => "measure",
            Stage::JointGate => "joint_gate",
            Stage::Reserve => "reserve",
            Stage::WarmupMarketVerify => "warmup_market_verify",
            Stage::GlobalValidation => "global_validation",
            Stage::Conflicts => "conflicts",
            Stage::AdmissionBatch => "admission_batch",
            Stage::Origin => "origin",
            Stage::Kind => "kind",
            Stage::Identity => "identity",
            Stage::MarketLinks => "market_links",
            Stage::Membership => "membership",
            Stage::AttemptLinks => "attempt_links",
            Stage::Finish => "finish",
        }
    }
}

fn enter(stage: Stage) {
    #[cfg(test)]
    probe::STAGE.with(|s| s.set(stage));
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

#[cfg(test)]
fn mutant(m: probe::Mutant) -> bool {
    probe::MUTANT.with(|v| v.get() == Some(m))
}

// ------------------------------------------------------------ counted work

/// Every counter is bumped where the work happens, never from a formula.
mod count {
    #[cfg(test)]
    use super::probe::{COUNTS, EARLY, RESERVED};

    #[cfg(test)]
    fn bump(f: impl FnOnce(&mut super::probe::Counts)) {
        if !RESERVED.with(std::cell::Cell::get) {
            EARLY.with(|e| e.set(true));
        }
        COUNTS.with(|c| {
            let mut v = c.get();
            f(&mut v);
            c.set(v);
        });
    }
    pub(super) fn hashed(_n: usize) {
        #[cfg(test)]
        bump(|c| c.hash += _n);
    }
    pub(super) fn split_hashed(_n: usize) {
        #[cfg(test)]
        bump(|c| c.split_hash += _n);
    }
    pub(super) fn copied(_n: usize) {
        #[cfg(test)]
        bump(|c| c.copy += _n);
    }
    pub(super) fn scanned(_n: usize) {
        #[cfg(test)]
        bump(|c| c.analysis += _n);
    }
    pub(super) fn nodes(_n: usize) {
        #[cfg(test)]
        bump(|c| c.clones += _n);
    }
    pub(super) fn output(_n: usize) {
        #[cfg(test)]
        bump(|c| {
            c.output += _n;
            c.copy += _n;
        });
    }
    pub(super) fn prepared(_bytes: usize, _nodes: usize) {
        #[cfg(test)]
        bump(|c| {
            c.prepared_bytes += _bytes;
            c.prepared_nodes += _nodes;
        });
    }
}

/// Key and string bytes a constructed value owns.
#[cfg(test)]
fn owned_text(value: &Value) -> usize {
    match value {
        Value::String(s) => s.len(),
        Value::Array(items) => items.iter().map(owned_text).sum(),
        Value::Object(map) => map.iter().map(|(k, v)| k.len() + owned_text(v)).sum(),
        _ => 0,
    }
}

/// Byte equality, charged as the bytes it examines.
fn same(a: &[u8], b: &[u8]) -> bool {
    count::scanned(1 + a.len().min(b.len()));
    a == b
}
fn same_text(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same(a.as_bytes(), b.as_bytes()),
        (None, None) => {
            count::scanned(1);
            true
        }
        _ => {
            count::scanned(1);
            false
        }
    }
}
fn ordered(a: &str, b: &str) -> Ordering {
    count::scanned(1 + a.len().min(b.len()));
    a.as_bytes().cmp(b.as_bytes())
}

struct Hasher {
    inner: Sha256,
    split: bool,
}
impl Hasher {
    fn new() -> Self {
        Self {
            inner: Sha256::new(),
            split: false,
        }
    }
    fn update(&mut self, bytes: &[u8]) {
        if self.split {
            count::split_hashed(bytes.len());
        } else {
            count::hashed(bytes.len());
        }
        self.inner.update(bytes);
    }
    fn hex(self) -> [u8; 64] {
        let mut out = [0u8; 64];
        hex::encode_to_slice(self.inner.finalize(), &mut out).expect("64 hex digits");
        count::copied(64);
        out
    }
}
fn digest(bytes: &[u8]) -> [u8; 64] {
    let mut h = Hasher::new();
    h.update(bytes);
    h.hex()
}
/// `stored == prefix + hex`, without building the expected text.
fn is_prefixed(stored: &str, prefix: &str, hex: &[u8; 64]) -> bool {
    let s = stored.as_bytes();
    s.len() == prefix.len() + 64
        && same(&s[..prefix.len()], prefix.as_bytes())
        && same(&s[prefix.len()..], hex)
}

/// One parse of one stored document; charged as prepared, copied, scanned
/// and parsed nodes.
fn parse(raw: &[u8]) -> AppResult<Value> {
    count::scanned(raw.len());
    count::copied(raw.len());
    let value: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
    #[cfg(test)]
    {
        let n = measure::value(&value)?.1;
        count::nodes(n);
        count::prepared(raw.len(), n);
    }
    Ok(value)
}

/// Canonical JSON (sorted keys, compact) appended to `out`, identical to
/// `research::canonical_json`; charged as written bytes copied and scanned.
fn write_canonical(value: &Value, out: &mut Vec<u8>) -> AppResult<()> {
    let before = out.len();
    canonical(value, out)?;
    count::copied(out.len() - before);
    count::scanned(out.len() - before);
    Ok(())
}
fn canonical(value: &Value, out: &mut Vec<u8>) -> AppResult<()> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Value::Number(n) => write!(out, "{n}").map_err(|_| invalid())?,
        Value::String(s) => serde_json::to_writer(&mut *out, s).map_err(|_| invalid())?,
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                canonical(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            // A sorted map iterates in key order already; anything else is
            // sorted here, so the bytes never depend on map order.
            let mut keys: Vec<&String> = map.keys().collect();
            if keys
                .windows(2)
                .any(|w| ordered(w[0], w[1]) != Ordering::Less)
            {
                keys.sort_by(|a, b| ordered(a, b));
            }
            out.push(b'{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                serde_json::to_writer(&mut *out, key).map_err(|_| invalid())?;
                out.push(b':');
                canonical(&map[*key], out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

// ------------------------------------------------------------ measure (§3, §4)

/// Every §3/§4 quantity of one composed observation, measured from retained
/// lengths, node counts and prepared values only.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct TrialWork {
    pub(crate) events: usize,
    pub(crate) batches: usize,
    pub(crate) candidates: usize,
    pub(crate) text: usize,
    pub(crate) document_bytes: usize,
    pub(crate) document_nodes: usize,
    pub(crate) identity_bytes: usize,
    pub(crate) identity_nodes: usize,
    /// The reserved split-identity part of `identity_bytes` / `identity_nodes`.
    pub(crate) split_bytes: usize,
    pub(crate) split_nodes: usize,
    pub(crate) sort: usize,
    pub(crate) hash: usize,
    pub(crate) copy: usize,
    pub(crate) analysis: usize,
    pub(crate) clones: usize,
    pub(crate) output: usize,
}

fn ceil_log2_plus_one(k: usize) -> usize {
    // smallest c with 2^c >= k + 1
    let mut c = 0;
    while c < usize::BITS as usize && (1usize << c) <= k {
        c += 1;
    }
    c
}

fn optional_len(text: Option<&str>) -> usize {
    text.map_or(0, str::len)
}

/// The registry part: every event and batch of the capture, the genesis and
/// the family key. Runs before preparation so its documents join joint P.
fn measure_registry(
    rows: &SourceRowsObservation,
    capture: &OriginalTrialRegistryRowsCapture,
) -> AppResult<TrialWork> {
    let rid = capture.registry_id();
    let mut w = TrialWork {
        events: capture.trial_events().len(),
        batches: capture.trial_batches().len(),
        text: rid.len(),
        hash: add(GENESIS_PREFIX.len(), rid.len())?,
        ..TrialWork::default()
    };
    for e in capture.trial_events() {
        let payload = e.payload_json();
        for cell in [
            e.event_id().len(),
            e.chain().len(),
            payload.as_bytes().len(),
            optional_len(e.family_id()),
            e.kind().len(),
            e.idempotency_key().len(),
            e.batch_id().len(),
            e.origin_registry_id().len(),
        ] {
            w.text = add(w.text, cell)?;
        }
        w.document_bytes = add(w.document_bytes, payload.as_bytes().len())?;
        w.document_nodes = add(w.document_nodes, payload.node_count())?;
        w.hash = add(
            add(w.hash, payload.as_bytes().len())?,
            add(64, e.event_id().len())?,
        )?;
    }
    for b in capture.trial_batches() {
        let members = b.members_json();
        let (m, n) = (members.as_bytes().len(), members.node_count());
        for cell in [
            b.batch_id().len(),
            optional_len(b.family_id()),
            m,
            b.origin_registry_id().len(),
        ] {
            w.text = add(w.text, cell)?;
        }
        w.document_bytes = add(w.document_bytes, m)?;
        w.document_nodes = add(w.document_nodes, n)?;
        let identity = batch_identity_len(b)?;
        w.identity_bytes = add(w.identity_bytes, identity)?;
        w.identity_nodes = add(w.identity_nodes, add(3, n)?)?;
        w.hash = add(w.hash, identity)?;
        let k = n.saturating_sub(1) / 3;
        let pairs = m.saturating_sub(add(mul(8, k)?, 1)?);
        w.sort = add(w.sort, mul(mul(2, ceil_log2_plus_one(k))?, pairs)?)?;
    }
    let family = family_key_len(&rows.roots.admission.instrument_id)?;
    w.identity_bytes = add(w.identity_bytes, family)?;
    w.identity_nodes = add(w.identity_nodes, 3)?;
    w.hash = add(w.hash, family)?;
    Ok(w)
}

/// `{"familyId":F,"members":M,"version":"trial-batch-v1"}` with stored members.
fn batch_identity_len(b: &CapturedBatchRow) -> AppResult<usize> {
    let family = match b.family_id() {
        Some(f) => measure::text(f)?,
        None => 4,
    };
    add(add(51, family)?, b.members_json().as_bytes().len())
}

/// `{"instrumentId":I,"version":"trial-family-v1"}`.
fn family_key_len(instrument: &str) -> AppResult<usize> {
    add(45, measure::text(instrument)?)
}

/// `{"identity":X,"version":"trial-split-v1"}` around one identity document.
const SPLIT_WRAPPER: usize = 40;

/// The target part: per enumerated candidate the canonical seeds and engine
/// fingerprint (borrowed) and the wrapped split identity (constructed).
fn measure_candidates(p: &PreparedOriginalLineage<'_>, mut w: TrialWork) -> AppResult<TrialWork> {
    let m = p.plan().candidates.len();
    w.candidates = m;
    let (split_bytes, split_nodes) = split::reserve(p.config(), p.rows().dataset.candle_count)?;
    let wrapped = add(SPLIT_WRAPPER, split_bytes)?;
    for i in 0..m {
        let attempt = p.attempts().get(i).ok_or_else(invalid)?;
        let seeds = measure::value(attempt.input().get("seeds").ok_or_else(invalid)?)?.0;
        let engine = measure::value(attempt.engine())?.0;
        let bytes = add(add(seeds, engine)?, wrapped)?;
        w.identity_bytes = add(w.identity_bytes, bytes)?;
        w.identity_nodes = add(w.identity_nodes, add(2, split_nodes)?)?;
        w.split_bytes = add(w.split_bytes, wrapped)?;
        w.split_nodes = add(w.split_nodes, add(2, split_nodes)?)?;
        w.hash = add(w.hash, bytes)?;
    }
    totals(w)
}

fn totals(mut w: TrialWork) -> AppResult<TrialWork> {
    let bytes = add(add(w.text, w.document_bytes)?, w.identity_bytes)?;
    let nodes = add(w.document_nodes, w.identity_nodes)?;
    let rows = add(add(add(w.events, w.batches)?, w.candidates)?, 4)?;
    w.output = add(128, mul(72, w.candidates)?)?;
    let fixed = add(mul(64, nodes)?, mul(256, rows)?)?;
    w.copy = add(add(mul(4, bytes)?, fixed)?, w.output)?;
    w.analysis = add(add(mul(16, bytes)?, fixed)?, w.sort)?;
    w.clones = add(w.document_nodes, mul(2, w.identity_nodes)?)?;
    Ok(w)
}

// ------------------------------------------------------------ the observation

/// Complete historical trial lineage of one campaign run, with no source or
/// admission authority. Exists only after stage 14.
#[derive(Clone, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct OriginalTrialObservation {
    market: OriginalMarketProjectionObservation,
    batch_digest: String,
    family_digest: String,
    members: Vec<OriginalTrialMember>,
}

#[derive(Clone, Eq, PartialEq)]
pub(in crate::research::confirmation_inputs) struct OriginalTrialMember {
    candidate_index: i64,
    event_digest: String,
}

impl OriginalTrialObservation {
    pub(in crate::research::confirmation_inputs) fn market(
        &self,
    ) -> &OriginalMarketProjectionObservation {
        &self.market
    }
    pub(in crate::research::confirmation_inputs) fn batch_digest(&self) -> &str {
        &self.batch_digest
    }
    pub(in crate::research::confirmation_inputs) fn family_digest(&self) -> &str {
        &self.family_digest
    }
    pub(in crate::research::confirmation_inputs) fn members(&self) -> &[OriginalTrialMember] {
        &self.members
    }
}

impl OriginalTrialMember {
    pub(in crate::research::confirmation_inputs) fn candidate_index(&self) -> i64 {
        self.candidate_index
    }
    pub(in crate::research::confirmation_inputs) fn event_digest(&self) -> &str {
        &self.event_digest
    }
}

pub(in crate::research::confirmation_inputs) fn observe_original_trial(
    rows: &SourceRowsObservation,
    capture: &OriginalTrialRegistryRowsCapture,
) -> AppResult<OriginalTrialObservation> {
    observe_inner(rows, capture).map_err(|_| invalid())
}

fn observe_inner(
    rows: &SourceRowsObservation,
    capture: &OriginalTrialRegistryRowsCapture,
) -> AppResult<OriginalTrialObservation> {
    enter(Stage::Measure);
    let registry = measure_registry(rows, capture)?;
    #[allow(unused_mut)]
    let mut parse = Work {
        bytes: registry.document_bytes,
        nodes: registry.document_nodes,
    };
    #[cfg(test)]
    {
        if mutant(probe::Mutant::OmitTrialParse) {
            parse = Work { bytes: 0, nodes: 0 };
        }
        probe::GATED.with(|g| g.set(Some((parse.bytes, parse.nodes))));
    }
    enter(Stage::JointGate);
    let (market, trial) = market::observe_composed(
        rows,
        parse,
        |p| {
            enter(Stage::Measure);
            let w = measure_candidates(p, registry)?;
            #[cfg(test)]
            {
                probe::PLANNED.with(|v| v.set(Some(w)));
                if mutant(probe::Mutant::OutputBeforeReserve) {
                    count::output(64);
                }
            }
            enter(Stage::JointGate);
            #[allow(unused_mut)]
            let mut extra = (w.hash, w.copy, w.analysis, w.clones, w.output);
            #[cfg(test)]
            {
                use probe::Mutant::*;
                if mutant(OmitHash) {
                    extra.0 = 0;
                }
                if mutant(OmitCopy) {
                    extra.1 = 0;
                }
                if mutant(OmitAnalysis) {
                    extra.2 = 0;
                }
                if mutant(OmitClones) {
                    extra.3 = 0;
                }
                if mutant(OmitOutput) {
                    extra.4 = 0;
                }
            }
            #[cfg(test)]
            probe::RESERVED_EXTRA.with(|r| r.set(Some(extra)));
            Ok(extra)
        },
        || {
            enter(Stage::Reserve);
            #[cfg(test)]
            probe::RESERVED.with(|r| r.set(true));
            enter(Stage::WarmupMarketVerify);
        },
        |p, warmup| stages(p, warmup, capture),
    )?;
    let _ = registry;
    Ok(OriginalTrialObservation {
        market,
        batch_digest: trial.batch_digest,
        family_digest: trial.family_digest,
        members: trial.members,
    })
}

struct Linked {
    batch_digest: String,
    family_digest: String,
    members: Vec<OriginalTrialMember>,
}

// ------------------------------------------------------------ stage 5

/// Every parsed payload and, per batch in capture order, its events' indexes.
struct Validated {
    payloads: Vec<Value>,
    groups: Vec<Vec<usize>>,
}

/// Binary search over the strictly ascending capture batches. It is charged
/// the most probes any position could take, so the counted work never depends
/// on where a (content-addressed, hence random-looking) batch ID sorts.
fn find_batch(batches: &[CapturedBatchRow], batch_id: &str) -> Option<usize> {
    count::scanned(ceil_log2_plus_one(batches.len()) * (1 + batch_id.len()));
    batches
        .binary_search_by(|b| b.batch_id().as_bytes().cmp(batch_id.as_bytes()))
        .ok()
}

fn global_validation(capture: &OriginalTrialRegistryRowsCapture) -> AppResult<Validated> {
    const BROKEN: &str = "global_validation_broken";
    let events = capture.trial_events();
    let batches = capture.trial_batches();
    for w in batches.windows(2) {
        require(
            ordered(w[0].batch_id(), w[1].batch_id()) == Ordering::Less,
            BROKEN,
        )?;
    }
    let mut genesis = Hasher::new();
    genesis.update(GENESIS_PREFIX);
    genesis.update(capture.registry_id().as_bytes());
    let mut previous = genesis.hex();
    let mut payloads = Vec::with_capacity(events.len());
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); batches.len()];
    #[cfg(test)]
    let filtered = |e: &CapturedEventRow| {
        mutant(probe::Mutant::FilterUnrelated)
            && probe::TARGET.with(|t| t.borrow().as_deref() != Some(e.batch_id()))
    };
    for (i, e) in events.iter().enumerate() {
        #[cfg(test)]
        if filtered(e) {
            payloads.push(Value::Null);
            continue;
        }
        require(e.seq() == i as i64 + 1, BROKEN)?;
        let raw = e.payload_json().as_bytes();
        require(
            is_prefixed(e.event_id(), EVENT_PREFIX, &digest(raw)),
            BROKEN,
        )?;
        let payload = parse(raw)?;
        #[cfg(test)]
        for _ in 0..probe::EXTRA_PAYLOAD_COPIES.with(std::cell::Cell::get) {
            count::copied(raw.len());
            std::hint::black_box(raw.to_vec());
        }
        require(
            same_text(payload["familyId"].as_str(), e.family_id())
                && same_text(payload["kind"].as_str(), Some(e.kind()))
                && payload["effective"].as_bool() == Some(e.effective() == 1)
                && same_text(
                    payload["idempotencyKey"].as_str(),
                    Some(e.idempotency_key()),
                ),
            BROKEN,
        )?;
        #[allow(unused_mut)]
        let mut chain_ok = true;
        #[cfg(test)]
        let skip_chain = mutant(probe::Mutant::SkipChain);
        #[cfg(not(test))]
        let skip_chain = false;
        if !skip_chain {
            let mut step = Hasher::new();
            step.update(&previous);
            step.update(e.event_id().as_bytes());
            let next = step.hex();
            chain_ok = same(e.chain().as_bytes(), &next);
        }
        require(chain_ok && e.chain().len() == 64, BROKEN)?;
        previous.copy_from_slice(e.chain().as_bytes());
        let batch = find_batch(batches, e.batch_id()).ok_or_else(|| refuse(BROKEN))?;
        groups[batch].push(i);
        payloads.push(payload);
    }
    // Every batch is checked whole before the stage refuses: batches come in
    // batch-ID order, which is content-addressed, so stopping at the first
    // broken one would make the counted work depend on where it sorts.
    let mut buffer = Vec::new();
    let mut whole = true;
    for (bi, b) in batches.iter().enumerate() {
        #[cfg(test)]
        if mutant(probe::Mutant::FilterUnrelated)
            && probe::TARGET.with(|t| t.borrow().as_deref() != Some(b.batch_id()))
        {
            continue;
        }
        whole &= batch_holds(b, &groups[bi], events, &mut buffer)?;
    }
    require(whole, BROKEN)?;
    Ok(Validated { payloads, groups })
}

/// One batch's framing: its identity hash and its stored members against the
/// events grouped under it. `Ok(false)` is a broken batch.
fn batch_holds(
    b: &CapturedBatchRow,
    group: &[usize],
    events: &[CapturedEventRow],
    buffer: &mut Vec<u8>,
) -> AppResult<bool> {
    let members = parse(b.members_json().as_bytes())?;
    #[cfg(test)]
    let skip_identity = mutant(probe::Mutant::SkipBatchIdentity);
    #[cfg(not(test))]
    let skip_identity = false;
    if !skip_identity {
        buffer.clear();
        buffer.extend_from_slice(b"{\"familyId\":");
        match b.family_id() {
            Some(f) => serde_json::to_writer(&mut *buffer, f).map_err(|_| invalid())?,
            None => buffer.extend_from_slice(b"null"),
        }
        buffer.extend_from_slice(b",\"members\":");
        count::copied(buffer.len());
        write_canonical(&members, buffer)?;
        let tail = buffer.len();
        buffer.extend_from_slice(b",\"version\":\"trial-batch-v1\"}");
        count::copied(buffer.len() - tail);
        // Stored members are canonical, so the identity is exactly the
        // reserved length; anything else is not this registry's framing.
        if buffer.len() != batch_identity_len(b)?
            || !is_prefixed(b.batch_id(), BATCH_PREFIX, &digest(buffer))
        {
            return Ok(false);
        }
    }
    let mut stored: Vec<(&str, &str)> = group
        .iter()
        .map(|&i| (events[i].idempotency_key(), events[i].event_id()))
        .collect();
    merge_sort(&mut stored);
    let Some(listed) = members.as_array() else {
        return Ok(false);
    };
    if listed.len() != stored.len() {
        return Ok(false);
    }
    for (pair, (key, event_id)) in listed.iter().zip(&stored) {
        let holds = pair.as_array().is_some_and(|pair| {
            pair.len() == 2
                && same_text(pair[0].as_str(), Some(key))
                && same_text(pair[1].as_str(), Some(event_id))
        });
        if !holds {
            return Ok(false);
        }
    }
    Ok(true)
}

fn pair_order(a: &(&str, &str), b: &(&str, &str)) -> Ordering {
    ordered(a.0, b.0).then_with(|| ordered(a.1, b.1))
}

/// Bottom-up merge sort: at most ceil(log2 k) levels, each comparing every
/// pair at most once per element written (§3 `St`).
fn merge_sort<'a>(v: &mut Vec<(&'a str, &'a str)>) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let mut src = std::mem::take(v);
    let mut dst = src.clone();
    let mut width = 1;
    while width < n {
        let mut start = 0;
        while start < n {
            let mid = (start + width).min(n);
            let end = (start + 2 * width).min(n);
            let (mut i, mut j, mut k) = (start, mid, start);
            while i < mid && j < end {
                if pair_order(&src[j], &src[i]) == Ordering::Less {
                    dst[k] = src[j];
                    j += 1;
                } else {
                    dst[k] = src[i];
                    i += 1;
                }
                k += 1;
            }
            dst[k..k + (mid - i)].copy_from_slice(&src[i..mid]);
            k += mid - i;
            dst[k..k + (end - j)].copy_from_slice(&src[j..end]);
            start = end;
        }
        std::mem::swap(&mut src, &mut dst);
        width *= 2;
    }
    *v = src;
}

// ------------------------------------------------------------ stages 5 to 14

fn stages(
    p: &PreparedOriginalLineage<'_>,
    warmup: &OriginalWarmupObservation,
    capture: &OriginalTrialRegistryRowsCapture,
) -> AppResult<Linked> {
    let rows = p.rows();
    let rid = capture.registry_id();
    let events = capture.trial_events();
    let batches = capture.trial_batches();

    #[cfg(test)]
    probe::record_exact_split(p, warmup)?;

    enter(Stage::GlobalValidation);
    let Validated { payloads, groups } = global_validation(capture)?;

    enter(Stage::Conflicts);
    require(
        capture.family_conflicts().is_empty() && capture.registry_conflicts().is_empty(),
        "conflict_recorded",
    )?;

    enter(Stage::AdmissionBatch);
    let admission = &rows.roots.admission;
    #[allow(unused_mut)]
    let mut target = find_batch(batches, &admission.batch_id);
    #[cfg(test)]
    if mutant(probe::Mutant::SelectByAttemptLink) {
        target = rows.attempts.first().and_then(|a| {
            let linked = a.trial_event_id.as_deref()?;
            let e = events.iter().find(|e| e.event_id() == linked)?;
            find_batch(batches, e.batch_id())
        });
    }
    let t = target.ok_or_else(|| refuse("admission_batch_missing"))?;
    let batch = &batches[t];
    let members = &groups[t];

    enter(Stage::Origin);
    #[cfg(test)]
    let accept_origin = mutant(probe::Mutant::AcceptImportedOrigin);
    #[cfg(not(test))]
    let accept_origin = false;
    if !accept_origin {
        require(
            same(batch.origin_registry_id().as_bytes(), rid.as_bytes())
                && members
                    .iter()
                    .all(|&i| same(events[i].origin_registry_id().as_bytes(), rid.as_bytes())),
            "unsupported_target_origin",
        )?;
    }

    enter(Stage::Kind);
    #[cfg(test)]
    let accept_kind = mutant(probe::Mutant::AcceptNonVariant);
    #[cfg(not(test))]
    let accept_kind = false;
    for &i in members {
        let v = &payloads[i];
        require(
            (accept_kind || same_text(v["kind"].as_str(), Some("variant")))
                && v["legacyAttemptKey"].is_null()
                && v["requestId"].is_string(),
            "unsupported_target_kind",
        )?;
    }

    enter(Stage::Identity);
    const IDENTITY: &str = "target_identity_mismatch";
    let workspace = rows.roots.workspace.workspace_id.as_str();
    let mut request: Option<&str> = None;
    let mut key = Vec::new();
    for &i in members {
        let v = &payloads[i];
        let r = v["requestId"].as_str().ok_or_else(|| refuse(IDENTITY))?;
        match request {
            None => request = Some(r),
            Some(first) => require(same(first.as_bytes(), r.as_bytes()), IDENTITY)?,
        }
        require(
            same_text(v["workspaceId"].as_str(), Some(workspace)),
            IDENTITY,
        )?;
        let index = v["candidateIndex"]
            .as_u64()
            .ok_or_else(|| refuse(IDENTITY))?;
        key.clear();
        write!(key, "{workspace}:request:{r}:candidate:{index}").map_err(|_| invalid())?;
        count::copied(key.len());
        let stored = v["idempotencyKey"].as_str().unwrap_or_default();
        require(same(stored.as_bytes(), &key), IDENTITY)?;
    }

    enter(Stage::MarketLinks);
    const MARKET: &str = "market_link_mismatch";
    let instrument = admission.instrument_id.as_str();
    let mut family_key = Vec::new();
    family_key.extend_from_slice(b"{\"instrumentId\":");
    serde_json::to_writer(&mut family_key, instrument).map_err(|_| invalid())?;
    family_key.extend_from_slice(b",\"version\":\"trial-family-v1\"}");
    count::copied(family_key.len());
    count::scanned(family_key.len());
    require(family_key.len() == family_key_len(instrument)?, MARKET)?;
    let family = digest(&family_key);
    let is_family =
        |text: Option<&str>| text.is_some_and(|f| is_prefixed(f, FAMILY_PREFIX, &family));
    require(
        same(
            instrument.as_bytes(),
            rows.snapshot.instrument_id.as_bytes(),
        ) && is_family(batch.family_id()),
        MARKET,
    )?;
    for &i in members {
        let v = &payloads[i];
        require(
            is_family(v["familyId"].as_str())
                && same_text(v["snapshotId"].as_str(), Some(&rows.snapshot.snapshot_id))
                && same_text(v["datasetHash"].as_str(), Some(&rows.snapshot.dataset_hash)),
            MARKET,
        )?;
    }

    enter(Stage::Membership);
    let m = p.plan().candidates.len();
    let mut by_index: Vec<Option<usize>> = vec![None; m];
    let mut attempted = vec![false; m];
    for a in &rows.attempts {
        if let Some(c) = a.candidate_index.and_then(|c| usize::try_from(c).ok()) {
            if c < m {
                attempted[c] = true;
            }
        }
    }
    for &i in members {
        let index = payloads[i]["candidateIndex"].as_u64().ok_or_else(invalid)?;
        let c = usize::try_from(index)
            .ok()
            .filter(|&c| c < m && attempted[c])
            .ok_or_else(|| refuse("extra_batch_event"))?;
        by_index[c] = Some(i);
    }
    for a in &rows.attempts {
        let c = a.candidate_index.and_then(|c| usize::try_from(c).ok());
        require(
            c.is_some_and(|c| c < m && by_index[c].is_some()),
            "missing_member",
        )?;
    }

    enter(Stage::AttemptLinks);
    const LINK: &str = "attempt_event_link_mismatch";
    for a in &rows.attempts {
        let c = a
            .candidate_index
            .and_then(|c| usize::try_from(c).ok())
            .ok_or_else(invalid)?;
        let e = &events[by_index[c].ok_or_else(invalid)?];
        require(
            same_text(a.trial_event_id.as_deref(), Some(e.event_id())),
            LINK,
        )?;
    }
    let lineage = warmup.lineage().candidates();
    let derivations = warmup.derivations();
    let candle_count = usize::try_from(rows.dataset.candle_count).map_err(|_| refuse(LINK))?;
    let (split_bytes, split_nodes) = split::reserve(p.config(), rows.dataset.candle_count)?;
    let mut buffer = Vec::new();
    for c in 0..m {
        let v = &payloads[by_index[c].ok_or_else(invalid)?];
        let object = v.as_object().ok_or_else(|| refuse(LINK))?;
        count::scanned(object.len());
        require(
            object.len() == PAYLOAD_KEYS.len()
                && PAYLOAD_KEYS.iter().all(|k| object.contains_key(*k)),
            LINK,
        )?;
        let attempt = p.attempts().get(c).ok_or_else(|| refuse(LINK))?;
        let candidate = lineage.get(c).ok_or_else(|| refuse(LINK))?;
        let derivation = derivations.get(c).ok_or_else(|| refuse(LINK))?;
        require(
            rows.attempts.get(c).and_then(|a| a.candidate_index) == Some(c as i64)
                && candidate.index() == c as i64
                && v["candidateIndex"].as_u64() == Some(c as u64)
                && same_text(
                    v["version"].as_str(),
                    Some(EVENT_PREFIX.trim_end_matches(':')),
                )
                && v["effective"].as_bool() == Some(true)
                && v["benchmarkId"].is_null()
                && v["benchmarkParamsHash"].is_null()
                && v["reproductionOf"].is_null()
                && same_text(
                    v["hypothesisHash"].as_str(),
                    Some(candidate.hypothesis_hash()),
                )
                && same_text(v["strategyHash"].as_str(), Some(candidate.strategy_hash())),
            LINK,
        )?;
        let seeds = attempt.input().get("seeds").ok_or_else(|| refuse(LINK))?;
        for (field, document) in [
            ("seedsHash", seeds),
            ("engineFingerprintHash", attempt.engine()),
        ] {
            buffer.clear();
            write_canonical(document, &mut buffer)?;
            let hex = digest(&buffer);
            let stored = v[field].as_str().ok_or_else(|| refuse(LINK))?;
            require(same(stored.as_bytes(), &hex), LINK)?;
        }
        let identity = split::identity(p.config(), derivation, candle_count);
        // Every node of the identity is constructed once (the wrapper's two are
        // charged though it is written, not built), with its keys and strings.
        #[cfg(test)]
        {
            count::nodes(add(2, measure::value(&identity)?.1)?);
            count::copied(owned_text(&identity));
        }
        buffer.clear();
        buffer.extend_from_slice(b"{\"identity\":");
        count::copied(12);
        write_canonical(&identity, &mut buffer)?;
        let tail = buffer.len();
        buffer.extend_from_slice(b",\"version\":\"trial-split-v1\"}");
        count::copied(buffer.len() - tail);
        require(
            buffer.len() <= add(SPLIT_WRAPPER, split_bytes)?
                && measure::value(&identity)?.1 <= split_nodes,
            LINK,
        )?;
        let mut h = Hasher::new();
        h.split = true;
        h.update(&buffer);
        let hex = h.hex();
        require(
            v["splitHash"]
                .as_str()
                .is_some_and(|s| is_prefixed(s, SPLIT_PREFIX, &hex)),
            LINK,
        )?;
    }

    enter(Stage::Finish);
    let output = |text: &str| -> AppResult<String> {
        let digest = text.rsplit(':').next().ok_or_else(invalid)?;
        count::output(digest.len());
        Ok(digest.to_owned())
    };
    let batch_digest = output(batch.batch_id())?;
    let family_digest = output(batch.family_id().ok_or_else(invalid)?)?;
    let mut linked = Vec::with_capacity(m);
    for c in 0..m {
        let e = &events[by_index[c].ok_or_else(invalid)?];
        count::output(8);
        linked.push(OriginalTrialMember {
            candidate_index: c as i64,
            event_digest: output(e.event_id())?,
        });
    }
    Ok(Linked {
        batch_digest,
        family_digest,
        members: linked,
    })
}

// ------------------------------------------------------------ test probe

#[cfg(test)]
pub(crate) mod probe {
    use std::cell::{Cell, RefCell};

    use super::Stage;
    pub(crate) use super::TrialWork;

    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    pub(crate) struct Counts {
        pub(crate) hash: usize,
        pub(crate) split_hash: usize,
        pub(crate) copy: usize,
        pub(crate) analysis: usize,
        pub(crate) clones: usize,
        pub(crate) output: usize,
        pub(crate) prepared_bytes: usize,
        pub(crate) prepared_nodes: usize,
    }

    /// What the consumer actually handed the gate, for the guard to hold the
    /// measured counts against (not the plan, which a mutant may not change).
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(crate) struct Reserved {
        pub(crate) prepared_bytes: usize,
        pub(crate) prepared_nodes: usize,
        pub(crate) hash: usize,
        pub(crate) copy: usize,
        pub(crate) analysis: usize,
        pub(crate) clones: usize,
        pub(crate) output: usize,
    }

    /// Source mutants of §7: each one must make a control fail.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(crate) enum Mutant {
        OmitTrialParse,
        OmitHash,
        OmitCopy,
        OmitAnalysis,
        OmitClones,
        OmitOutput,
        FilterUnrelated,
        SkipChain,
        SkipBatchIdentity,
        SelectByAttemptLink,
        AcceptImportedOrigin,
        AcceptNonVariant,
        OutputBeforeReserve,
    }

    thread_local! {
        pub(super) static COUNTS: Cell<Counts> = const { Cell::new(Counts {
            hash: 0, split_hash: 0, copy: 0, analysis: 0, clones: 0, output: 0,
            prepared_bytes: 0, prepared_nodes: 0,
        }) };
        pub(super) static RESERVED: Cell<bool> = const { Cell::new(false) };
        pub(super) static EARLY: Cell<bool> = const { Cell::new(false) };
        pub(super) static STAGE: Cell<Stage> = const { Cell::new(Stage::Measure) };
        pub(super) static REASON: Cell<Option<&'static str>> = const { Cell::new(None) };
        pub(super) static PLANNED: Cell<Option<TrialWork>> = const { Cell::new(None) };
        pub(super) static EXTRA_PAYLOAD_COPIES: Cell<usize> = const { Cell::new(0) };
        pub(super) static MUTANT: Cell<Option<Mutant>> = const { Cell::new(None) };
        /// The admission batch, for the filtering mutant only.
        pub(super) static TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
        pub(super) static GATED: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
        pub(super) static RESERVED_EXTRA: Cell<Option<(usize, usize, usize, usize, usize)>> =
            const { Cell::new(None) };
        /// Wrapped split-identity bytes and nodes over all candidates, exactly
        /// as the producer builds them; uncounted test instrumentation.
        pub(super) static EXACT_SPLIT: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    }

    pub(super) fn record_exact_split(
        p: &super::PreparedOriginalLineage<'_>,
        warmup: &super::OriginalWarmupObservation,
    ) -> crate::error::AppResult<()> {
        let candles = usize::try_from(p.rows().dataset.candle_count).unwrap_or(0);
        let (mut bytes, mut nodes) = (0, 0);
        for d in warmup.derivations() {
            let identity = super::split::identity(p.config(), d, candles);
            let wrapped = serde_json::json!({"identity": identity, "version": "trial-split-v1"});
            let (b, n) = super::measure::value(&wrapped)?;
            bytes += b;
            nodes += n;
        }
        EXACT_SPLIT.with(|e| e.set(Some((bytes, nodes))));
        Ok(())
    }

    /// The plan with its reserved split part replaced by the exact one: the
    /// quantity the design fixture freezes.
    pub(crate) fn exact_work(planned: TrialWork, split: (usize, usize)) -> TrialWork {
        let w = TrialWork {
            identity_bytes: planned.identity_bytes - planned.split_bytes + split.0,
            identity_nodes: planned.identity_nodes - planned.split_nodes + split.1,
            hash: planned.hash - planned.split_bytes + split.0,
            split_bytes: split.0,
            split_nodes: split.1,
            ..planned
        };
        super::totals(w).unwrap()
    }

    /// What one run of the consumer did, as the guard test reads it.
    #[derive(Clone, Debug)]
    pub(crate) struct Report {
        pub(crate) observed: Option<serde_json::Value>,
        pub(crate) counts: Counts,
        pub(crate) planned: Option<TrialWork>,
        pub(crate) gate: Option<Reserved>,
        pub(crate) exact_split: Option<(usize, usize)>,
        pub(crate) reserved: bool,
        /// Any counted trial work before the reservation passed.
        pub(crate) early: bool,
        pub(crate) stage: &'static str,
        pub(crate) reason: Option<&'static str>,
        /// The composed totals handed to the whole reservation:
        /// scratch bytes, scratch nodes, hash, copy, analysis, clones, output.
        pub(crate) joint: Option<[usize; 7]>,
        /// The trial part handed to the joint preparation gate.
        pub(crate) trial_parse: Option<(usize, usize)>,
    }

    /// The guard (§7): counted work against what the consumer actually reserved.
    /// At most everywhere; exactly for hash (outside the reserved split part),
    /// prepared bytes and output once the consumer finishes.
    pub(crate) fn guard(r: &Report) -> Vec<String> {
        let mut failures = Vec::new();
        let c = r.counts;
        if r.early {
            failures.push("counted trial work before the reservation".to_owned());
        }
        let Some(g) = r.gate else {
            failures.push("no reservation recorded".to_owned());
            return failures;
        };
        let mut at_most = |name: &str, counted: usize, reserved: usize| {
            if counted > reserved {
                failures.push(format!("{name}: counted {counted} > reserved {reserved}"));
            }
        };
        at_most("preparedBytes", c.prepared_bytes, g.prepared_bytes);
        at_most("preparedNodes", c.prepared_nodes, g.prepared_nodes);
        at_most("hashBytes", c.hash + c.split_hash, g.hash);
        at_most("copyBytes", c.copy, g.copy);
        at_most("analysisUnits", c.analysis, g.analysis);
        at_most("cloneNodes", c.clones, g.clones);
        at_most("outputBytes", c.output, g.output);
        if r.observed.is_some() {
            let planned = r.planned.expect("a finished run has a plan");
            let split = r.exact_split.expect("a finished run has an exact split");
            let mut exactly = |name: &str, counted: usize, reserved: usize| {
                if counted != reserved {
                    failures.push(format!("{name}: counted {counted} != reserved {reserved}"));
                }
            };
            exactly(
                "hashBytes",
                c.hash,
                g.hash.saturating_sub(planned.split_bytes),
            );
            exactly("splitHashBytes", c.split_hash, split.0);
            exactly("preparedBytes", c.prepared_bytes, g.prepared_bytes);
            exactly("outputBytes", c.output, g.output);
        }
        failures
    }

    pub(super) fn reset(mutant: Option<Mutant>, extra_copies: usize, target: Option<String>) {
        COUNTS.with(|c| c.set(Counts::default()));
        RESERVED.with(|c| c.set(false));
        EARLY.with(|c| c.set(false));
        STAGE.with(|c| c.set(Stage::Measure));
        REASON.with(|c| c.set(None));
        PLANNED.with(|c| c.set(None));
        EXTRA_PAYLOAD_COPIES.with(|c| c.set(extra_copies));
        MUTANT.with(|c| c.set(mutant));
        TARGET.with(|c| *c.borrow_mut() = target);
        GATED.with(|c| c.set(None));
        RESERVED_EXTRA.with(|c| c.set(None));
        EXACT_SPLIT.with(|c| c.set(None));
        super::super::market::JOINT.with(|c| c.set(None));
    }

    pub(super) fn report(observed: Option<serde_json::Value>) -> Report {
        let r = Report {
            observed,
            counts: COUNTS.with(Cell::get),
            planned: PLANNED.with(Cell::get),
            gate: match (GATED.with(Cell::get), RESERVED_EXTRA.with(Cell::get)) {
                (Some(p), Some(x)) => Some(Reserved {
                    prepared_bytes: p.0,
                    prepared_nodes: p.1,
                    hash: x.0,
                    copy: x.1,
                    analysis: x.2,
                    clones: x.3,
                    output: x.4,
                }),
                _ => None,
            },
            exact_split: EXACT_SPLIT.with(Cell::get),
            reserved: RESERVED.with(Cell::get),
            early: EARLY.with(Cell::get),
            stage: STAGE.with(Cell::get).name(),
            reason: REASON.with(Cell::get),
            joint: super::super::market::JOINT.with(Cell::get),
            trial_parse: GATED.with(Cell::get),
        };
        reset(None, 0, None);
        r
    }
}

/// Test-only bridge: capture the actual workspace graph (rolled back) and the
/// actual registry, then run the one composed consumer with the probe reset.
#[cfg(test)]
pub(crate) fn probe_original_trial(
    conn: &mut rusqlite::Connection,
    ledger: &crate::research::trial_ledger::TrialLedger,
    campaign_id: &str,
    run_id: i64,
    mutant: Option<probe::Mutant>,
    extra_copies: usize,
) -> probe::Report {
    use crate::db::ownership::{self, HolderKind};
    use crate::research::confirmation_inputs::{source_rows::SourceLocator, ExpectedWorkspace};

    let owner = ownership::read(conn).unwrap().unwrap();
    let kind = match owner.holder_kind.as_str() {
        "desktop-embedded" => HolderKind::DesktopEmbedded,
        "service" => HolderKind::Service,
        other => panic!("holder kind {other}"),
    };
    let workspace = crate::db::runtime_ledger::workspace_id(conn).unwrap();
    let expected =
        ExpectedWorkspace::new(&workspace, owner.epoch, kind, &owner.holder_instance_id).unwrap();
    let locator = SourceLocator::new(campaign_id, run_id).unwrap();
    let tx = conn.transaction().unwrap();
    let rows = super::super::capture_source_rows_in(&tx, &expected, &locator)
        .unwrap_or_else(|e| panic!("workspace graph capture refused: {e}"));
    tx.rollback().unwrap();
    let capture = ledger
        .capture_original_trial_rows()
        .unwrap_or_else(|e| panic!("registry capture refused: {e}"));
    probe_original_trial_rows(&rows, &capture, mutant, extra_copies)
}

/// Test-only bridge over rows already captured (and possibly shaped by a
/// boundary recipe after capture) and an actual registry capture.
#[cfg(test)]
pub(super) fn probe_original_trial_rows(
    rows: &SourceRowsObservation,
    capture: &OriginalTrialRegistryRowsCapture,
    mutant: Option<probe::Mutant>,
    extra_copies: usize,
) -> probe::Report {
    probe::reset(
        mutant,
        extra_copies,
        Some(rows.roots.admission.batch_id.clone()),
    );
    let observed = observe_original_trial(rows, capture).map(|o| {
        serde_json::json!({
            "batchDigest": o.batch_digest(),
            "familyDigest": o.family_digest(),
            "members": o.members().iter().map(|m| serde_json::json!([m.candidate_index(), m.event_digest()])).collect::<Vec<_>>(),
            "snapshotId": o.market().snapshot_id(),
        })
    });
    let ok = observed.as_ref().ok().cloned();
    if let Err(e) = &observed {
        assert_eq!(e.to_string().contains(DIAGNOSTIC), true, "{e}");
    }
    probe::report(ok)
}

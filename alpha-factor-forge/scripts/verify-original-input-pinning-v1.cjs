#!/usr/bin/env node
// Independent Node built-ins verifier for original-input-pinning-v1.json (P13c-4b-3-design).
// Written separately from the Python author: it re-derives the source facts from the
// baseline text, re-implements the dataset-content-v2 preimage from the contract's
// description, re-measures every recipe, and runs wrong models that must each change a
// result. No product code runs.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const repo = path.resolve(__dirname, '../..');
const hex = (data) => crypto.createHash('sha256').update(data).digest('hex');
const lf = (buffer) => Buffer.from(buffer.toString('binary').replace(/\r\n/g, '\n'), 'binary');
const fail = (message) => { throw new Error(message); };
const same = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) fail(`${what}: ${JSON.stringify(a)} != ${JSON.stringify(b)}`); };
let caught = 0;
const differ = (a, b, what) => { if (JSON.stringify(a) === JSON.stringify(b)) fail(`wrong model not caught: ${what}`); caught += 1; };

const fixture = JSON.parse(fs.readFileSync(path.join(repo, 'alpha-factor-forge/fixtures/research/original-input-pinning-v1.json'), 'utf8'));
const atBaseline = (p) => lf(execFileSync('git', ['show', `${fixture.baseline}:${p}`], { cwd: repo, maxBuffer: 64 << 20 }));

// ---- frozen limits (contract §2), written out independently -------------------------------
const MiB = 1024 * 1024;
const F = 64 * MiB;
const J = 256 * MiB;
const CANDLE = 6 * 8;
const MAX_N = 1000000;
// Tpin as amended 2026-12-20, written again from the contract's words: the largest of the
// candles stage (decoded rows plus a stable sort's scratch of max(ceil(n/2), min(n, 8e6/48))
// candles), the occupied-support audit (88 bytes a bar) and the expected bar starts alone at
// their last doubling to 2^20, plus 64 KiB of small allocations.
const tpin = (n) => Math.max(CANDLE * n + CANDLE * Math.max(Math.ceil(n / 2), Math.min(n, Math.floor(8e6 / CANDLE))),
  88 * n, 8 * (2 ** 19 + 2 ** 20)) + 65536;
same(fixture.limits, {
  fileBytes: F, jointPinnedBytes: J, rawFiles: 1024, resultArtifacts: 4096, candlesMin: 1, candlesMax: MAX_N,
  candleBytes: CANDLE, expectedTimestampsMax: MAX_N, metadataTextBytesEach: 4096,
}, 'limits');
same(fixture.stageOrder, ['measure', 'gate', 'candles', 'occupied_support', 'files', 'finish'], 'stage order');
for (const [reason, stage] of Object.entries(fixture.refusalStages)) {
  if (!reason.startsWith('pin_') || !fixture.stageOrder.includes(stage) || stage === 'finish') fail(`refusal ${reason} -> ${stage}`);
}
same(Object.keys(fixture.refusalStages).length, 9, 'refusal count');
if (Object.values(fixture.refusalStages).includes('final_recheck') || fixture.staleReason !== 'pin_stale') fail('stale reason');

// ---- source facts: each value found again in the baseline text ----------------------------
const src = 'alpha-factor-forge/src-tauri/src/';
const facts = Object.fromEntries(fixture.sourceFacts.map((f) => [f.fact, f]));
const textOf = (rel) => atBaseline(src + rel).toString('utf8');
const lineWith = (rel, needle) => textOf(rel).split('\n').find((l) => l.includes(needle)) || fail(`${needle} not in ${rel}`);
if (!/MAX_EXPECTED_BARS: usize = 1_000_000;/.test(lineWith('discovery_core/market_foundation.rs', 'pub const MAX_EXPECTED_BARS'))) fail('MAX_EXPECTED_BARS');
if (Number(facts.maxExpectedBars.value.replace(/_/g, '')) !== MAX_N) fail('max bars fact');
if (!textOf('market/http.rs').includes('max_bytes: 64 * 1024 * 1024,')) fail('fetch cap');
if (facts.defaultFetchMaxBytes.value.split('*').reduce((a, b) => a * Number(b.trim()), 1) !== F) fail('F equals the largest fetch cap');
if (!lineWith('research/confirmation_inputs/source_rows/graph/rows.rs', 'FROM market_snapshot_sources').endsWith('LIMIT 1025"#;')) fail('sources limit');
if (!lineWith('research/confirmation_inputs/source_rows/graph/rows.rs', 'FROM research_attempts WHERE discovery_run_id').endsWith('LIMIT 4097"#;')) fail('attempts limit');
if (!textOf('research/confirmation_inputs/source_rows.rs').includes('const MAX_TEXT_BYTES: usize = 4096;')) fail('text bytes');
const identityRs = textOf('identity.rs');
const mapping = /DATASET_FIELD_MAPPING_VERSION: &str =\s*"([^"]+)"/.exec(identityRs)[1];
const version = /DATASET_HASH_VERSION: &str = "([^"]+)"/.exec(identityRs)[1];
same([mapping, version], [facts.fieldMappingVersion.value, facts.datasetHashVersion.value], 'identity versions');
if (!identityRs.includes('hasher.update([0]);')) fail('NUL separator not in source');
const mediaBlock = textOf('market/provenance.rs');
const declared = /RAW_MEDIA_TYPES: \[\(&str, &str\); (\d+)\] = \[([^\]]*)\]/.exec(mediaBlock) || fail('raw media table');
const listed = [...declared[2].matchAll(/\("([^"]+)", "([^"]+)"\)/g)].map((m) => [m[1], m[2]]);
same([Number(declared[1]), listed], [4, [['application/json', 'json'], ['text/csv', 'csv'], ['application/zip', 'zip'], ['text/plain', 'txt']]], 'raw media types');
const researchMod = textOf('research/mod.rs');
const kinds = [/CANDIDATE_RESULT_VERSION: &str = "([^"]+)"/, /CANDIDATE_RESULT_VERSION_V2: &str = "([^"]+)"/].map((r) => r.exec(researchMod)[1]);
same(kinds, ['candidate-result-v1', 'candidate-result-v2'], 'result kinds');
if (!textOf('research/artifacts.rs').includes('const FILE_EXTENSION: &str = "json";')) fail('result extension');
if (!textOf('research/confirmation_inputs/source_rows/graph/original_lineage/market/verify.rs').includes('(1..=1_000_000).contains(&count)')) fail('coverage range');
for (const pin of fixture.sourcePins) same(hex(atBaseline(pin.path)), pin.lfSha256, `pin ${pin.path}`);
same(hex(lf(fs.readFileSync(path.join(repo, fixture.identityFixture.path)))), fixture.identityFixture.lfSha256, 'identity fixture pin');

// ---- dataset-content-v2, re-implemented ----------------------------------------------------
function datasetHash(meta, candles, model = {}) {
  const parts = [];
  const u32 = (n) => { const b = Buffer.alloc(model.u64Count ? 8 : 4); model.u64Count ? b.writeBigUInt64BE(BigInt(n)) : b.writeUInt32BE(n); return b; };
  const u32len = (n) => { const b = Buffer.alloc(4); model.little ? b.writeUInt32LE(n) : b.writeUInt32BE(n); return b; };
  const i64 = (n) => { const b = Buffer.alloc(8); model.little ? b.writeBigInt64LE(BigInt(n)) : b.writeBigInt64BE(BigInt(n)); return b; };
  const f64 = (x) => { const b = Buffer.alloc(8); const v = model.keepNegativeZero ? x : (x === 0 ? 0 : x); model.little ? b.writeDoubleLE(v) : b.writeDoubleBE(v); return b; };
  const text = (s) => { const b = Buffer.from(s, 'utf8'); parts.push(u32len(b.length), b); };
  let rows = candles.map((c) => ({ ...c }));
  if (!model.unsorted) rows.sort((a, b) => a.timestamp - b.timestamp);
  text(mapping);
  text(meta.exchange); text(meta.symbol); text(meta.interval);
  const ts = rows.map((r) => r.timestamp);
  parts.push(i64(Math.min(...ts)), i64(Math.max(...ts)), u32(rows.length));
  for (const r of rows) parts.push(i64(r.timestamp), ...['open', 'high', 'low', 'close', 'volume'].map((k) => f64(r[k])));
  const encoded = Buffer.concat(parts);
  const hashed = Buffer.concat([Buffer.from(version), model.noNul ? Buffer.alloc(0) : Buffer.from([0]), encoded]);
  return { encodedBytes: encoded.length, hashedBytes: hashed.length, hash: `${version}:${hex(hashed)}`, timestamps: ts.slice().sort((a, b) => a - b) };
}
const identity = JSON.parse(fs.readFileSync(path.join(repo, fixture.identityFixture.path), 'utf8').replace(/^﻿/, ''));
const ds = identity.dataset;
const good = datasetHash(ds.meta, ds.candles);
same(good.hash, ds.expectedHash, 'dataset hash equals the committed TypeScript fixture');
const s0 = ['exchange', 'symbol', 'interval'].reduce((t, k) => t + Buffer.byteLength(ds.meta[k]), 0);
same(good.encodedBytes, 109 + s0 + CANDLE * ds.candles.length, 'encoded formula');
same(good.hashedBytes, 19 + good.encodedBytes, 'hashed formula');
same({ candles: ds.candles.length, metadataTextBytes: s0, ...good, equalsCommittedExpectedHash: true },
  fixture.datasetPreimage.identityFixtureCase, 'identity fixture case');
for (const model of [{ noNul: true }, { little: true }, { u64Count: true }, { unsorted: true }]) {
  differ(datasetHash(ds.meta, ds.candles, model).hash, ds.expectedHash, `preimage ${JSON.stringify(model)}`);
}
const negZero = [{ ...ds.candles[0], volume: -0 }, ds.candles[1]];
const posZero = [{ ...ds.candles[0], volume: 0 }, ds.candles[1]];
same({ negativeZeroVolumeHash: datasetHash(ds.meta, negZero).hash, positiveZeroVolumeHash: datasetHash(ds.meta, posZero).hash },
  fixture.datasetPreimage.negativeZeroNormalized, 'negative zero normalized');
differ(datasetHash(ds.meta, negZero, { keepNegativeZero: true }).hash, datasetHash(ds.meta, posZero).hash, 'negative zero kept');

// ---- path policy, re-implemented by components -------------------------------------------
const RAW = Object.fromEntries(listed);
function pathAccepted(kind, digest, p, media) {
  if (digest.length !== 64 || [...digest].some((ch) => !'0123456789abcdef'.includes(ch))) return false;
  const ext = kind === 'raw' ? RAW[media] : (kinds.includes(media) ? 'json' : undefined);
  if (!ext) return false;
  const pieces = p.split('/');
  return pieces.length === 2 && pieces[0] === digest.slice(0, 2) && pieces[1] === `${digest}.${ext}`;
}
for (const c of fixture.pathPolicy) same(pathAccepted(c.kind, c.sha256, c.path, c.mediaOrKind), c.accepted, `path ${c.case}`);
if (!fixture.pathPolicy.some((c) => !c.accepted && c.path.includes('..')) || !fixture.pathPolicy.some((c) => !c.accepted && c.path.includes('\\'))) fail('path negatives');
// Wrong model: trusting the row's path as long as it stays inside the store accepts a mismatched prefix.
const stays = (p) => !p.startsWith('/') && !p.split(/[\\/]/).includes('..');
differ(fixture.pathPolicy.map((c) => stays(c.path)), fixture.pathPolicy.map((c) => c.accepted), 'inside-the-store path check only');

// ---- budget ----------------------------------------------------------------------------
function measure(files, n, s, model = {}) {
  const seen = new Map();
  let refusal;
  for (const f of files) {
    const key = model.perRow ? `${f.path}#${seen.size}` : f.path;
    if (seen.has(key) && seen.get(key) !== f.byteLen) refusal = 'pin_row_shape_invalid';
    seen.set(key, f.byteLen);
  }
  if (refusal) return { refusal };
  const fileBytes = [...seen.values()].reduce((a, b) => a + b, 0);
  const candleBytes = model.noCandles ? 0 : CANDLE * n;
  const pinned = fileBytes + candleBytes;
  const encoded = 109 + s + CANDLE * n;
  const out = {
    distinctFiles: seen.size, fileBytes, candleBytes: CANDLE * n, pinnedBytes: fileBytes + CANDLE * n,
    hashBytes: fileBytes + 19 + encoded, reservedTransientBytes: tpin(n),
  };
  out.reservedPeakBytes = out.pinnedBytes + out.reservedTransientBytes;
  const overFile = !model.noFileCap && [...seen.values()].some((l) => l > F);
  const overJoint = model.strict ? pinned >= J : pinned > J;
  if (overFile || overJoint) out.refusal = 'pin_budget_exceeded';
  return out;
}
const verdict = (m) => m.refusal || 'pinned';
for (const r of fixture.recipes) {
  const m = measure(r.files, r.candles, r.metadataTextBytes);
  same(m, r.measured, `recipe ${r.recipe}`);
  same(verdict(m), r.expected, `recipe verdict ${r.recipe}`);
  for (const f of r.files) if (!/^[0-9a-f]{2}\/[0-9a-f]{64}\.json$/.test(f.path) || f.path.slice(0, 2) !== f.path.slice(3, 5)) fail(`recipe path ${f.path}`);
}
const recipe = Object.fromEntries(fixture.recipes.map((r) => [r.recipe, r]));
for (const [exact, over] of [['file exact', 'file one over'], ['joint exact (n=1)', 'joint one over (n=1)'], ['joint exact (n=1000000)', 'joint one over (n=1000000)']]) {
  const a = recipe[exact].measured; const b = recipe[over].measured;
  if (verdict(a) !== 'pinned' || verdict(b) !== 'pin_budget_exceeded' || b.fileBytes - a.fileBytes !== 1) fail(`exact/+1 pair ${exact}`);
}
same(recipe['joint exact (n=1)'].measured.pinnedBytes, J, 'joint exact hits J');
same(recipe['joint exact (n=1000000)'].measured.pinnedBytes, J, 'joint exact hits J at max candles');
for (const r of Object.values(recipe)) if (r.files.some((f) => f.byteLen > F) && r.recipe !== 'file one over') fail(`a joint recipe exceeds F: ${r.recipe}`);
// Wrong models, each must change some recipe's verdict or number.
const results = (model) => fixture.recipes.map((r) => { const m = measure(r.files, r.candles, r.metadataTextBytes, model); return [verdict(m), m.pinnedBytes]; });
const right = results({});
for (const model of [{ perRow: true }, { noCandles: true }, { noFileCap: true }, { strict: true }]) differ(results(model), right, `budget ${JSON.stringify(model)}`);

// ---- candle read: count rows by dataset, not by range ------------------------------------
// A dataset row claims n candles over [start, end]; the table holds one extra row outside it.
const dataset = { id: 7, start: 1000, end: 3000, n: 3 };
const table = [1000, 2000, 3000, 4000].map((t) => ({ dataset_id: 7, timestamp: t }));
const byDataset = table.filter((r) => r.dataset_id === dataset.id).slice(0, dataset.n + 1);
const byRange = table.filter((r) => r.dataset_id === dataset.id && r.timestamp >= dataset.start && r.timestamp <= dataset.end);
if (byDataset.length === dataset.n) fail('LIMIT n+1 by dataset must see the extra row');
differ(byRange.length === dataset.n, byDataset.length === dataset.n, 'range-filtered candle read');

// ---- capacity and measurements -----------------------------------------------------------
same(fixture.capacity, {
  maxCandlesPinnedBytes: CANDLE * MAX_N,
  fullFilesBesideMaxCandles: Math.floor((J - CANDLE * MAX_N) / F),
  fullFilesAlone: J / F,
  roomBesideMaxCandles: J - CANDLE * MAX_N,
  worstReservedTransient: tpin(MAX_N),
}, 'capacity');
const obs = fixture.measuredResultArtifacts.observations;
const slope = (obs[2].byteLen - obs[1].byteLen) / (obs[2].trades - obs[1].trades);
same(fixture.measuredResultArtifacts.bytesPerTradeSlope, Math.round(slope * 10) / 10, 'slope');
same(fixture.measuredResultArtifacts.bytesPerCandleDense, Math.round(obs[2].byteLen / obs[2].candles * 10) / 10, 'per candle');
same(fixture.measuredResultArtifacts.tradesFittingF, Math.floor((F - obs[1].byteLen) / slope) + obs[1].trades, 'trades fitting F');
for (let i = 1; i < obs.length; i++) if (!(obs[i].byteLen > obs[i - 1].byteLen && obs[i].trades > obs[i - 1].trades)) fail('measurements grow');

console.log(`original-input-pinning-v1 verified: ${fixture.recipes.length} recipes, ${fixture.pathPolicy.length} path cases, ${fixture.sourceFacts.length} source facts, ${caught} wrong models caught`);

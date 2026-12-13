#!/usr/bin/env node
// Independent Node built-ins verifier for original-trial-consumer-v1.json (design-2b).
// Separately written from the Python author: it re-measures every quantity from the
// frozen coupled corpus v2 and trial projections, never trusting the fixture's numbers,
// and runs negative controls that must each change a result. No product code runs.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const repo = path.resolve(__dirname, '../..');
const folder = path.join(repo, 'alpha-factor-forge/fixtures/research');
const load = (name) => JSON.parse(fs.readFileSync(path.join(folder, name), 'utf8').replace(/^﻿/, ''));
const hex = (data) => crypto.createHash('sha256').update(data).digest('hex');
const lfHex = (buffer) => hex(Buffer.from(buffer.toString('binary').replace(/\r\n/g, '\n'), 'binary'));
const bytes = (s) => Buffer.byteLength(s, 'utf8');
const fail = (message) => { throw new Error(message); };
const same = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) fail(`${what}: ${JSON.stringify(a)} != ${JSON.stringify(b)}`); };

// Canonical compact JSON: object keys sorted by UTF-16 code unit, which equals byte
// order for the ASCII keys of these documents; checked below.
function canon(v) {
  if (v === null || typeof v !== 'object') return JSON.stringify(v);
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  const keys = Object.keys(v);
  keys.forEach((k) => { if (!/^[\x20-\x7e]*$/.test(k)) fail('non-ASCII key'); });
  return '{' + keys.sort().map((k) => JSON.stringify(k) + ':' + canon(v[k])).join(',') + '}';
}
function count(v) {
  if (v === null || typeof v !== 'object') return 1;
  const children = Array.isArray(v) ? v : Object.values(v);
  return children.reduce((s, c) => s + count(c), 1);
}
const log2ceil = (n) => (n <= 1 ? 0 : Math.ceil(Math.log2(n)));

const fixture = load('original-trial-consumer-v1.json');
const corpus = load('original-coupled-trial-corpus-v2.json');
const projections = load('original-trial-projections-v1.json');
const WIDE = { 'example-local-registry-id': '1'.repeat(32), 'example-source-registry-id': '2'.repeat(32), 'example-other-registry-id': '3'.repeat(32) };
const LIMITS = { preparedBytes: 33554432, preparedNodes: 262144, hashBytes: 33554432, copyBytes: 67108864, analysisUnits: 268435456, cloneNodes: 262144, outputBytes: 4194304 };
const TRIAL = { copyText: 4, analysisText: 16, node: 64, row: 256 };
const MARKET = { copyText: 32, analysisText: 128, node: 4096, row: 8192 };

// Split reservation (option 1, 2026-12-13): the widest identity the producer can build
// for the declaration. An undecided number is stood in for by an 18-letter string,
// which serializes to the same 20 bytes as the widest i64/u64 and is one node.
const UNDECIDED = 'n'.repeat(18);
function splitBound(identity) {
  const span = () => ({ count: UNDECIDED, from: UNDECIDED, to: UNDECIDED });
  const declared = identity.walkForward && identity.walkForward.declaration;
  const folds = [];
  for (let i = 0; declared && i < declared.foldCount; i++) folds.push({ embargo: span(), index: UNDECIDED, train: span(), validation: span() });
  return {
    contracts: identity.contracts, holdingAllowanceBars: identity.holdingAllowanceBars, totalBars: identity.totalBars,
    embargo: { embargoBars: UNDECIDED, holdingAllowanceBars: UNDECIDED, maxSignalLookbackBars: UNDECIDED },
    split: { embargoBars: UNDECIDED, test: span(), totalBars: UNDECIDED, train: span(), trainValidationEmbargo: span(), usableBars: UNDECIDED, validation: span(), validationTestEmbargo: span() },
    walkForward: declared ? {
      declaration: declared,
      report: {
        availableTrainBars: UNDECIDED, contractVersion: 'research-walk-forward-v1', folds, outerTrain: span(),
        plan: { embargoBars: UNDECIDED, foldCount: declared.foldCount, foldValidationBars: declared.foldValidationBars, minimumTrainBars: declared.minimumTrainBars, totalBars: identity.totalBars },
        reasons: ['insufficient_outer_history', 'insufficient_train_history'], requiredTrainBars: UNDECIDED, status: 'NOT_ELIGIBLE',
      },
    } : null,
  };
}

function widen(registry, ids = WIDE) {
  const r = JSON.parse(JSON.stringify(registry));
  for (const table of ['events', 'batches']) for (const row of r[table]) row.origin_registry_id = ids[row.origin_registry_id];
  r.localRegistryId = ids[r.localRegistryId || 'example-local-registry-id'];
  return r;
}

function measure(registry, target, k = TRIAL, options = {}) {
  const rid = registry.localRegistryId;
  let text = bytes(rid); let parsed = 0; let docNodes = 0; let compactBytes = 0;
  let hash = bytes('trial-ledger-v1:genesis:') + bytes(rid);
  const events = options.filterToBatch ? registry.events.filter((e) => e.batch_id === options.filterToBatch) : registry.events;
  const batches = options.filterToBatch ? registry.batches.filter((b) => b.batch_id === options.filterToBatch) : registry.batches;
  for (const e of events) {
    for (const c of ['event_id', 'chain', 'payload_json', 'family_id', 'kind', 'idempotency_key', 'batch_id', 'origin_registry_id']) if (e[c] !== null) text += bytes(e[c]);
    const value = JSON.parse(e.payload_json);
    if (canon(value) !== e.payload_json) fail('stored payload is not canonical');
    parsed += bytes(e.payload_json); docNodes += options.dropContainers ? count(value) - 1 : count(value); compactBytes += bytes(canon(value));
    hash += bytes(e.payload_json) + (options.skipChain ? 0 : 64 + bytes(e.event_id));
  }
  let ident = 0; let identNodes = 0; let sort = 0;
  for (const b of batches) {
    for (const c of ['batch_id', 'family_id', 'members_json', 'origin_registry_id']) if (b[c] !== null) text += bytes(b[c]);
    const members = JSON.parse(b.members_json);
    parsed += bytes(b.members_json); docNodes += count(members); compactBytes += bytes(canon(members));
    const doc = canon({ familyId: b.family_id, members, version: 'trial-batch-v1' });
    if ('trial-batch-v1:' + hex(doc) !== b.batch_id && !options.allowBadBatch) fail('batch identity does not recompute');
    ident += bytes(doc); identNodes += 3 + count(members);
    sort += 2 * log2ceil(members.length + 1) * members.reduce((s, [key, id]) => s + bytes(key) + bytes(id), 0);
  }
  ident += bytes(canon({ instrumentId: target.instrumentId, version: 'trial-family-v1' })); identNodes += 3;
  for (const c of target.candidates) {
    const exact = JSON.parse(c.identityJson);
    const split = options.reserveSplit ? splitBound(exact) : exact;
    if (options.reserveSplit && (bytes(canon(split)) < bytes(canon(exact)) || count(split) < count(exact))) fail('split bound below the built identity');
    ident += bytes(canon(JSON.parse(c.seedsJson))) + bytes(target.engine) + bytes(canon({ identity: split, version: 'trial-split-v1' }));
    identNodes += 2 + count(split);
  }
  hash += ident;
  const m = target.candidates.length; const rows = events.length + batches.length;
  const output = 128 + 72 * m; const texts = text + compactBytes + ident; const fixed = k.row * (rows + m + 4);
  return {
    registryEvents: events.length, registryBatches: batches.length, targetCandidates: m,
    retainedTextBytes: text, documentCompactBytes: compactBytes, documentNodes: docNodes,
    identityCompactBytes: ident, identityNodes: identNodes, sortUnits: sort,
    preparedBytes: parsed, preparedNodes: docNodes, expansionBytes: 0, expansionNodes: 0,
    hashBytes: hash,
    copyBytes: k.copyText * texts + k.node * (docNodes + identNodes) + fixed + output,
    analysisUnits: k.analysisText * texts + k.node * (docNodes + identNodes) + fixed + sort,
    cloneNodes: docNodes + 2 * identNodes,
    outputBytes: output,
  };
}

function targetOf(c) {
  const projection = projections.cases.find((p) => p.id === c.projectionCase) || fail('projection');
  const engine = canon(JSON.parse(projection.engineFingerprintJson));
  same(hex(engine), JSON.parse(c.registry.events[0].payload_json).engineFingerprintHash, 'engine hash');
  for (const x of c.candidates) {
    same('trial-split-v1:' + hex(canon({ identity: JSON.parse(x.identityJson), version: 'trial-split-v1' })), x.splitHash, 'split hash');
    same(hex(canon(JSON.parse(x.seedsJson))), x.seedsHash, 'seeds hash');
  }
  return { instrumentId: c.market.instrumentId, engine, candidates: c.candidates.map((x) => ({ identityJson: x.identityJson, seedsJson: x.seedsJson })) };
}

function padBatch(template, n, requestBytes, family, ws) {
  const request = 'r'.repeat(requestBytes); const events = []; const members = [];
  for (let i = 0; i < n; i++) {
    const p = { ...template, requestId: request, candidateIndex: i, idempotencyKey: `${ws}:request:${request}:candidate:${i}` };
    const t = canon(p); const id = 'trial-event-v1:' + hex(t);
    events.push({ event_id: id, chain: '0'.repeat(64), payload_json: t, family_id: family, kind: 'variant', idempotency_key: p.idempotencyKey, batch_id: null, origin_registry_id: '1'.repeat(32) });
    members.push([p.idempotencyKey, id]);
  }
  members.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] < b[1] ? -1 : 1));
  const batchId = 'trial-batch-v1:' + hex(canon({ familyId: family, members, version: 'trial-batch-v1' }));
  events.forEach((e) => { e.batch_id = batchId; });
  return { events, batch: { batch_id: batchId, family_id: family, members_json: canon(members), origin_registry_id: '1'.repeat(32) } };
}
const diff = (a, b) => Object.fromEntries(Object.keys(b).map((key) => [key, a[key] - b[key]]));
function withPad(registry, template, n, requestBytes, family, ws) {
  const r = JSON.parse(JSON.stringify(registry)); const pad = padBatch(template, n, requestBytes, family, ws);
  r.events.push(...pad.events); r.batches.push(pad.batch); return r;
}

let checks = 0;
const check = (cond, what) => { if (!cond) fail(what); checks++; };

// Pins.
same(fixture.version, 'original-trial-consumer-v1', 'version');
for (const p of fixture.sourceFixtures) same(lfHex(fs.readFileSync(path.join(folder, p.path))), p.lfSha256, `fixture pin ${p.path}`);
for (const p of fixture.sourcePins) same(lfHex(execFileSync('git', ['show', `${fixture.baseline}:${p.path}`], { cwd: repo })), p.lfSha256, `source pin ${p.path}`);
same(fixture.limits, LIMITS, 'limits');
same(fixture.coefficients, { trial: TRIAL, marketComparisonOnly: MARKET }, 'coefficients');
same(fixture.registryIdInstantiation.ids, WIDE, 'registry IDs');
same(fixture.diagnostic, 'original_trial_invalid', 'diagnostic');
// Guard test: every reserved quantity is guarded, at most where the model has slack, exactly where it has none.
const guard = fixture.guardTest;
same([...guard.atMost, ...guard.exactly].sort(), ['analysisUnits', 'cloneNodes', 'copyBytes', 'hashBytes outside the split part', 'outputBytes', 'preparedBytes'], 'guarded quantities');
check(/option 1/.test(guard.splitReservation) && /reservedTrialWork/.test(guard.splitReservation) && /at most/.test(guard.splitExactly), 'split reservation rule');
same(Object.keys(guard.counters).sort(), ['analysisUnits', 'cloneNodes', 'copyBytes', 'hashBytes', 'outputBytes'], 'guard counters');
check(guard.over.length === 4 && /must fail/.test(guard.mutationControl) && /passes the reservation/.test(guard.mutationControl)
  && /up or down/.test(guard.snapshot) && /cargo test --locked/.test(guard.runsIn), 'guard scope');
checks += 6;

// Stage order: reserve strictly before any verifier, refusal stages in corpus link order.
const stages = fixture.stageOrder;
check(stages.indexOf('reserve') < stages.indexOf('warmup_market_verify') && stages.indexOf('joint_gate') < stages.indexOf('reserve') && stages[0] === 'measure' && stages[stages.length - 1] === 'finish', 'stage order');
const ordered = corpus.linkCheckOrder.map((reason) => stages.indexOf(fixture.refusalStages[reason]));
check(ordered.every((s, i) => s > stages.indexOf('reserve') && (i === 0 || s >= ordered[i - 1])), 'refusal stages follow the corpus link order after the reservation');

// Positives.
const targets = {};
same(fixture.cases.map((c) => c.id), corpus.cases.map((c) => c.id), 'positive ids');
for (const c of corpus.cases) {
  const target = targetOf(c); targets[c.id] = target; const r = widen(c.registry);
  const f = fixture.cases.find((x) => x.id === c.id);
  same(measure(r, target), f.trialWork, `${c.id} trial work`);
  same(measure(r, target, MARKET), f.marketCoefficientComparison, `${c.id} market comparison`);
  same(measure(r, target, TRIAL, { reserveSplit: true }), f.reservedTrialWork, `${c.id} reserved trial work`);
  for (const key of Object.keys(LIMITS)) check(f.trialWork[key] <= f.reservedTrialWork[key] && f.reservedTrialWork[key] <= LIMITS[key], `${c.id} ${key} fits`);
}

// Coherent refusals: measured whole, refused only after the reservation.
same(fixture.coherentRefusals.map((c) => c.id), corpus.coherentRefusals.map((c) => c.id), 'refusal ids');
for (const c of corpus.coherentRefusals) {
  const f = fixture.coherentRefusals.find((x) => x.id === c.id);
  same([f.targetFrom, f.expectedReason, f.refusesAtStage, f.afterReservation], [c.baseCase, c.expected, fixture.refusalStages[c.expected], true], `${c.id} refusal`);
  same(measure(widen(c.registry), targets[c.baseCase]), f.trialWork, `${c.id} trial work`);
  same(measure(widen(c.registry), targets[c.baseCase], TRIAL, { reserveSplit: true }), f.reservedTrialWork, `${c.id} reserved trial work`);
}
same(fixture.startRefusals.map((s) => s.id), corpus.startRefusals.map((s) => s.id), 'start refusals');

// Levers: exactly linear in requestId bytes for k = 1..4.
const first = corpus.cases[0]; const firstTarget = targets[first.id]; const firstReg = widen(first.registry);
const template = JSON.parse(first.registry.events[0].payload_json);
const base = measure(firstReg, firstTarget);
for (const lever of fixture.boundaryLevers.levers) {
  for (const n of [0, 1, 7, 300, 4043]) {
    const got = diff(measure(withPad(firstReg, template, lever.events, n, first.market.familyId, first.workspace.workspaceId), firstTarget), base);
    const want = Object.fromEntries(Object.keys(got).map((key) => [key, lever.deltaAtRequestBytesZero[key] + n * lever.deltaPerRequestByte[key]]));
    same(got, want, `lever k=${lever.events} n=${n}`);
  }
}
same(fixture.boundaryLevers.levers.map((l) => l.events), [1, 2, 3, 4], 'lever sizes');

// Boundary plan: only copy and analysis are reachable by trial levers before the copy ceiling.
const longest = 4096 - bytes(`${first.workspace.workspaceId}:request::candidate:0`);
same(fixture.boundaryPlan.longestRequestBytes, longest, 'longest requestId');
const one = fixture.boundaryLevers.levers[0];
for (const q of fixture.boundaryPlan.quantities) {
  const at = (n, key) => one.deltaAtRequestBytesZero[key] + n * one.deltaPerRequestByte[key];
  const first_ = q.quantity === 'copyBytes' || [0, longest].some((n) => at(n, q.quantity) / LIMITS[q.quantity] > at(n, 'copyBytes') / LIMITS.copyBytes);
  same(q.trialLeverReachesFirst, first_, `plan ${q.quantity}`);
}
// Records stay under R=10000 at the copy boundary with the longest requestId: event, batch, receipt.
const perBatchCopy = one.deltaAtRequestBytesZero.copyBytes + longest * one.deltaPerRequestByte.copyBytes;
check(3 * Math.ceil(LIMITS.copyBytes / perBatchCopy) + 20 <= 10000, 'copy boundary fits the capture record limit');

// Capacity.
for (const [name, k] of [['trialCoefficients', TRIAL], ['marketCoefficients', MARKET]]) {
  const b = measure(firstReg, firstTarget, k, { reserveSplit: true });
  const requestBytes = bytes(JSON.parse(firstReg.events[0].payload_json).requestId);
  const after = measure(withPad(firstReg, template, 4, requestBytes, first.market.familyId, first.workspace.workspaceId), firstTarget, k, { reserveSplit: true });
  const step = Object.fromEntries(['preparedBytes', 'preparedNodes', 'hashBytes', 'copyBytes', 'analysisUnits', 'cloneNodes'].map((key) => [key, after[key] - b[key]]));
  const batches = Object.fromEntries(Object.keys(step).map((key) => [key, Math.floor((LIMITS[key] - b[key]) / step[key])]));
  const binding = Object.keys(batches).reduce((x, y) => (batches[y] < batches[x] ? y : x));
  same(fixture.capacity[name], { perBatchOfFour: step, batchesBeforeEachCeiling: batches, binding, registryEventsAtBinding: b.registryEvents + 4 * batches[binding] }, `capacity ${name}`);
}

// Negative controls: each wrong model must disagree with the frozen work.
const positive = fixture.cases[0].trialWork;
const unrelated = corpus.cases.find((c) => c.id === 'crypto-v3-with-unrelated-history');
const unrelatedWork = fixture.cases.find((c) => c.id === unrelated.id).trialWork;
const targetBatch = unrelated.workspace.admission.batch_id;
const controls = [
  ['filter unrelated history to the target batch', () => measure(widen(unrelated.registry), targets[unrelated.id], TRIAL, { filterToBatch: targetBatch }), unrelatedWork],
  ['skip chain hashing', () => measure(firstReg, firstTarget, TRIAL, { skipChain: true }), positive],
  ['count nodes without containers', () => measure(firstReg, firstTarget, TRIAL, { dropContainers: true }), positive],
  ['example-width registry IDs', () => measure(widen(first.registry, Object.fromEntries(Object.keys(WIDE).map((k) => [k, k]))), firstTarget), positive],
  ['drop the target split identities', () => measure(firstReg, { ...firstTarget, candidates: firstTarget.candidates.map((c) => ({ ...c, identityJson: '{}' })) }), positive],
  ['drop the engine canonicalization', () => measure(firstReg, { ...firstTarget, engine: '' }), positive],
  ['market coefficients', () => measure(firstReg, firstTarget, MARKET), positive],
  ['reserve the exact split before the embargo is derived', () => measure(firstReg, firstTarget), fixture.cases[0].reservedTrialWork],
  ['one fewer target candidate', () => measure(firstReg, { ...firstTarget, candidates: firstTarget.candidates.slice(1) }), positive],
];
for (const [name, run, frozen] of controls) {
  let wrong;
  try { wrong = run(); } catch (error) { wrong = null; }
  if (wrong !== null && JSON.stringify(wrong) === JSON.stringify(frozen)) fail(`control "${name}" was not detected`);
  checks++;
}
// A tampered stored payload no longer recomputes its batch, or is not canonical.
const tampered = JSON.parse(JSON.stringify(firstReg));
tampered.batches[0].members_json = tampered.batches[0].members_json.replace('candidate:0', 'candidate:9');
let refused = false; try { measure(tampered, firstTarget); } catch (error) { refused = true; }
check(refused, 'tampered members are refused');

console.log(`PASS original-trial-consumer-v1: ${fixture.cases.length} positives, ${fixture.coherentRefusals.length} refusals, ${fixture.boundaryLevers.levers.length} levers, ${controls.length + 1} controls, ${checks} checks`);

"""Independent stdlib author for the coupled original market+trial corpus v2 (design-2a).

v2 supersedes v1, whose market cases (4 and 2 bars) are refused by the original
campaign start's walk-forward preflight before any write. v2 adds a synthetic
market extension (one longer dataset and snapshot per instrument, appended after
the frozen market setup) so every candidate has an ELIGIBLE walk-forward plan.

Only frozen fixture literals and pure original-format framing are modeled. This
never imports or runs product code, opens a registry or workspace, constructs a
VerifiedDataset, or produces an admission, receipt, count or source capability.
Dynamic originals (workspace ID, registry IDs, chain values, timestamps) appear
only as labelled example instantiations. Published v1 and v2 are immutable.
"""
from pathlib import Path
import copy
import datetime
import hashlib
import json
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FOLDER = ROOT / 'alpha-factor-forge/fixtures/research'
BASELINE = 'f6ce91394598c3bd17a76910cc7c0c92ec6710b7'
MAX = 9_007_199_254_740_991
INTERVAL_MS = {'1h': 3_600_000, '1d': 86_400_000}
EXAMPLE = {
    'workspaceId': '0123456789abcdef0123456789abcdef',
    'localRegistryId': 'example-local-registry-id',
    'sourceRegistryId': 'example-source-registry-id',
    'otherRegistryId': 'example-other-registry-id',
    'runId': 1,
}
PACKAGES = ['original-coupled-trial-corpus-v1.json', 'original-market-source-projections-v1.json',
            'original-market-registry-projections-v1.json',
            'original-trial-projections-v1.json', 'original-trial-registry-capture-v1.json',
            'original-market-consumer-v2.json', 'original-warmup-consumer-v1.json',
            'source-row-graph-v1.json', 'original-lineage-preparation-v1.json']
SOURCE = 'alpha-factor-forge/src-tauri/'
SOURCE_FILES = [SOURCE + 'src/' + p for p in [
    'discovery_runner/mod.rs', 'discovery_runner/execution.rs', 'research/trial_ledger.rs',
    'research/trial_ledger_workspace.rs', 'research/trial_ledger_transfer.rs', 'research/history.rs',
    'research/campaign_admission.rs', 'db/discovery.rs', 'db/runtime_ledger.rs',
    'research/confirmation_inputs/source_rows.rs', 'research/confirmation_inputs/source_rows/graph/rows.rs',
    'research/trial_ledger_capture.rs', 'identity.rs', 'market/snapshot.rs',
    'discovery_core/market_foundation.rs', 'discovery_core/walk_forward.rs', 'discovery_core/campaign.rs']]
# One walk-forward policy for both coupled configs and their campaign samplePolicy.
POLICY = {'foldCount': 2, 'foldValidationBars': 4, 'minimumTrainBars': 34}
HOLDING = 0
# The frozen market configs' holding allowance; one positive and one start refusal keep it.
FROZEN_HOLDING = 7
RATIONALE = 'Synthetic coupled-corpus walk-forward consistency only; not numerical execution, sample sufficiency or source admission.'
CANDLE = {'open': 100, 'high': 101, 'low': 99, 'close': 100.5, 'volume': 10}
FIELD_MAPPING = 'ohlcv(timestamp:i64-ms,open:f64,high:f64,low:f64,close:f64,volume:f64)-v1'
CRYPTO_BARS = 300
# The campaign binding requires a frozen listing start (listedAtMs is not optional), and
# every frozen BTCUSDT revision has listedFrom null; the extension registers one more.
CRYPTO_LISTED_FROM = 1_704_067_200_000
ETF_FIRST, ETF_LAST, ETF_AS_OF = '2024-01-03', '2024-12-31', 1_735_689_600_000
CHECKS = ['global_validation_broken', 'conflict_recorded', 'admission_batch_missing', 'unsupported_target_origin',
          'unsupported_target_kind', 'target_identity_mismatch', 'market_link_mismatch', 'extra_batch_event',
          'missing_member', 'attempt_event_link_mismatch']


def read(name):
    return json.loads((FOLDER / name).read_text(encoding='utf-8-sig'))


def compact(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=False, allow_nan=False)


def sha(value):
    return hashlib.sha256(value.encode() if isinstance(value, str) else value).hexdigest()


def u32(number):
    return struct.pack('>I', number)


def text(value):
    encoded = value.encode()
    return u32(len(encoded)) + encoded


def binary(value):
    if value is None:
        return b'\0'
    if isinstance(value, bool):
        return b'\2' if value else b'\1'
    if isinstance(value, (int, float)):
        return b'\3' + struct.pack('>d', value if value else 0.)
    if isinstance(value, str):
        return b'\4' + text(value)
    if isinstance(value, list):
        return b'\5' + u32(len(value)) + b''.join(map(binary, value))
    return b'\6' + u32(len(value)) + b''.join(text(k) + binary(value[k]) for k in sorted(value, key=lambda k: k.encode()))


def dataset_hash(meta, timestamps):
    """dataset-content-v2 preimage over normalized (sorted, unique) candles."""
    assert timestamps == sorted(set(timestamps)) and meta['candleCount'] == len(timestamps)
    assert (meta['startTime'], meta['endTime']) == (timestamps[0], timestamps[-1])
    frame = text(FIELD_MAPPING) + text(meta['exchange']) + text(meta['symbol']) + text(meta['interval'])
    frame += struct.pack('>q', meta['startTime']) + struct.pack('>q', meta['endTime']) + u32(len(timestamps))
    for timestamp in timestamps:
        frame += struct.pack('>q', timestamp) + b''.join(
            struct.pack('>d', float(CANDLE[k]) or 0.) for k in ['open', 'high', 'low', 'close', 'volume'])
    return 'dataset-content-v2:' + sha(b'dataset-content-v2\0' + frame)


def seeds(root_seed, dataset, strategy):
    frame = b'seed-v1\0' + u32(root_seed) + text(dataset) + text(strategy) + text('random-entry')
    assert len(frame) == 195
    return {'randomEntry': int.from_bytes(hashlib.sha256(frame).digest()[:4], 'big')}


def campaign_id(document):
    return sha(b'research-campaign-declaration-v1\0' + binary(document))


def utc_ms(day):
    return int(datetime.datetime.strptime(day, '%Y-%m-%d').replace(tzinfo=datetime.timezone.utc).timestamp() * 1000)


def coverage(count):
    return {'blocking': False, 'events': [], 'expectedCount': count, 'issue': None, 'matchedCount': count,
            'notDueCount': 0, 'observedCount': count, 'version': 'market-foundation-v1'}


def market_extension(source, registry):
    """Two longer synthetic datasets and their snapshots, appended after the frozen setup."""
    named = lambda values, identifier: next(v for v in values if v['id'] == identifier)
    crypto_old = named(source['datasets'], 'crypto')['metadata']
    etf_old = named(source['datasets'], 'etf')['metadata']
    crypto_ts = [crypto_old['endTime'] - (CRYPTO_BARS - 1 - i) * INTERVAL_MS['1h'] for i in range(CRYPTO_BARS)]
    # fixture-us-v1: weekdays at UTC midnight minus its holidays, inside the SPY listing
    # (listed 2024-01-01, suspended 2024-01-02, delisted 2025-01-01).
    calendar = json.loads(named(registry['calendars'], 'calendar-1')['inputJson'])
    spy = json.loads(named(registry['instruments'], 'instrument-2')['inputJson'])
    etf_ts, day = [], utc_ms(ETF_FIRST)
    while day <= utc_ms(ETF_LAST):
        date = datetime.datetime.fromtimestamp(day / 1000, datetime.timezone.utc)
        if date.isoweekday() in calendar['tradingWeekdays'] and date.strftime('%Y-%m-%d') not in calendar['holidays'] \
                and not any(s['fromMs'] <= day < s['toMsExclusive'] for s in spy['suspensions']):
            assert spy['listedFrom'] <= day < spy['delistedAt']
            etf_ts.append(day)
        day += INTERVAL_MS['1d']
    base_instrument = named(registry['instruments'], 'instrument-1')
    instrument_input = json.loads(base_instrument['inputJson'])
    assert instrument_input['listedFrom'] is None and compact(instrument_input) == base_instrument['inputJson']
    instrument_input['listedFrom'] = CRYPTO_LISTED_FROM
    instrument_content = dict(instrument_input, version='market-instrument-v1')
    old_content = json.loads(base_instrument['expected']['contentJson'])
    assert compact(old_content) == base_instrument['expected']['contentJson'] and sha(compact(old_content)) == base_instrument['expected']['contentHash']
    assert dict(old_content, listedFrom=CRYPTO_LISTED_FROM) == instrument_content
    instrument = {'id': 'crypto-listed', 'baseInstrument': 'instrument-1', 'expectedRow': 4, 'created': True,
                  'inputJson': compact(instrument_input), 'contentJson': compact(instrument_content),
                  'contentHash': sha(compact(instrument_content))}
    assert instrument['contentHash'] != base_instrument['expected']['contentHash']
    datasets, snapshots = [], []
    for identifier, row, old, timestamps, snapshot_row, base_snapshot, as_of in [
            ('crypto-long', 3, crypto_old, crypto_ts, 8, 'historical-new-instrument-revision', None),
            ('etf-long', 4, etf_old, etf_ts, 9, 'etf-versions-declared', ETF_AS_OF)]:
        meta = {k: old[k] for k in ['exchange', 'symbol', 'interval', 'source']}
        meta.update(startTime=timestamps[0], endTime=timestamps[-1], candleCount=len(timestamps))
        meta['datasetHash'] = dataset_hash(meta, timestamps)
        datasets.append({'id': identifier, 'rowId': row, 'metadata': meta, 'candleTemplate': CANDLE, 'timestamps': timestamps})
        base = named(source['snapshots'], base_snapshot)
        request = json.loads(base['requestJson'])
        request['datasetId'] = row
        if as_of is not None:
            request['asOfMs'] = as_of
        # Every bar is due at the cut, so coverage is complete and non-blocking.
        assert timestamps[-1] + INTERVAL_MS[meta['interval']] <= request['asOfMs']
        content = json.loads(base['expected']['contentJson'])
        assert compact(content) == base['expected']['contentJson'] and sha(compact(content)) == base['expected']['snapshotId']
        content['datasetHash'] = meta['datasetHash']
        if identifier == 'crypto-long':
            content['instrumentContentHash'] = instrument['contentHash']
        raw = compact(content)
        snapshots.append({'id': identifier, 'baseSnapshot': base_snapshot, 'requestJson': compact(request),
                          'expected': {'rowId': snapshot_row, 'outcome': 'created', 'contentJson': raw, 'snapshotId': sha(raw),
                                       'status': base['expected']['scalars']['status'], 'coverage': coverage(len(timestamps))}})
    return {'order': 'after the complete frozen market-source setup (both datasets, all provenance, all eight snapshot calls): register the crypto-listed instrument revision (row 4, the latest BTCUSDT revision), import crypto-long then etf-long, then build their snapshots in order; the latest SPY row is 3',
            'instrument': instrument, 'datasets': datasets, 'snapshots': snapshots}


def real_bits(number):
    return struct.pack('>d', number).hex()


def bar_range(start, count):
    return {'from': start, 'to': start + count - 1, 'count': count}


def split_plan(total, embargo):
    if not (0 <= total <= MAX and 0 <= embargo <= MAX):
        return None
    usable = total - 2 * embargo
    if usable < 5:
        return None
    q, r = divmod(usable, 5)
    weights = [3, 1, 1]
    counts = [w * q + w * r // 5 for w in weights]
    order = sorted(range(3), key=lambda i: (-(weights[i] * r % 5), i))
    for i in order[:usable - sum(counts)]:
        counts[i] += 1
    train = bar_range(0, counts[0])
    gap1 = bar_range(counts[0], embargo) if embargo else None
    validation = bar_range(counts[0] + embargo, counts[1])
    gap2 = bar_range(validation['to'] + 1, embargo) if embargo else None
    test = bar_range(validation['to'] + embargo + 1, counts[2])
    return {'totalBars': total, 'usableBars': usable, 'embargoBars': embargo, 'train': train,
            'trainValidationEmbargo': gap1, 'validation': validation, 'validationTestEmbargo': gap2, 'test': test}


def walk_report(total, embargo, declaration):
    plan = {'totalBars': total, 'embargoBars': embargo, **declaration}
    if any(not (0 <= n <= MAX) for n in plan.values()) or declaration['minimumTrainBars'] == 0 \
            or declaration['foldValidationBars'] == 0 or not 2 <= declaration['foldCount'] <= 128:
        return None
    required = declaration['minimumTrainBars'] + declaration['foldCount'] * (embargo + declaration['foldValidationBars'])
    report = {'contractVersion': 'research-walk-forward-v1', 'plan': plan, 'status': 'NOT_ELIGIBLE', 'reasons': [],
              'outerTrain': None, 'availableTrainBars': None, 'requiredTrainBars': required if required <= MAX else None,
              'folds': []}
    outer = split_plan(total, embargo)
    if outer is None:
        report['reasons'] = ['insufficient_outer_history']
        return report
    available = outer['train']['count']
    report.update(outerTrain=outer['train'], availableTrainBars=available)
    if available < required:
        report['reasons'] = ['insufficient_train_history']
        return report
    cursor = available - declaration['foldCount'] * (embargo + declaration['foldValidationBars'])
    for index in range(declaration['foldCount']):
        train = bar_range(0, cursor)
        gap = bar_range(cursor, embargo) if embargo else None
        cursor += embargo
        validation = bar_range(cursor, declaration['foldValidationBars'])
        cursor = validation['to'] + 1
        report['folds'].append({'index': index, 'train': train, 'embargo': gap, 'validation': validation})
    report['status'] = 'ELIGIBLE'
    return report


def identity(config, derivation, total):
    declaration = config.get('walkForward')
    wf = None if declaration is None else {'declaration': declaration,
        'report': None if derivation is None else walk_report(total, derivation['embargoBars'], declaration)}
    return {'contracts': {'split': config['contracts']['split'], 'embargo': config['contracts']['embargo']},
            'totalBars': total, 'holdingAllowanceBars': config['embargo']['holdingAllowanceBars'],
            'embargo': derivation, 'split': None if derivation is None else split_plan(total, derivation['embargoBars']),
            'walkForward': wf}


def candidate_report(config, derivation, total):
    """Original candidate_walk_forward_report outcome, as projections v1 §2 freezes it."""
    declaration = config['walkForward']
    if derivation is None:
        return {'status': 'refused', 'phase': 'embargo'}
    if declaration['minimumTrainBars'] < derivation['maxSignalLookbackBars']:
        return {'status': 'refused', 'phase': 'candidate_lookback'}
    report = walk_report(total, derivation['embargoBars'], declaration)
    return {'status': 'refused', 'phase': 'walk_forward_plan'} if report is None else {'status': 'ok', 'report': report}


def family(instrument):
    if instrument is None:
        return None, None
    raw = compact({'version': 'trial-family-v1', 'instrumentId': instrument})
    return raw, 'trial-family-v1:' + sha(raw)


def payload(family_id, kind, workspace, request, index, hashes):
    value = {'version': 'trial-event-v1', 'familyId': family_id, 'kind': kind, 'effective': True,
             'idempotencyKey': f'{workspace}:request:{request}:candidate:{index}', 'workspaceId': workspace,
             'requestId': request, 'candidateIndex': index, 'legacyAttemptKey': None, **hashes}
    assert len(value) == 19
    return value


def register(registry, family_id, family_key, events, origin):
    """Original prepare_batch framing appended to a registry projection (fresh order)."""
    rows = []
    for value in events:
        raw = compact(value)
        rows.append({'event_id': 'trial-event-v1:' + sha(raw), 'family_id': family_id,
                     'idempotency_key': value['idempotencyKey'], 'kind': value['kind'], 'effective': 1,
                     'payload_json': raw, 'origin_registry_id': origin})
    rows.sort(key=lambda r: r['idempotency_key'].encode())
    members = [[r['idempotency_key'], r['event_id']] for r in rows]
    batch_id = 'trial-batch-v1:' + sha(compact({'version': 'trial-batch-v1', 'familyId': family_id, 'members': members}))
    for row in rows:
        previous = registry['events'][-1]['chain'] if registry['events'] else \
            sha('trial-ledger-v1:genesis:' + registry['localRegistryId'])
        row.update(seq=len(registry['events']) + 1, batch_id=batch_id, chain=sha(previous + row['event_id']))
        registry['events'].append(row)
    registry['batches'].append({'batch_id': batch_id, 'family_id': family_id, 'members_json': compact(members),
                                'origin_registry_id': origin})
    if family_id is not None and all(f['family_id'] != family_id for f in registry['families']):
        registry['families'].append({'family_id': family_id, 'family_key': family_key,
                                     'protocol_json': compact({'correction': 'holm', 'testsPerTrial': 2})})
    registry['receipts'].append({'batch_id': batch_id, 'receipt_registry_id': origin})
    return batch_id, {json.loads(r['payload_json'])['candidateIndex']: r['event_id'] for r in rows}


def link_check(case):
    """Finite reference oracle for the design-2a link obligations (not a consumer API)."""
    registry, workspace, market = case['registry'], case['workspace'], case['market']
    previous = sha('trial-ledger-v1:genesis:' + registry['localRegistryId'])
    by_batch = {}
    for expected_seq, row in enumerate(registry['events'], 1):
        value = json.loads(row['payload_json'])
        if (row['seq'] != expected_seq or row['event_id'] != 'trial-event-v1:' + sha(row['payload_json'])
                or value['familyId'] != row['family_id'] or value['kind'] != row['kind']
                or value['effective'] != (row['effective'] == 1) or value['idempotencyKey'] != row['idempotency_key']
                or row['chain'] != sha(previous + row['event_id'])):
            return 'global_validation_broken'
        previous = row['chain']
        by_batch.setdefault(row['batch_id'], []).append([row['idempotency_key'], row['event_id']])
    for batch in registry['batches']:
        members = json.loads(batch['members_json'])
        identity_id = 'trial-batch-v1:' + sha(compact({'version': 'trial-batch-v1', 'familyId': batch['family_id'], 'members': members}))
        if identity_id != batch['batch_id'] or sorted(by_batch.pop(batch['batch_id'], [])) != members:
            return 'global_validation_broken'
    if by_batch:
        return 'global_validation_broken'
    if registry['familyConflicts'] or registry['registryConflicts']:
        return 'conflict_recorded'
    admission = workspace['admission']
    target = next((b for b in registry['batches'] if b['batch_id'] == admission['batch_id']), None)
    if target is None:
        return 'admission_batch_missing'
    events = [r for r in registry['events'] if r['batch_id'] == target['batch_id']]
    if target['origin_registry_id'] != registry['localRegistryId'] or any(r['origin_registry_id'] != registry['localRegistryId'] for r in events):
        return 'unsupported_target_origin'
    values = [json.loads(r['payload_json']) for r in events]
    if any(v['kind'] != 'variant' or v['legacyAttemptKey'] is not None or v['requestId'] is None for v in values):
        return 'unsupported_target_kind'
    if len({v['requestId'] for v in values}) != 1 or any(v['workspaceId'] != workspace['workspaceId'] for v in values):
        return 'target_identity_mismatch'
    if admission['instrument_id'] != market['instrumentId'] or target['family_id'] != market['familyId'] or any(
            v['familyId'] != market['familyId'] or v['snapshotId'] != market['snapshotId'] or v['datasetHash'] != market['datasetHash'] for v in values):
        return 'market_link_mismatch'
    indexes = {v['candidateIndex']: r['event_id'] for v, r in zip(values, events)}
    attempts = {a['candidate_index']: a['trial_event_id'] for a in workspace['attempts']}
    if set(indexes) - set(attempts):
        return 'extra_batch_event'
    if set(attempts) - set(indexes):
        return 'missing_member'
    if any(indexes[i] != attempts[i] for i in attempts):
        return 'attempt_event_link_mismatch'
    return 'linked'


def main():
    projections = read('original-trial-projections-v1.json')
    market = read('original-market-consumer-v2.json')
    extension = market_extension(read('original-market-source-projections-v1.json'), read('original-market-registry-projections-v1.json'))
    named = lambda values, identifier: next(v for v in values if v['id'] == identifier)

    def coupled(identifier, market_id, projection_id, request, extension_id, holding=HOLDING, refused=False):
        m = named(market['cases'], market_id)
        f = m['family']
        dataset = named(extension['datasets'], extension_id)
        snapshot = named(extension['snapshots'], extension_id)
        meta = dataset['metadata']
        bars = meta['candleCount']
        campaign = json.loads(f['campaignDocumentJson'])
        assert campaign_id(campaign) == f['campaignId']
        binding = campaign['instruments'][0]
        assert binding['interval'] == meta['interval'] and len(campaign['instruments']) == 1
        if binding['instrumentId'] == 'crypto:binance:BTCUSDT':
            binding['listedAtMs'] = CRYPTO_LISTED_FROM
        assert binding['listedAtMs'] <= meta['startTime']
        binding.update(datasetHash=meta['datasetHash'], fromMs=meta['startTime'], toMs=meta['endTime'],
                       snapshotId=snapshot['expected']['snapshotId'],
                       samplePolicy={**POLICY, 'minimumTotalBars': bars, 'rationale': RATIONALE})
        assert (binding['toMs'] - binding['fromMs']) // INTERVAL_MS[binding['interval']] + 1 >= bars
        config = copy.deepcopy(json.loads(f['configJson']))
        config['dataset'] = {'contentHash': meta['datasetHash'], 'id': dataset['rowId']}
        config['walkForward'] = dict(POLICY)
        assert config['embargo']['holdingAllowanceBars'] == FROZEN_HOLDING
        config['embargo']['holdingAllowanceBars'] = holding
        raw = compact(config)
        p = named(projections['cases'], projection_id)
        family_key, family_id = family(binding['instrumentId'])
        assert p['expectedBatch']['familyId'] == family_id
        hypotheses = {}
        for h in f['hypotheses']:
            content = json.loads(h['contentJson'])
            assert compact(content) == h['contentJson'] and sha(h['contentJson']) == h['contentHash']
            content['applicability'].update(datasetHash=meta['datasetHash'], datasetId=dataset['rowId'])
            hypotheses[h['baseId']] = {'old': h['contentHash'], 'contentJson': compact(content), 'contentHash': sha(compact(content))}
        candidates, events = [], []
        for detail, event in zip(p['candidates'], p['batchInput']['events']):
            index = detail['index']
            assert event['origin']['candidateIndex'] == index
            lineage = f['expectedLineage']['candidates'][index]
            assert lineage['index'] == index and lineage['strategyHash'] == event['strategyHash']
            hypothesis = hypotheses[lineage['baseId']]
            assert event['hypothesisHash'] == hypothesis['old']
            lookback = f['expectedWarmup'][index]['maxSignalLookbackBars']
            derivation = {'maxSignalLookbackBars': lookback, 'holdingAllowanceBars': holding, 'embargoBars': lookback + holding}
            if holding == FROZEN_HOLDING:
                assert derivation == f['expectedWarmup'][index]
            document = identity(config, derivation, bars)
            wrapped = compact({'version': 'trial-split-v1', 'identity': document})
            report = candidate_report(config, derivation, bars)
            assert report['status'] == 'ok', (identifier, index, report)
            if refused:
                candidates.append({'index': index, 'derivation': derivation, 'candidateWalkForwardReport': report})
                continue
            assert report['report']['status'] == 'ELIGIBLE', (identifier, index, report)
            assert report['report'] == walk_report(bars, derivation['embargoBars'], {k: POLICY[k] for k in POLICY})
            seed = seeds(config['rootSeed'], meta['datasetHash'], event['strategyHash'])
            hashes = {'hypothesisHash': hypothesis['contentHash'], 'strategyHash': event['strategyHash'],
                      'datasetHash': meta['datasetHash'], 'snapshotId': binding['snapshotId'],
                      'splitHash': 'trial-split-v1:' + sha(wrapped), 'seedsHash': sha(compact(seed)),
                      'engineFingerprintHash': event['engineFingerprintHash'],
                      'benchmarkId': None, 'benchmarkParamsHash': None, 'reproductionOf': None}
            candidates.append({'index': index, 'baseId': lineage['baseId'], 'derivation': derivation,
                               'identityJson': compact(document), 'splitHash': hashes['splitHash'],
                               'seedsJson': compact(seed), 'seedsHash': hashes['seedsHash'],
                               'candidateWalkForwardReport': report,
                               'payloadHashesFromProjection': ['strategyHash', 'engineFingerprintHash']})
            events.append(payload(family_id, 'variant', EXAMPLE['workspaceId'], request, index, hashes))
        changes = ['dataset', 'walkForward'] + ([] if holding == FROZEN_HOLDING else ['embargo.holdingAllowanceBars'])
        if refused:
            # The original start's preflight walks candidates in index order and
            # refuses at the first NOT_ELIGIBLE plan, before any write.
            failing = [c['index'] for c in candidates if c['candidateWalkForwardReport']['report']['status'] != 'ELIGIBLE']
            assert failing
            return {'id': identifier, 'expected': 'start_refused', 'marketCase': market_id, 'marketExtension': extension_id,
                    'requestId': request, 'verifiedBarCount': bars, 'holdingAllowanceBars': holding,
                    'configJson': raw, 'configHash': sha(raw), 'configChanges': changes,
                    'campaignDocumentJson': compact(campaign), 'campaignId': campaign_id(campaign),
                    'instrumentId': binding['instrumentId'], 'candidates': candidates, 'firstRefusedCandidate': failing[0],
                    'expectedError': f"candidate {failing[0]} walk-forward preflight: walk-forward plan is NOT_ELIGIBLE for this candidate",
                    'writes': 'none: no discovery run, admission, attempt, runtime or trial row; every workspace and registry row is unchanged'}
        registry = {'localRegistryId': EXAMPLE['localRegistryId'], 'families': [], 'batches': [], 'events': [],
                    'receipts': [], 'familyConflicts': [], 'registryConflicts': []}
        batch_id, ids = register(registry, family_id, family_key, events, EXAMPLE['localRegistryId'])
        campaign_raw = compact(campaign)
        workspace = {'workspaceId': EXAMPLE['workspaceId'],
            'admission': {'discovery_run_id': EXAMPLE['runId'], 'campaign_id': campaign_id(campaign), 'instrument_id': binding['instrumentId'],
                          'batch_id': batch_id, 'fee_pct': {'realBits': real_bits(config['benchmarkCosts']['feePct'])},
                          'slip_pct': {'realBits': real_bits(config['benchmarkCosts']['slipPct'])}},
            'attempts': [{'attempt_key': f"run:{EXAMPLE['runId']}:candidate:{i}", 'discovery_run_id': EXAMPLE['runId'],
                          'candidate_index': i, 'trial_event_id': ids[i]} for i in sorted(ids)]}
        return {'id': identifier, 'expected': 'linked', 'marketCase': market_id, 'projectionCase': projection_id,
                'projectionCaseSha256': sha(compact(p)), 'marketExtension': extension_id, 'requestId': request,
                'verifiedBarCount': bars,
                'barCountSource': 'the market-extension dataset candleCount; equals resolved.bar_count, the VerifiedDataset count bind_campaign requires and samplePolicy.minimumTotalBars',
                'configJson': raw, 'configHash': sha(raw), 'configChanges': changes,
                'campaignDocumentJson': campaign_raw, 'campaignId': campaign_id(campaign),
                'hypotheses': [{'baseId': k, **{x: v[x] for x in ['contentJson', 'contentHash']}} for k, v in hypotheses.items()],
                'market': {'instrumentId': binding['instrumentId'], 'familyId': family_id, 'familyKeyJson': family_key,
                           'snapshotId': binding['snapshotId'], 'datasetHash': binding['datasetHash']},
                'candidates': candidates, 'workspace': workspace, 'registry': registry}

    crypto = coupled('crypto-v3-mixed', 'new-revision-mixed', 'v3-mixed-insufficient-outer', 'coupled-crypto-v3', 'crypto-long')
    etf = coupled('etf-v3-declared', 'etf-declared-references', 'etf-declared-family', 'coupled-etf-v3', 'etf-long')
    positives = [crypto, etf]
    unrelated = named(projections['batchControls'], 'diagnostic-kind')['batchInput']

    def with_unrelated(base):
        case = copy.deepcopy(base)
        events = []
        for e in unrelated['events']:
            hashes = {k: e[k] for k in ['hypothesisHash', 'strategyHash', 'datasetHash', 'snapshotId', 'splitHash',
                                        'seedsHash', 'engineFingerprintHash', 'benchmarkId', 'benchmarkParamsHash', 'reproductionOf']}
            events.append(payload(None, e['kind'], unrelated['workspaceId'], e['origin']['requestId'], e['origin']['candidateIndex'], hashes))
        register(case['registry'], None, None, events, EXAMPLE['localRegistryId'])
        return case

    history = with_unrelated(crypto)
    history.update(id='crypto-v3-with-unrelated-history',
                   unrelatedHistory='complete original twelve-event mixed variant/diagnostic batch from another workspace and request, registered after the target; retained, never filtered')
    positives.append(history)
    # The holding allowance is exercised, not only removed: BTCUSDT's 300 bars
    # fit the frozen allowance 7 (candidate 2 needs 124 of 131 outer-train bars),
    # while SPY's 259 sessions do not (candidate 2 needs 124 of 106).
    positives.append(coupled('crypto-v3-holding-7', 'new-revision-mixed', 'v3-mixed-insufficient-outer',
                             'coupled-crypto-v3-holding-7', 'crypto-long', holding=FROZEN_HOLDING))
    start_refusals = [coupled('etf-holding-7-not-eligible', 'etf-declared-references', 'etf-declared-family',
                              'coupled-etf-holding-7', 'etf-long', holding=FROZEN_HOLDING, refused=True)]
    assert start_refusals[0]['firstRefusedCandidate'] == 2
    for case in positives:
        assert link_check(case) == 'linked', case['id']

    refusals = []

    def refusal(identifier, base, recipe, mutate, code, meaning):
        case = copy.deepcopy(base)
        case['id'], case['expected'] = identifier, code
        case.pop('unrelatedHistory', None)
        mutate(case)
        assert link_check(case) == code, (identifier, link_check(case))
        refusals.append({'id': identifier, 'baseCase': base['id'], 'originalRecipe': recipe, 'meaning': meaning,
                         'expected': code, 'workspace': case['workspace'], 'registry': case['registry']})

    def rebuild(case, edit):
        """Coherently re-register the target batch from edited payloads in a fresh registry."""
        old = [json.loads(r['payload_json']) for r in case['registry']['events']]
        edited = edit(copy.deepcopy(old))
        case['registry'] = {'localRegistryId': EXAMPLE['localRegistryId'], 'families': [], 'batches': [], 'events': [],
                            'receipts': [], 'familyConflicts': [], 'registryConflicts': []}
        family_id = edited[0]['familyId']
        assert family_id == case['market']['familyId']
        batch_id, ids = register(case['registry'], family_id, case['market']['familyKeyJson'], edited, EXAMPLE['localRegistryId'])
        case['workspace']['admission']['batch_id'] = batch_id
        return ids

    def relink(case, ids):
        for attempt in case['workspace']['attempts']:
            if attempt['candidate_index'] in ids:
                attempt['trial_event_id'] = ids[attempt['candidate_index']]

    refusal('missing-member', crypto, ['original register_batch of the run payloads without candidate 3, in a fresh registry',
                                       'workspace attempts from the complete four-candidate run'],
            lambda c: relink(c, rebuild(c, lambda e: [v for v in e if v['candidateIndex'] != 3])) or None,
            'missing_member', 'a coherent registry batch omits one enumerated candidate; nothing is accepted as a subset')

    def extra(case):
        def edit(values):
            more = copy.deepcopy(values[0])
            more['candidateIndex'] = 4
            more['idempotencyKey'] = more['idempotencyKey'].rsplit(':', 1)[0] + ':4'
            return values + [more]
        relink(case, rebuild(case, edit))
    refusal('extra-batch-event', crypto, ['original register_batch of the run payloads plus a fifth well-formed request-origin Variant at index 4'],
            extra, 'extra_batch_event', 'the admission batch holds an event no enumerated candidate owns')

    refusal('wrong-batch-id', crypto, ['complete original run', 'admission batch_id replaced by the well-formed batch ID of the ETF coupled case, absent from this registry'],
            lambda c: c['workspace']['admission'].update(batch_id=etf['workspace']['admission']['batch_id']),
            'admission_batch_missing', 'selection is by the admission batch_id only; no search by attempt links')

    def kind(case):
        relink(case, rebuild(case, lambda values: [dict(v, kind='diagnostic') for v in values]))
    refusal('unsupported-kind', crypto, ['original register_batch of the same request/candidates as diagnostic events (accepted by prepare_batch, projections diagnostic-kind)',
                                        'attempt and admission links coherent with that batch'],
            kind, 'unsupported_target_kind', 'only a native request-origin Variant target is supported; refused whole, never exempted')

    def imported(case):
        for row in case['registry']['events'] + case['registry']['batches']:
            row['origin_registry_id'] = EXAMPLE['sourceRegistryId']
        for receipt in case['registry']['receipts']:
            receipt['receipt_registry_id'] = EXAMPLE['sourceRegistryId']
    refusal('imported-origin', crypto, ['source registry registers the run batch', 'original export', 'fresh receiver original import; the workspace binds the receiver'],
            imported, 'unsupported_target_origin', 'identical event and batch IDs arrived by import; an imported origin is refused whole')

    def receipt_conflict(case):
        # The genuine source export of the same batch adds only the source's receipt
        # (its events are already present); the forged re-import records the conflict.
        target = case['workspace']['admission']['batch_id']
        case['registry']['receipts'].append({'batch_id': target, 'receipt_registry_id': EXAMPLE['sourceRegistryId']})
        case['registry']['familyConflicts'].append({'family_id': case['market']['familyId'], 'kind': 'import_conflict', 'detail_json': 'dynamic original detail'})
    refusal('receipt-conflict', crypto, ['complete original run', 'a source registry registers the same run payloads; original import of its genuine export (receipt only)',
                                         'original import of the same export with its receipt familyEffectiveBefore forged (capture original-receipt-conflict recipe)'],
            receipt_conflict, 'conflict_recorded', 'a recorded conflict quarantines the family; conflict originals are preserved, not resolved')

    def divergence(case):
        # The source's genuine export adds its receipt; a third registry's history of the
        # same family under another requestId, exported with the source's registry ID in
        # its header and its chain rebuilt from the source genesis, is imported: its rows
        # keep their own origin and receipt, and the divergence is recorded against the source.
        target = case['workspace']['admission']['batch_id']
        case['registry']['receipts'].append({'batch_id': target, 'receipt_registry_id': EXAMPLE['sourceRegistryId']})
        values = [json.loads(r['payload_json']) for r in case['registry']['events'] if r['batch_id'] == target]
        divergent = [dict(v, requestId=v['requestId'] + '-divergent',
                          idempotencyKey=v['idempotencyKey'].replace(':request:' + v['requestId'] + ':', ':request:' + v['requestId'] + '-divergent:'))
                     for v in values]
        register(case['registry'], case['market']['familyId'], case['market']['familyKeyJson'], divergent, EXAMPLE['otherRegistryId'])
        case['registry']['registryConflicts'].append({'origin_registry_id': EXAMPLE['sourceRegistryId'], 'detail_json': compact({'reason': 'checkpoint_diverged_or_incomplete'})})
    refusal('origin-divergence', crypto, ['complete original run', 'a source registry registers the same run payloads; original import of its genuine export (receipt only)',
                                          'a third registry registers the run payloads under requestId coupled-crypto-v3-divergent; its export is forged with the source registry ID and a chain rebuilt from the source genesis, then imported (capture original-origin-divergence recipe)'],
            divergence, 'conflict_recorded', 'a recorded registry divergence is preserved and refuses the whole consumer')

    def hidden(case):
        target = case['workspace']['admission']['batch_id']
        other = next(b for b in case['registry']['batches'] if b['batch_id'] != target)
        members = json.loads(other['members_json'])
        members[0][1] = members[1][1]
        new_id = 'trial-batch-v1:' + sha(compact({'version': 'trial-batch-v1', 'familyId': None, 'members': members}))
        for row in case['registry']['events']:
            if row['batch_id'] == other['batch_id']:
                row['batch_id'] = new_id
        for receipt in case['registry']['receipts']:
            if receipt['batch_id'] == other['batch_id']:
                receipt['batch_id'] = new_id
        other.update(batch_id=new_id, members_json=compact(members))
    refusal('unrelated-history-hidden', history, ['crypto-v3-with-unrelated-history', 'unrelated batch members_json lists one event ID twice; its batch_id is recomputed over the edited members and rewritten on its events'],
            hidden, 'global_validation_broken', 'the target batch alone is intact; only full global validation over every event and batch finds the break')

    def tampered(case):
        ids = rebuild(case, lambda values: [dict(v, requestId='coupled-crypto-v3-other',
                       idempotencyKey=v['idempotencyKey'].replace(':request:coupled-crypto-v3:', ':request:coupled-crypto-v3-other:')) for v in values])
        assert ids
    refusal('tampered-request-id', crypto, ['original register_batch of the run payloads under another requestId (coherent event, member and batch IDs)',
                                           'admission names that batch; attempts keep the run original trial_event_id'],
            tampered, 'attempt_event_link_mismatch', 'requestId is not recomputable from the graph; the attempt link to the whole-payload event ID authenticates it')

    def swapped(case):
        attempts = case['workspace']['attempts']
        attempts[0]['trial_event_id'], attempts[1]['trial_event_id'] = attempts[1]['trial_event_id'], attempts[0]['trial_event_id']
    refusal('swapped-attempt-links', crypto, ['complete original run', 'attempt 0 and 1 trial_event_id values exchanged'],
            swapped, 'attempt_event_link_mismatch', 'members are matched by candidate index, never zipped by order')

    def snapshot(case):
        relink(case, rebuild(case, lambda values: [dict(v, snapshotId=etf['market']['snapshotId']) for v in values]))
    refusal('snapshot-divergence', crypto, ['original register_batch of the run payloads with the ETF snapshot ID (coherent IDs and links)'],
            snapshot, 'market_link_mismatch', 'event snapshotId and familyId must equal the frozen market binding')

    def foreign_workspace(case):
        relink(case, rebuild(case, lambda values: [dict(v, workspaceId='fedcba9876543210fedcba9876543210',
                       idempotencyKey=v['idempotencyKey'].replace(EXAMPLE['workspaceId'], 'fedcba9876543210fedcba9876543210')) for v in values]))
    refusal('foreign-workspace', crypto, ['original register_batch of the run payloads from another workspace ID (coherent IDs and links)'],
            foreign_workspace, 'target_identity_mismatch', 'event workspaceId must equal the graph actual workspace ID')

    assert sorted({r['expected'] for r in refusals}) == sorted(CHECKS)

    out = {'version': 'original-coupled-trial-corpus-v2', 'baseline': BASELINE,
        'supersedes': {'path': 'original-coupled-trial-corpus-v1.json', 'reason': 'v1 market cases (4 and 2 bars) are refused by the original campaign start walk-forward preflight (minimumTrainBars below the candidate signal lookback) before any write, so v1 positives cannot be produced by the original start'},
        'scope': 'Unconsumed coupled original market+trial corpus only. Links are recipes through unchanged original producers; rows are independent expectations with labelled example dynamic originals. No count, execution, custody, current binding, receipt authority or source admission.',
        'exampleInstantiation': {**EXAMPLE, 'rule': 'workspaceId is the actual app_settings workspace_id (32 hex); otherRegistryId is the third registry a divergence recipe imports from; registry IDs, chain values, timestamps and receipt counts are dynamic originals. Producer controls substitute the actual IDs and recompute every payload, event, member, batch and chain value with the same framing; any other difference is a failure.'},
        'sourcePins': [{'path': p, 'lfSha256': sha(subprocess.check_output(['git', 'show', BASELINE + ':' + p], cwd=ROOT).replace(b'\r\n', b'\n'))} for p in SOURCE_FILES],
        'sourceFixtures': [{'path': p, 'lfSha256': sha((FOLDER / p).read_text(encoding='utf-8-sig'))} for p in PACKAGES],
        'campaignConfigFinding': 'Each coupled config changes only dataset (the market-extension row and hash), walkForward (one policy equal to the campaign samplePolicy) and embargo.holdingAllowanceBars (0). The original start preflight requires every candidate plan ELIGIBLE with minimumTrainBars at least the candidate signal lookback (34 at most here); the SPY listing window holds 259 sessions, and with holdingAllowanceBars 7 candidate 2 (embargo 41) needs 124 outer-train bars, which takes at least 288 bars, so those configs set the allowance to 0. The allowance is still exercised: crypto-v3-holding-7 keeps the frozen 7 and is ELIGIBLE at 300 bars, and the start refusal etf-holding-7-not-eligible keeps 7 at 259 bars, where the preflight refuses candidate 2 before any write. Strategy and engine hashes are unchanged; hypothesis, seeds and split hashes are recomputed for the new dataset.',
        'walkForwardPolicy': POLICY, 'holdingAllowanceBars': HOLDING, 'marketExtension': extension,
        'linkCheckOrder': CHECKS, 'cases': positives, 'coherentRefusals': refusals, 'startRefusals': start_refusals,
        'notAuthored': ['actual workspace and registry IDs, chain values and timestamps', 'admission status and report_json',
                        'batch receipt counts (audit only)', 'conflict detail_json beyond the recipe', 'joint P/P+E/W/C/A/Q/O work (design-2b)',
                        'AdmissionCount', 'VerifiedDataset', 'RegisteredSource', 'current owner or final fence']}
    target = FOLDER / 'original-coupled-trial-corpus-v2.json'
    target.write_text(json.dumps(out, indent=2, ensure_ascii=False, allow_nan=False) + '\n', encoding='utf-8', newline='\n')
    print(target.name, target.stat().st_size, 'LF bytes SHA256', sha(target.read_bytes()))
    print('positive', len(positives), 'coherent refusals', len(refusals), 'start refusals', len(start_refusals), 'source pins', len(SOURCE_FILES), 'packages', len(PACKAGES))


if __name__ == '__main__':
    main()

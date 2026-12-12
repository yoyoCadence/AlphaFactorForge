"""Independent stdlib author for the coupled original market+trial corpus (design-2a).

Only frozen fixture literals and pure original-format framing are modeled. This
never imports or runs product code, opens a registry or workspace, constructs a
VerifiedDataset, or produces an admission, receipt, count or source capability.
Dynamic originals (workspace ID, registry IDs, chain values, timestamps) appear
only as labelled example instantiations. Published v1 is immutable.
"""
from pathlib import Path
import copy
import hashlib
import json
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FOLDER = ROOT / 'alpha-factor-forge/fixtures/research'
BASELINE = '31b366ea52cb4194ce409c83fb760eaa35a6a70c'
MAX = 9_007_199_254_740_991
INTERVAL_MS = {'1h': 3_600_000, '1d': 86_400_000}
EXAMPLE = {
    'workspaceId': '0123456789abcdef0123456789abcdef',
    'localRegistryId': 'example-local-registry-id',
    'sourceRegistryId': 'example-source-registry-id',
    'runId': 1,
}
PACKAGES = ['original-trial-projections-v1.json', 'original-trial-registry-capture-v1.json',
            'original-market-consumer-v2.json', 'original-warmup-consumer-v1.json',
            'source-row-graph-v1.json', 'original-lineage-preparation-v1.json']
SOURCE = 'alpha-factor-forge/src-tauri/'
SOURCE_FILES = [SOURCE + 'src/' + p for p in [
    'discovery_runner/mod.rs', 'discovery_runner/execution.rs', 'research/trial_ledger.rs',
    'research/trial_ledger_workspace.rs', 'research/trial_ledger_transfer.rs', 'research/history.rs',
    'research/campaign_admission.rs', 'db/discovery.rs', 'db/runtime_ledger.rs',
    'research/confirmation_inputs/source_rows.rs', 'research/confirmation_inputs/source_rows/graph/rows.rs',
    'research/trial_ledger_capture.rs']]
CHECKS = ['global_validation_broken', 'conflict_recorded', 'admission_batch_missing', 'unsupported_target_origin',
          'unsupported_target_kind', 'target_identity_mismatch', 'market_link_mismatch', 'extra_batch_event',
          'missing_member', 'attempt_event_link_mismatch']


def read(name):
    return json.loads((FOLDER / name).read_text(encoding='utf-8-sig'))


def compact(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=False, allow_nan=False)


def sha(value):
    return hashlib.sha256(value.encode() if isinstance(value, str) else value).hexdigest()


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
    named = lambda values, identifier: next(v for v in values if v['id'] == identifier)

    def coupled(identifier, market_id, projection_id, request):
        m = named(market['cases'], market_id)
        f = m['family']
        campaign = json.loads(f['campaignDocumentJson'])
        binding = campaign['instruments'][0]
        policy = binding['samplePolicy']
        old = json.loads(f['configJson'])
        # The frozen market family declares walkForward {20,8,3} against the campaign's
        # policy {1,1,2}; candidates with an ok report would refuse bind_campaign.
        assert old['walkForward'] != {k: policy[k] for k in ['minimumTrainBars', 'foldValidationBars', 'foldCount']}
        config = copy.deepcopy(old)
        config['walkForward'] = {k: policy[k] for k in ['foldCount', 'foldValidationBars', 'minimumTrainBars']}
        raw = compact(config)
        bars = (binding['toMs'] - binding['fromMs']) // INTERVAL_MS[binding['interval']] + 1
        assert bars == policy['minimumTotalBars'] and binding['datasetHash'] == config['dataset']['contentHash'] == f['datasetHash']
        p = named(projections['cases'], projection_id)
        family_key, family_id = family(binding['instrumentId'])
        assert p['expectedBatch']['familyId'] == family_id
        assert binding['snapshotId'] == m['expectedMarket']['snapshotId'] == p['batchInput']['events'][0]['snapshotId']
        candidates, events = [], []
        for detail, event in zip(p['candidates'], p['batchInput']['events']):
            index = detail['index']
            assert event['origin']['candidateIndex'] == index
            derivation = json.loads(detail['identityJson'])['embargo']
            assert derivation == f['expectedWarmup'][index]
            document = identity(config, derivation, bars)
            wrapped = compact({'version': 'trial-split-v1', 'identity': document})
            report = candidate_report(config, derivation, bars)
            assert report['status'] != 'ok'  # every candidate takes the binding's error path
            hashes = {k: event[k] for k in ['hypothesisHash', 'strategyHash', 'datasetHash', 'snapshotId',
                                            'seedsHash', 'engineFingerprintHash', 'benchmarkId', 'benchmarkParamsHash', 'reproductionOf']}
            hashes['splitHash'] = 'trial-split-v1:' + sha(wrapped)
            candidates.append({'index': index, 'identityJson': compact(document), 'splitHash': hashes['splitHash'],
                               'splitIsNull': document['split'] is None, 'candidateWalkForwardReport': report,
                               'payloadHashesFromProjection': [k for k in hashes if k != 'splitHash']})
            events.append(payload(family_id, 'variant', EXAMPLE['workspaceId'], request, index, hashes))
        registry = {'localRegistryId': EXAMPLE['localRegistryId'], 'families': [], 'batches': [], 'events': [],
                    'receipts': [], 'familyConflicts': [], 'registryConflicts': []}
        batch_id, ids = register(registry, family_id, family_key, events, EXAMPLE['localRegistryId'])
        workspace = {'workspaceId': EXAMPLE['workspaceId'],
            'admission': {'discovery_run_id': EXAMPLE['runId'], 'campaign_id': f['campaignId'], 'instrument_id': binding['instrumentId'],
                          'batch_id': batch_id, 'fee_pct': {'realBits': real_bits(config['benchmarkCosts']['feePct'])},
                          'slip_pct': {'realBits': real_bits(config['benchmarkCosts']['slipPct'])}},
            'attempts': [{'attempt_key': f"run:{EXAMPLE['runId']}:candidate:{i}", 'discovery_run_id': EXAMPLE['runId'],
                          'candidate_index': i, 'trial_event_id': ids[i]} for i in sorted(ids)]}
        return {'id': identifier, 'expected': 'linked', 'marketCase': market_id, 'projectionCase': projection_id,
                'projectionCaseSha256': sha(compact(p)), 'requestId': request, 'verifiedBarCount': bars,
                'barCountSource': 'campaign binding span fromMs..toMs at its interval; equals resolved.bar_count and the VerifiedDataset count bind_campaign requires',
                'configJson': raw, 'configHash': sha(raw), 'campaignId': f['campaignId'],
                'market': {'instrumentId': binding['instrumentId'], 'familyId': family_id, 'familyKeyJson': family_key,
                           'snapshotId': binding['snapshotId'], 'datasetHash': binding['datasetHash']},
                'candidates': candidates, 'workspace': workspace, 'registry': registry}

    crypto = coupled('crypto-v3-mixed', 'new-revision-mixed', 'v3-mixed-insufficient-outer', 'coupled-crypto-v3')
    etf = coupled('etf-v3-declared', 'etf-declared-references', 'etf-declared-family', 'coupled-etf-v3')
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

    refusal('receipt-conflict', crypto, ['complete original run', 'original import of a source export whose receipt for the same batch differs (capture original-receipt-conflict recipe)'],
            lambda c: c['registry']['familyConflicts'].append({'family_id': c['market']['familyId'], 'kind': 'import_conflict', 'detail_json': 'dynamic original detail'}),
            'conflict_recorded', 'a recorded conflict quarantines the family; conflict originals are preserved, not resolved')

    refusal('origin-divergence', crypto, ['complete original run', 'original import of a divergent source history (capture original-origin-divergence recipe)'],
            lambda c: c['registry']['registryConflicts'].append({'origin_registry_id': EXAMPLE['sourceRegistryId'], 'detail_json': compact({'reason': 'checkpoint_diverged_or_incomplete'})}),
            'conflict_recorded', 'a recorded registry divergence is preserved and refuses the whole consumer')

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

    out = {'version': 'original-coupled-trial-corpus-v1', 'baseline': BASELINE,
        'scope': 'Unconsumed coupled original market+trial corpus only. Links are recipes through unchanged original producers; rows are independent expectations with labelled example dynamic originals. No count, execution, custody, current binding, receipt authority or source admission.',
        'exampleInstantiation': {**EXAMPLE, 'rule': 'workspaceId is the actual app_settings workspace_id (32 hex); registry IDs, chain values, timestamps and receipt counts are dynamic originals. Producer controls substitute the actual IDs and recompute every payload, event, member, batch and chain value with the same framing; any other difference is a failure.'},
        'sourcePins': [{'path': p, 'lfSha256': sha(subprocess.check_output(['git', 'show', BASELINE + ':' + p], cwd=ROOT).replace(b'\r\n', b'\n'))} for p in SOURCE_FILES],
        'sourceFixtures': [{'path': p, 'lfSha256': sha((FOLDER / p).read_text(encoding='utf-8-sig'))} for p in PACKAGES],
        'campaignConfigFinding': 'The frozen market families declare walkForward {minimumTrainBars 20, foldValidationBars 8, foldCount 3} while their campaigns declare samplePolicy {1, 1, 2}. Candidates whose report is ok would refuse bind_campaign before registration, so each coupled config replaces only walkForward with the campaign policy. Hypothesis, strategy, seeds and engine hashes are unchanged; splitHash is recomputed at the verified bar count.',
        'linkCheckOrder': CHECKS, 'cases': positives, 'coherentRefusals': refusals,
        'notAuthored': ['actual workspace and registry IDs, chain values and timestamps', 'admission status and report_json',
                        'batch receipt counts (audit only)', 'conflict detail_json beyond the recipe', 'joint P/P+E/W/C/A/Q/O work (design-2b)',
                        'AdmissionCount', 'VerifiedDataset', 'RegisteredSource', 'current owner or final fence']}
    target = FOLDER / 'original-coupled-trial-corpus-v1.json'
    target.write_text(json.dumps(out, indent=2, ensure_ascii=False, allow_nan=False) + '\n', encoding='utf-8', newline='\n')
    print(target.name, target.stat().st_size, 'LF bytes SHA256', sha(target.read_bytes()))
    print('positive', len(positives), 'coherent refusals', len(refusals), 'source pins', len(SOURCE_FILES), 'packages', len(PACKAGES))


if __name__ == '__main__':
    main()

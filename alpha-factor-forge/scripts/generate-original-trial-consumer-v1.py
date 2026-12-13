"""Independent stdlib author for the trial consumer work contract v1 (design-2b).

Reads only frozen fixtures (the coupled corpus v2 and the trial projections v1)
and measures the trial consumer's exact work from original-format text: lengths,
JSON value nodes and the frozen formulas of the contract. It never imports or
runs product code, opens a registry or workspace, or uses a consumer as an
oracle. Registry IDs are instantiated at their real width (32 hex); every other
dynamic original in the corpus already has its real width, so the measured work
does not depend on which actual IDs a producer control later substitutes.
"""
from pathlib import Path
import copy
import hashlib
import json
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FOLDER = ROOT / 'alpha-factor-forge/fixtures/research'
BASELINE = '49cb3d0ac5dc90300dde6210880c13fcf68ef80f'
CORPUS = 'original-coupled-trial-corpus-v2.json'
PROJECTIONS = 'original-trial-projections-v1.json'
SOURCE = 'alpha-factor-forge/src-tauri/src/'
SOURCE_FILES = [SOURCE + p for p in [
    'research/trial_ledger.rs', 'research/trial_ledger_capture.rs', 'research/mod.rs',
    'discovery_runner/mod.rs',
    'research/confirmation_inputs/source_rows/graph/original_lineage.rs',
    'research/confirmation_inputs/source_rows/graph/original_lineage/market.rs',
    'research/confirmation_inputs/source_rows/graph/original_lineage/market_preparation.rs']]
# Real registry IDs are 16 random bytes in lower hex (trial_ledger.rs new_registry_id).
REGISTRY_IDS = {
    'example-local-registry-id': '1' * 32,
    'example-source-registry-id': '2' * 32,
    'example-other-registry-id': '3' * 32,
}
LIMITS = {'preparedBytes': 33554432, 'preparedNodes': 262144, 'hashBytes': 33554432,
          'copyBytes': 67108864, 'analysisUnits': 268435456, 'cloneNodes': 262144,
          'outputBytes': 4194304}
# The trial pass's audited coefficients (contract §4) and, for comparison only,
# the market consumer's coefficients applied to the same quantities.
TRIAL = {'copyText': 4, 'analysisText': 16, 'node': 64, 'row': 256}
MARKET = {'copyText': 32, 'analysisText': 128, 'node': 4096, 'row': 8192}
STAGES = ['measure', 'joint_gate', 'reserve', 'warmup_market_verify', 'global_validation',
          'conflicts', 'admission_batch', 'origin', 'kind', 'identity', 'market_links',
          'membership', 'attempt_links', 'finish']
REFUSAL_STAGE = {
    'global_validation_broken': 'global_validation', 'conflict_recorded': 'conflicts',
    'admission_batch_missing': 'admission_batch', 'unsupported_target_origin': 'origin',
    'unsupported_target_kind': 'kind', 'target_identity_mismatch': 'identity',
    'market_link_mismatch': 'market_links', 'extra_batch_event': 'membership',
    'missing_member': 'membership', 'attempt_event_link_mismatch': 'attempt_links',
}


def read(name):
    return json.loads((FOLDER / name).read_text(encoding='utf-8-sig'))


def compact(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=False, allow_nan=False)


def sha(value):
    return hashlib.sha256(value.encode() if isinstance(value, str) else value).hexdigest()


def utf8(text):
    return len(text.encode())


def nodes(value):
    """Value and container nodes; object keys are not nodes."""
    if isinstance(value, dict):
        return 1 + sum(nodes(v) for v in value.values())
    if isinstance(value, list):
        return 1 + sum(nodes(v) for v in value)
    return 1


def ceil_log2(n):
    return max(0, (n - 1).bit_length())


def lf_sha(path):
    return sha(path.read_bytes().replace(b'\r\n', b'\n'))


def instantiate(registry):
    """Real-width registry IDs in every origin/registry cell; nothing else changes."""
    out = copy.deepcopy(registry)
    for table in ['events', 'batches']:
        for row in out[table]:
            row['origin_registry_id'] = REGISTRY_IDS[row['origin_registry_id']]
    out['localRegistryId'] = REGISTRY_IDS[out['localRegistryId'] or 'example-local-registry-id']
    return out


# Split reservation (maintainer 2026-12-13, option 1): before the joint gate the
# embargo is not derived, so each split identity is reserved at its widest form:
# every number the embargo decides takes 20 digits (the widest i64/u64), every
# optional part takes its present form, the reasons list both reasons, the status
# is NOT_ELIGIBLE and the folds list has foldCount folds. Declared values stay
# exact: the contracts, totalBars, holdingAllowanceBars and the walk-forward
# declaration.
WIDE = 10 ** 19  # 20 decimal digits
WALK_FORWARD_VERSION = 'research-walk-forward-v1'


def split_reservation(identity):
    """The widest identity document `trial_split_identity` can build for this declaration."""
    wide_range = {'from': WIDE, 'to': WIDE, 'count': WIDE}
    walk = identity['walkForward']
    if walk is not None:
        declaration = walk['declaration']
        walk = {'declaration': declaration, 'report': {
            'contractVersion': WALK_FORWARD_VERSION,
            'plan': {'totalBars': identity['totalBars'], 'embargoBars': WIDE,
                     'minimumTrainBars': declaration['minimumTrainBars'],
                     'foldValidationBars': declaration['foldValidationBars'],
                     'foldCount': declaration['foldCount']},
            'status': 'NOT_ELIGIBLE',
            'reasons': ['insufficient_outer_history', 'insufficient_train_history'],
            'outerTrain': wide_range, 'availableTrainBars': WIDE, 'requiredTrainBars': WIDE,
            'folds': [{'index': WIDE, 'train': wide_range, 'embargo': wide_range, 'validation': wide_range}
                      for _ in range(declaration['foldCount'])]}}
    return {
        'contracts': identity['contracts'],
        'totalBars': identity['totalBars'],
        'holdingAllowanceBars': identity['holdingAllowanceBars'],
        'embargo': {'embargoBars': WIDE, 'maxSignalLookbackBars': WIDE, 'holdingAllowanceBars': WIDE},
        'split': {'totalBars': WIDE, 'usableBars': WIDE, 'embargoBars': WIDE, 'train': wide_range,
                  'trainValidationEmbargo': wide_range, 'validation': wide_range,
                  'validationTestEmbargo': wide_range, 'test': wide_range},
        'walkForward': walk,
    }


def batch_document(family_id, members):
    return compact({'version': 'trial-batch-v1', 'familyId': family_id, 'members': members})


def measure(registry, target, coefficients=TRIAL, reserved=False):
    """Trial quantities of contract §4 for one sealed capture and one prepared target.

    `reserved=False` is the exact work; `reserved=True` reserves each split identity
    at `split_reservation` (§4), the quantity the joint gate holds.
    """
    events, batches, rid = registry['events'], registry['batches'], registry['localRegistryId']
    assert len(rid) == 32
    text = utf8(rid)
    parse_bytes = parse_nodes = compact_bytes = 0
    hash_bytes = 24 + utf8(rid)  # genesis preimage "trial-ledger-v1:genesis:" + registry ID
    for e in events:
        for column in ['event_id', 'chain', 'payload_json', 'family_id', 'kind',
                       'idempotency_key', 'batch_id', 'origin_registry_id']:
            if e[column] is not None:
                text += utf8(e[column])
        payload = json.loads(e['payload_json'])
        parse_bytes += utf8(e['payload_json'])
        parse_nodes += nodes(payload)
        compact_bytes += utf8(compact(payload))
        hash_bytes += utf8(e['payload_json']) + 64 + utf8(e['event_id'])
    identity_bytes = identity_nodes = sort_units = 0
    for b in batches:
        for column in ['batch_id', 'family_id', 'members_json', 'origin_registry_id']:
            if b[column] is not None:
                text += utf8(b[column])
        members = json.loads(b['members_json'])
        parse_bytes += utf8(b['members_json'])
        parse_nodes += nodes(members)
        compact_bytes += utf8(compact(members))
        identity_bytes += utf8(batch_document(b['family_id'], members))
        identity_nodes += 3 + nodes(members)
        pair_bytes = sum(utf8(k) + utf8(i) for k, i in members)
        sort_units += 2 * ceil_log2(len(members) + 1) * pair_bytes
    family_key = compact({'version': 'trial-family-v1', 'instrumentId': target['instrumentId']})
    identity_bytes += utf8(family_key)
    identity_nodes += 3
    for c in target['candidates']:
        split = json.loads(c['identityJson'])
        if reserved:
            bound = split_reservation(split)
            assert utf8(compact(bound)) >= utf8(compact(split)) and nodes(bound) >= nodes(split)
            split = bound
        wrapped = compact({'version': 'trial-split-v1', 'identity': split})
        identity_bytes += utf8(compact(json.loads(c['seedsJson']))) + utf8(target['engineCanonical']) + utf8(wrapped)
        identity_nodes += 2 + nodes(split)
    hash_bytes += identity_bytes
    m, rows = len(target['candidates']), len(events) + len(batches)
    output = 128 + 72 * m
    k = coefficients
    texts = text + compact_bytes + identity_bytes
    fixed = k['row'] * (rows + m + 4)
    return {
        'registryEvents': len(events), 'registryBatches': len(batches), 'targetCandidates': m,
        'retainedTextBytes': text, 'documentCompactBytes': compact_bytes, 'documentNodes': parse_nodes,
        'identityCompactBytes': identity_bytes, 'identityNodes': identity_nodes, 'sortUnits': sort_units,
        'preparedBytes': parse_bytes, 'preparedNodes': parse_nodes, 'expansionBytes': 0, 'expansionNodes': 0,
        'hashBytes': hash_bytes,
        'copyBytes': k['copyText'] * texts + k['node'] * (parse_nodes + identity_nodes) + fixed + output,
        'analysisUnits': k['analysisText'] * texts + k['node'] * (parse_nodes + identity_nodes) + fixed + sort_units,
        'cloneNodes': parse_nodes + 2 * identity_nodes,
        'outputBytes': output,
    }


def target_for(case, projections):
    projection = next(p for p in projections['cases'] if p['id'] == case['projectionCase'])
    engine = compact(json.loads(projection['engineFingerprintJson']))
    assert sha(engine) == json.loads(case['registry']['events'][0]['payload_json'])['engineFingerprintHash']
    for c in case['candidates']:
        assert 'trial-split-v1:' + sha(compact({'version': 'trial-split-v1', 'identity': json.loads(c['identityJson'])})) == c['splitHash']
        assert sha(compact(json.loads(c['seedsJson']))) == c['seedsHash']
    return {'instrumentId': case['market']['instrumentId'], 'engineCanonical': engine,
            'candidates': [{'identityJson': c['identityJson'], 'seedsJson': c['seedsJson']} for c in case['candidates']]}


def unrelated_batch(template, count, request_bytes, family_id, workspace_id, start_seq):
    """One complete native Variant batch of `count` events whose requestId has `request_bytes` ASCII bytes.

    Only lengths matter to the work; hashes are recomputed so the rows are coherent.
    """
    request = 'r' * request_bytes
    events, members = [], []
    for index in range(count):
        payload = dict(template)
        payload.update({'requestId': request, 'candidateIndex': index,
                        'idempotencyKey': f'{workspace_id}:request:{request}:candidate:{index}'})
        text = compact(payload)
        event_id = 'trial-event-v1:' + sha(text)
        events.append({'event_id': event_id, 'family_id': family_id, 'idempotency_key': payload['idempotencyKey'],
                       'kind': 'variant', 'effective': 1, 'payload_json': text, 'origin_registry_id': '1' * 32,
                       'seq': start_seq + index, 'batch_id': None, 'chain': '0' * 64})
        members.append([payload['idempotencyKey'], event_id])
    members.sort()
    batch_id = 'trial-batch-v1:' + sha(batch_document(family_id, members))
    for e in events:
        e['batch_id'] = batch_id
    return events, {'batch_id': batch_id, 'family_id': family_id, 'members_json': compact(members),
                    'origin_registry_id': '1' * 32}


def lever(case, target, template, count):
    """Exact per-requestId-byte and fixed deltas of one unrelated batch of `count` events."""
    registry = instantiate(case['registry'])
    base = measure(registry, target)
    family, workspace = case['market']['familyId'], case['workspace']['workspaceId']
    points = {}
    for request_bytes in [1, 2]:
        r = copy.deepcopy(registry)
        events, batch = unrelated_batch(template, count, request_bytes, family, workspace, len(r['events']) + 1)
        r['events'] += events
        r['batches'].append(batch)
        work = measure(r, target)
        points[request_bytes] = {key: work[key] - base[key] for key in base}
    slope = {key: points[2][key] - points[1][key] for key in base}
    intercept = {key: points[1][key] - slope[key] for key in base}
    return {'events': count, 'deltaAtRequestBytesZero': intercept, 'deltaPerRequestByte': slope}


def boundary_plan(levers, workspace_id):
    """Which ceilings one-event unrelated batches can reach before the copy ceiling.

    The idempotency_key TEXT cell holds at most 4096 bytes, which bounds n. Linear in n,
    so the two ends decide. Unreachable ceilings keep the existing warmup/market levers.
    """
    one = next(l for l in levers if l['events'] == 1)
    longest = 4096 - len(f'{workspace_id}:request::candidate:0')
    plan = []
    for key in ['preparedBytes', 'preparedNodes', 'hashBytes', 'copyBytes', 'analysisUnits', 'cloneNodes', 'outputBytes']:
        ends = [one['deltaAtRequestBytesZero'][key] + n * one['deltaPerRequestByte'][key] for n in [0, longest]]
        copies = [one['deltaAtRequestBytesZero']['copyBytes'] + n * one['deltaPerRequestByte']['copyBytes'] for n in [0, longest]]
        reachable = key == 'copyBytes' or any(e * LIMITS['copyBytes'] > c * LIMITS[key] for e, c in zip(ends, copies))
        plan.append({'quantity': key, 'trialLeverReachesFirst': reachable,
                     'recipe': 'coupled positive plus unrelated batches (coarse) and one existing warmup lever (fine)' if reachable
                     else 'existing warmup/market exact recipe, its lever shortened by the measured trial work of its own genuine capture'})
    return {'longestRequestBytes': longest, 'quantities': plan}


def capacity(case, target, template, coefficients):
    """Indicative trial-only registry capacity: whole 4-event batches like the case's own."""
    registry = instantiate(case['registry'])
    base = measure(registry, target, coefficients, reserved=True)
    r = copy.deepcopy(registry)
    events, batch = unrelated_batch(template, 4, len(json.loads(registry['events'][0]['payload_json'])['requestId']),
                                    case['market']['familyId'], case['workspace']['workspaceId'], 1)
    r['events'] += events
    r['batches'].append(batch)
    step = {key: measure(r, target, coefficients, reserved=True)[key] - base[key]
            for key in ['preparedBytes', 'preparedNodes', 'hashBytes', 'copyBytes', 'analysisUnits', 'cloneNodes']}
    batches = {key: (LIMITS[key] - base[key]) // step[key] for key in step}
    binding = min(batches, key=batches.get)
    return {'perBatchOfFour': step, 'batchesBeforeEachCeiling': batches, 'binding': binding,
            'registryEventsAtBinding': base['registryEvents'] + 4 * batches[binding]}


def main():
    corpus = read(CORPUS)
    projections = read(PROJECTIONS)
    positives, refusals = [], []
    targets = {}
    for case in corpus['cases']:
        target = target_for(case, projections)
        targets[case['id']] = target
        registry = instantiate(case['registry'])
        positives.append({'id': case['id'], 'expected': 'observed', 'trialWork': measure(registry, target),
                          'reservedTrialWork': measure(registry, target, reserved=True),
                          'marketCoefficientComparison': measure(registry, target, MARKET)})
    base_ids = {c['id'] for c in corpus['cases']}
    for refusal in corpus['coherentRefusals']:
        base = refusal['baseCase']
        assert base in base_ids
        registry = instantiate(refusal['registry'])
        refusals.append({'id': refusal['id'], 'targetFrom': base, 'expectedReason': refusal['expected'],
                         'refusesAtStage': REFUSAL_STAGE[refusal['expected']],
                         'afterReservation': True, 'trialWork': measure(registry, targets[base]),
                         'reservedTrialWork': measure(registry, targets[base], reserved=True)})
    first = corpus['cases'][0]
    template = json.loads(first['registry']['events'][0]['payload_json'])
    levers = [lever(first, targets[first['id']], template, k) for k in [1, 2, 3, 4]]
    out = {
        'version': 'original-trial-consumer-v1',
        'baseline': BASELINE,
        'scope': 'Unconsumed design data: the trial consumer\'s exact and reserved work for the coupled corpus v2 captures. No consumer, count, admission, source authority or registry write.',
        'sourceFixtures': [{'path': n, 'lfSha256': lf_sha(FOLDER / n)} for n in [CORPUS, PROJECTIONS]],
        'sourcePins': [{'path': p, 'lfSha256': sha(subprocess.check_output(
            ['git', 'show', BASELINE + ':' + p], cwd=ROOT).replace(b'\r\n', b'\n'))} for p in SOURCE_FILES],
        'registryIdInstantiation': {'rule': 'every registry ID is 32 lower-hex bytes; work depends only on lengths', 'ids': REGISTRY_IDS},
        'limits': LIMITS,
        'coefficients': {'trial': TRIAL, 'marketComparisonOnly': MARKET},
        'stageOrder': STAGES,
        'refusalStages': REFUSAL_STAGE,
        'diagnostic': 'original_trial_invalid',
        'guardTest': {
            'decision': 'maintainer 2026-12-12: audited trial coefficients plus a guard test',
            'splitReservation': 'maintainer 2026-12-13 (option 1): each split identity is reserved at its widest form '
                                '(reservedTrialWork); its built size is checked to stay within it, and the split hash '
                                'bytes must equal the exact trialWork split part',
            'counters': {'hashBytes': 'bytes hashed', 'copyBytes': 'bytes copied into a new String, Vec or Value',
                         'analysisUnits': 'bytes scanned or compared, sort comparisons included',
                         'cloneNodes': 'Value nodes parsed, cloned or constructed', 'outputBytes': 'output bytes written'},
            'atMost': ['copyBytes', 'analysisUnits', 'cloneNodes'],
            'exactly': ['hashBytes outside the split part', 'preparedBytes', 'outputBytes'],
            'splitExactly': 'split hash bytes equal trialWork identity split bytes; reserved split bytes and nodes are at most',
            'over': ['every positive', 'every coherent refusal up to its stage', 'every lever point', 'every boundary recipe'],
            'snapshot': 'measured counts per case are frozen; any change up or down fails until updated on purpose with the at-most checks still holding',
            'mutationControl': 'repeat the payload copy site the smallest number of extra times that passes the reservation on crypto-v3-mixed; the guard must fail',
            'runsIn': 'cargo test --locked (CI), no feature or ignore flag',
        },
        'cases': positives,
        'coherentRefusals': refusals,
        'startRefusals': [{'id': s['id'], 'note': 'the original start writes nothing, so no capture couples and the trial consumer is never reached'}
                          for s in corpus['startRefusals']],
        'boundaryLevers': {'case': first['id'], 'shape': 'one appended complete native Variant batch in the target family, events indexed 0..k-1, requestId of n ASCII r bytes; never a target member',
                           'levers': levers},
        'boundaryPlan': boundary_plan(levers, first['workspace']['workspaceId']),
        'capacity': {'case': first['id'], 'trialCoefficients': capacity(first, targets[first['id']], template, TRIAL),
                     'marketCoefficients': capacity(first, targets[first['id']], template, MARKET)},
    }
    target_path = FOLDER / 'original-trial-consumer-v1.json'
    target_path.write_text(json.dumps(out, indent=2, ensure_ascii=False, allow_nan=False) + '\n', encoding='utf-8', newline='\n')
    print(target_path.stat().st_size, lf_sha(target_path))


if __name__ == '__main__':
    main()

"""Independent stdlib author for the input pinning contract v1 (P13c-4b-3-design).

Reads only source text at the baseline (through git), the committed TypeScript
identity fixture, and the constants frozen by the contract. It never imports or
runs product code, opens a workspace, or uses a consumer as an oracle. It
measures what the pinning stage must hold and hash for given row values, the
dataset-content-v2 preimage, the path policy and the exact/+1 recipes.
"""
from pathlib import Path
import hashlib
import json
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FOLDER = ROOT / 'alpha-factor-forge/fixtures/research'
BASELINE = '6dc93e5f118e1813514c9ef2e31847a6f0c82c03'
SOURCE = 'alpha-factor-forge/src-tauri/src/'
IDENTITY_FIXTURE = 'alpha-factor-forge/src/core/hashing/identity-v2.fixture.json'

# Each pinned source fact: file, a regex whose first group is the value, and the value.
SOURCE_FACTS = [
    ('maxExpectedBars', 'discovery_core/market_foundation.rs', r'pub const MAX_EXPECTED_BARS: usize = ([0-9_]+);', '1_000_000'),
    ('defaultFetchMaxBytes', 'market/http.rs', r'max_bytes: (64 \* 1024 \* 1024),', '64 * 1024 * 1024'),
    ('snapshotSourcesLimit', 'research/confirmation_inputs/source_rows/graph/rows.rs', r'FROM market_snapshot_sources WHERE snapshot_row_id=\?1 ORDER BY provenance_id LIMIT ([0-9]+)', '1025'),
    ('runAttemptsLimit', 'research/confirmation_inputs/source_rows/graph/rows.rs', r'FROM research_attempts WHERE discovery_run_id=\?1 ORDER BY candidate_index, id LIMIT ([0-9]+)', '4097'),
    ('maxTextBytes', 'research/confirmation_inputs/source_rows.rs', r'const MAX_TEXT_BYTES: usize = ([0-9]+);', '4096'),
    ('datasetHashVersion', 'identity.rs', r'pub const DATASET_HASH_VERSION: &str = "([^"]+)";', 'dataset-content-v2'),
    ('fieldMappingVersion', 'identity.rs', r'pub const DATASET_FIELD_MAPPING_VERSION: &str =\s*"([^"]+)";', 'ohlcv(timestamp:i64-ms,open:f64,high:f64,low:f64,close:f64,volume:f64)-v1'),
    ('candidateResultV1', 'research/mod.rs', r'pub const CANDIDATE_RESULT_VERSION: &str = "([^"]+)";', 'candidate-result-v1'),
    ('candidateResultV2', 'research/mod.rs', r'pub const CANDIDATE_RESULT_VERSION_V2: &str = "([^"]+)";', 'candidate-result-v2'),
    ('rawMediaTypes', 'market/provenance.rs', r'pub const RAW_MEDIA_TYPES: \[\(&str, &str\); 4\] = \[\s*(\("application/json", "json"\),\s*\("text/csv", "csv"\),\s*\("application/zip", "zip"\),\s*\("text/plain", "txt"\),)\s*\];', None),
    ('resultExtension', 'research/artifacts.rs', r'const FILE_EXTENSION: &str = "([^"]+)";', 'json'),
    ('marketCoverageCountRange', 'research/confirmation_inputs/source_rows/graph/original_lineage/market/verify.rs', r'\((1\.\.=1_000_000)\)\.contains\(&count\)', '1..=1_000_000'),
]

F = 64 * 1024 * 1024          # per pinned file
J = 256 * 1024 * 1024         # joint pinned bytes
MAX_RAW = 1024
MAX_RESULTS = 4096
MAX_CANDLES = 1_000_000
CANDLE_BYTES = 48
LIMITS = {'fileBytes': F, 'jointPinnedBytes': J, 'rawFiles': MAX_RAW, 'resultArtifacts': MAX_RESULTS,
          'candlesMin': 1, 'candlesMax': MAX_CANDLES, 'candleBytes': CANDLE_BYTES,
          'expectedTimestampsMax': MAX_CANDLES, 'metadataTextBytesEach': 4096}
RAW_EXT = {'application/json': 'json', 'text/csv': 'csv', 'application/zip': 'zip', 'text/plain': 'txt'}
RESULT_KINDS = ['candidate-result-v1', 'candidate-result-v2']
STAGES = ['measure', 'gate', 'candles', 'occupied_support', 'files', 'finish']
REASONS = {
    'pin_row_shape_invalid': 'measure', 'pin_budget_exceeded': 'gate',
    'pin_candles_unavailable': 'candles', 'pin_candle_count_mismatch': 'candles',
    'pin_dataset_hash_mismatch': 'candles', 'pin_occupied_support_mismatch': 'occupied_support',
    'pin_file_unavailable': 'files', 'pin_file_length_mismatch': 'files', 'pin_file_hash_mismatch': 'files',
}
# Observed on main @ 6dc93e5 with a scratch test (never committed): the real
# runner, one candidate (fastMA 1, slowMA 3, priceAboveSlow), trade-dense
# alternating daily candles, ArtifactStore under a temp data dir.
MEASURED_RESULTS = [
    {'candles': 240, 'trades': 92, 'kind': 'candidate-result-v1', 'byteLen': 32736},
    {'candles': 2400, 'trades': 956, 'kind': 'candidate-result-v1', 'byteLen': 205731},
    {'candles': 24000, 'trades': 9596, 'kind': 'candidate-result-v1', 'byteLen': 1883572},
]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def lf_sha(path):
    return sha(Path(path).read_bytes().replace(b'\r\n', b'\n'))


def at_baseline(path):
    return subprocess.check_output(['git', 'show', BASELINE + ':' + path], cwd=ROOT).replace(b'\r\n', b'\n')


def source_facts():
    out = []
    for name, rel, pattern, expected in SOURCE_FACTS:
        text = at_baseline(SOURCE + rel).decode()
        match = re.search(pattern, text)
        assert match, name
        value = match.group(1)
        if expected is not None:
            assert value == expected, (name, value)
        out.append({'fact': name, 'path': SOURCE + rel, 'value': value})
    return out


# ---- dataset-content-v2 preimage -------------------------------------------

def norm(x):
    x = float(x)
    assert x == x and x not in (float('inf'), float('-inf'))
    return 0.0 if x == 0.0 else x


def preimage(meta, candles, mapping):
    rows = sorted(({'t': int(c['timestamp']), 'v': [norm(c[k]) for k in ('open', 'high', 'low', 'close', 'volume')]}
                   for c in candles), key=lambda r: r['t'])
    assert all(a['t'] != b['t'] for a, b in zip(rows, rows[1:]))
    out = bytearray()

    def text(s):
        b = s.encode()
        out.extend(struct.pack('>I', len(b)))
        out.extend(b)
    text(mapping)
    for key in ('exchange', 'symbol', 'interval'):
        text(meta[key])
    out.extend(struct.pack('>q', rows[0]['t']))
    out.extend(struct.pack('>q', rows[-1]['t']))
    out.extend(struct.pack('>I', len(rows)))
    for r in rows:
        out.extend(struct.pack('>q', r['t']))
        for v in r['v']:
            out.extend(struct.pack('>d', v))
    return bytes(out), rows


def dataset_hash(meta, candles, mapping, version):
    encoded, rows = preimage(meta, candles, mapping)
    hashed = version.encode() + b'\x00' + encoded
    return {'encodedBytes': len(encoded), 'hashedBytes': len(hashed),
            'hash': version + ':' + sha(hashed), 'timestamps': [r['t'] for r in rows]}


def preimage_formula(s, n):
    """Bytes hashed for one dataset: version, NUL, mapping, three texts, bounds, count, rows."""
    encoded = (4 + 73) + 3 * 4 + s + 8 + 8 + 4 + CANDLE_BYTES * n
    return {'encodedBytes': encoded, 'hashedBytes': len('dataset-content-v2') + 1 + encoded}


# ---- path policy ------------------------------------------------------------

HEX = re.compile(r'^[0-9a-f]{64}$')


def path_ok(kind, sha256, path, media=None):
    if not HEX.match(sha256):
        return False
    if kind == 'raw':
        ext = RAW_EXT.get(media)
        if ext is None:
            return False
    else:
        if media not in RESULT_KINDS:
            return False
        ext = 'json'
    return path == f'{sha256[:2]}/{sha256}.{ext}'


def path_cases():
    a = 'ab' + 'c' * 62
    b = '0f' + '1' * 62
    cases = [
        ('raw zip', 'raw', a, f'ab/{a}.zip', 'application/zip', True),
        ('raw csv', 'raw', a, f'ab/{a}.csv', 'text/csv', True),
        ('raw json', 'raw', b, f'0f/{b}.json', 'application/json', True),
        ('raw txt', 'raw', b, f'0f/{b}.txt', 'text/plain', True),
        ('result v1', 'result', a, f'ab/{a}.json', 'candidate-result-v1', True),
        ('result v2', 'result', b, f'0f/{b}.json', 'candidate-result-v2', True),
        ('raw media not allowed', 'raw', a, f'ab/{a}.parquet', 'application/x-parquet', False),
        ('result wrong extension', 'result', a, f'ab/{a}.csv', 'candidate-result-v1', False),
        ('result unknown kind', 'result', a, f'ab/{a}.json', 'market-raw-v1', False),
        ('upper-case hex', 'result', a.upper(), f'AB/{a.upper()}.json', 'candidate-result-v1', False),
        ('prefix from another hash', 'result', a, f'0f/{a}.json', 'candidate-result-v1', False),
        ('parent component', 'result', a, f'../{a}.json', 'candidate-result-v1', False),
        ('backslash separator', 'result', a, f'ab\\{a}.json', 'candidate-result-v1', False),
        ('absolute', 'result', a, f'/ab/{a}.json', 'candidate-result-v1', False),
        ('short hash', 'result', a[:63], f'ab/{a[:63]}.json', 'candidate-result-v1', False),
    ]
    out = []
    for name, kind, digest, path, media, expected in cases:
        assert path_ok(kind, digest, path, media) == expected, name
        out.append({'case': name, 'kind': kind, 'sha256': digest, 'path': path, 'mediaOrKind': media, 'accepted': expected})
    return out


# ---- budget -----------------------------------------------------------------

def measure(files, n, s):
    """files: list of (path, sha, byte_len) row bindings, possibly repeating a path."""
    seen = {}
    for path, digest, length in files:
        if path in seen and seen[path] != (digest, length):
            return {'refusal': 'pin_row_shape_invalid'}
        seen[path] = (digest, length)
    file_bytes = sum(length for _, length in seen.values())
    pinned = file_bytes + CANDLE_BYTES * n
    pre = preimage_formula(s, n)
    hashed = file_bytes + pre['hashedBytes']
    transient = reserved_transient(n)
    result = {'distinctFiles': len(seen), 'fileBytes': file_bytes, 'candleBytes': CANDLE_BYTES * n,
              'pinnedBytes': pinned, 'hashBytes': hashed, 'reservedTransientBytes': transient,
              'reservedPeakBytes': pinned + transient}
    if any(length > F for _, length in seen.values()) or pinned > J:
        result['refusal'] = 'pin_budget_exceeded'
    return result


def fake(i, ext='json'):
    d = sha(f'lever-{i}'.encode())
    return (f'{d[:2]}/{d}.{ext}', d, None)


def recipes():
    s = len('binance') + len('BTCUSDT') + len('1h')
    out = []

    def add(name, files, n, expected, note):
        m = measure(files, n, s)
        got = m.get('refusal', 'pinned')
        assert got == expected, (name, got)
        out.append({'recipe': name, 'files': [{'path': p, 'byteLen': l} for p, _, l in files],
                    'candles': n, 'metadataTextBytes': s, 'measured': m, 'expected': expected, 'note': note})

    def files_of(lengths):
        return [(p, d, l) for (p, d, _), l in zip((fake(i) for i in range(len(lengths))), lengths)]

    add('file exact', files_of([F]), 1, 'pinned', 'one file of exactly F bytes')
    add('file one over', files_of([F + 1]), 1, 'pin_budget_exceeded', 'row byte_len F+1 refuses before any open')
    last = J - 3 * F - CANDLE_BYTES * 1
    add('joint exact (n=1)', files_of([F, F, F, last]), 1, 'pinned', 'three F files and one of J-3F-48n bytes; every file within F')
    add('joint one over (n=1)', files_of([F, F, F, last + 1]), 1, 'pin_budget_exceeded', 'the last file one byte longer')
    add('joint exact (n=1000000)', files_of([F, F, F, J - 3 * F - CANDLE_BYTES * MAX_CANDLES]), MAX_CANDLES, 'pinned',
        'the most candles the market consumer admits, with files filling the rest')
    add('joint one over (n=1000000)', files_of([F, F, F, J - 3 * F - CANDLE_BYTES * MAX_CANDLES + 1]), MAX_CANDLES,
        'pin_budget_exceeded', 'the last file one byte longer')
    shared = fake(9, 'json')
    add('shared path charged once', [(shared[0], shared[1], F), (shared[0], shared[1], F), fake(10)[:2] + (F,)], 1, 'pinned',
        'two rows naming the same path are one pinned file; charging both would be 3F')
    add('shared path disagreeing length', [(shared[0], shared[1], 10), (shared[0], shared[1], 11)], 1, 'pin_row_shape_invalid',
        'two rows naming one path with different byte_len')
    add('max candles alone', [], MAX_CANDLES, 'pinned', 'candles alone stay far under J')
    return out, s


SORT_FULL_ALLOC_BYTES = 8_000_000  # std driftsort: scratch is min(len, 8 MB) or half, whichever is more
EXPECTED_GROWTH_PEAK = 8 * (2 ** 19 + 2 ** 20)  # expected bar starts up to 1000000, at their last doubling
SMALL_ALLOCATIONS = 65536


def reserved_transient(n):
    """Tpin (amended 2026-12-20): the measured stages, never summed across them.
    candles: the decoded rows plus the stable sort's scratch inside normalize_dataset_candles
    (the dataset-content-v2 preimage is streamed into the hasher, no buffer).
    occupied_support with matching timestamps: < 88n (expected and the counted vectors at
    their power-of-two capacities, the observed copies, the per-timestamp counts mid-growth).
    occupied_support refused before the audit: the expected bar starts alone."""
    sort = CANDLE_BYTES * max(n - n // 2, min(n, SORT_FULL_ALLOC_BYTES // CANDLE_BYTES))
    return max(CANDLE_BYTES * n + sort, 88 * n, EXPECTED_GROWTH_PEAK) + SMALL_ALLOCATIONS


def joint_room():
    """What J admits at the extremes, for the contract's capacity table."""
    return {
        'maxCandlesPinnedBytes': CANDLE_BYTES * MAX_CANDLES,
        'fullFilesBesideMaxCandles': (J - CANDLE_BYTES * MAX_CANDLES) // F,
        'fullFilesAlone': J // F,
        'roomBesideMaxCandles': J - CANDLE_BYTES * MAX_CANDLES,
        'worstReservedTransient': reserved_transient(MAX_CANDLES),
    }


def measured():
    pts = MEASURED_RESULTS
    slope = (pts[-1]['byteLen'] - pts[1]['byteLen']) / (pts[-1]['trades'] - pts[1]['trades'])
    per_candle = pts[-1]['byteLen'] / pts[-1]['candles']
    return {'observations': pts, 'bytesPerTradeSlope': round(slope, 1),
            'bytesPerCandleDense': round(per_candle, 1),
            'tradesFittingF': int((F - pts[1]['byteLen']) / slope) + pts[1]['trades'],
            'recipe': 'scratch test on main @ 6dc93e5, never committed: DiscoveryRunner with an ArtifactStore under a temp '
                      'data dir, one candidate (fastMA 1, slowMA 3, priceAboveSlow), alternating daily candles'}


def main():
    fixture = json.loads((ROOT / IDENTITY_FIXTURE).read_text(encoding='utf-8-sig'))
    ds = fixture['dataset']
    mapping = 'ohlcv(timestamp:i64-ms,open:f64,high:f64,low:f64,close:f64,volume:f64)-v1'
    got = dataset_hash(ds['meta'], ds['candles'], mapping, 'dataset-content-v2')
    assert got['hash'] == ds['expectedHash'], got
    s = sum(len(ds['meta'][k].encode()) for k in ('exchange', 'symbol', 'interval'))
    assert preimage_formula(s, len(ds['candles'])) == {k: got[k] for k in ('encodedBytes', 'hashedBytes')}
    zero = dict(ds['candles'][0], volume=-0.0)
    zero_pos = dict(ds['candles'][0], volume=0.0)
    neg = dataset_hash(ds['meta'], [zero, ds['candles'][1]], mapping, 'dataset-content-v2')['hash']
    pos = dataset_hash(ds['meta'], [zero_pos, ds['candles'][1]], mapping, 'dataset-content-v2')['hash']
    assert neg == pos
    recipe_list, s_recipe = recipes()
    out = {
        'version': 'original-input-pinning-v1',
        'baseline': BASELINE,
        'scope': 'Unconsumed design data for P13c-4b-3: limits, the dataset-content-v2 preimage, the store path policy, '
                 'stage order and the exact/+1 recipes of the input pinning stage. No pinning code, read or admission.',
        'sourceFacts': source_facts(),
        'sourcePins': [{'path': SOURCE + p, 'lfSha256': sha(at_baseline(SOURCE + p))} for p in sorted({f[1] for f in SOURCE_FACTS} | {
            'discovery_runner/mod.rs', 'db/repositories.rs', 'market/snapshot.rs', 'research/confirmation_inputs/source_rows/graph.rs'})],
        'identityFixture': {'path': IDENTITY_FIXTURE, 'lfSha256': lf_sha(ROOT / IDENTITY_FIXTURE)},
        'limits': LIMITS,
        'decision': 'maintainer 2026-12-15 (option 3): a limit for each kind of input plus one joint limit, numbers measured',
        'stageOrder': STAGES,
        'refusalStages': REASONS,
        'staleReason': 'pin_stale',
        'diagnostic': 'original_input_pin_invalid',
        'datasetPreimage': {
            'formula': 'hashed = 19 + encoded; encoded = 109 + s + 48n, s = UTF-8 bytes of exchange, symbol and interval',
            'identityFixtureCase': {'candles': len(ds['candles']), 'metadataTextBytes': s, **got,
                                    'equalsCommittedExpectedHash': True},
            'negativeZeroNormalized': {'negativeZeroVolumeHash': neg, 'positiveZeroVolumeHash': pos},
        },
        'pathPolicy': path_cases(),
        'recipes': recipe_list,
        'capacity': joint_room(),
        'measuredResultArtifacts': measured(),
    }
    target = FOLDER / 'original-input-pinning-v1.json'
    target.write_text(json.dumps(out, indent=2, ensure_ascii=False, allow_nan=False) + '\n', encoding='utf-8', newline='\n')
    print(target.stat().st_size, lf_sha(target))


if __name__ == '__main__':
    main()

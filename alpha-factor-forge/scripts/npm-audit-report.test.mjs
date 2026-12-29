import assert from 'node:assert/strict';
import test from 'node:test';
import { publish, report, TITLE } from './npm-audit-report.mjs';

const lock = { packages: {
  'node_modules/vite': { version: '6.4.3', dev: true },
  'node_modules/react': { version: '18.3.1' },
} };
const advisory = (id, severity, title) => ({ url: `https://github.com/advisories/${id}`, severity, title });
const finding = (name, severity, via, fixAvailable) => ({ name, severity, via, fixAvailable, nodes: [`node_modules/${name}`] });
const audit = (...found) => ({
  auditReportVersion: 2,
  vulnerabilities: Object.fromEntries(found.map((entry) => [entry.name, entry])),
  metadata: { vulnerabilities: { total: found.length } },
});
const vite = finding('vite', 'critical', [advisory('GHSA-aaaa', 'critical', 'Remote | code\n@someone `x`'), 'esbuild'], { name: 'vite', version: '7.0.0', isSemVerMajor: true });

test('packages that ship come first, and text from the registry cannot add markup', () => {
  const text = report(audit(vite, finding('react', 'low', [advisory('GHSA-bbbb', 'low', 'Small')], false)), lock);
  assert.match(text, /2 affected packages; 1 of them ship/);
  assert.ok(text.indexOf('| `react` | `18.3.1` | low | **yes** | none yet |') < text.indexOf('| `vite` | `6.4.3` | critical | no | `vite 7.0.0` (major) |'));
  assert.ok(text.includes('- critical: `Remote code @someone x` https://github.com/advisories/GHSA-aaaa\n- low: `Small`'));
  assert.equal(report(audit(finding('vite', 'low', [{ ...advisory('', 'low', 'x'), url: 'https://example.com/@someone' }], true)), lock)
    .includes('`https://example.com/@someone`'), true);
});

test('no findings give no report, and a failed audit is an error', () => {
  assert.equal(report(audit(), lock), null);
  assert.throws(() => report({ message: 'request failed', error: { summary: '' } }, lock), /no result: request failed/);
  assert.throws(() => report({ error: { summary: 'needs a lockfile' } }, lock), /no result: needs a lockfile/);
});

/** Records the writes; `open` is what GitHub lists as open. */
function github(open) {
  const writes = [];
  return { writes, api: (method, path, body) => {
    if (method === 'GET') return open;
    writes.push([method, path, body]);
    return { number: 9 };
  } };
}

test('one issue is opened, kept, changed and closed', () => {
  const other = { number: 3, title: 'Something else', body: 'A' };
  const pull = { number: 4, title: TITLE, body: 'A', pull_request: {} };
  const mine = { number: 5, title: TITLE, body: 'A\r\nB' };

  const first = github([other, pull]);
  assert.equal(publish('A\nB', first.api), 'opened #9');
  assert.deepEqual(first.writes, [['POST', 'issues', { title: TITLE, body: 'A\nB' }]]);

  const same = github([other, mine]);
  assert.equal(publish('A\nB', same.api), '#5 is up to date');
  assert.deepEqual(same.writes, []);

  const changed = github([mine]);
  assert.equal(publish('C', changed.api), 'updated #5');
  assert.deepEqual(changed.writes.map(([method, path]) => `${method} ${path}`), ['PATCH issues/5', 'POST issues/5/comments']);
  assert.deepEqual(changed.writes[0][2], { body: 'C' });

  const clean = github([mine]);
  assert.equal(publish(null, clean.api), 'closed #5');
  assert.deepEqual(clean.writes.at(-1), ['PATCH', 'issues/5', { state: 'closed', state_reason: 'completed' }]);
  const nothing = github([other]);
  assert.equal(publish(null, nothing.api), 'no findings');
  assert.deepEqual(nothing.writes, []);
});

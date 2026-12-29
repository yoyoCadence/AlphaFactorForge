// Puts the findings of `npm audit --json` into one GitHub issue: opens it,
// updates it, or closes it when nothing is left. Run weekly by
// .github/workflows/npm-audit.yml, without any installed package.
//
//   node scripts/npm-audit-report.mjs <audit.json>
//
// Needs `gh` with GH_TOKEN, and GITHUB_REPOSITORY. Without the latter it only
// prints the report.

import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { argv, env, stdout } from 'node:process';
import { fileURLToPath } from 'node:url';

export const TITLE = 'npm audit: known vulnerabilities in the dependencies';
const AUTHOR = 'github-actions[bot]';
const SEVERITIES = ['critical', 'high', 'moderate', 'low', 'info'];

/** Text from the registry, as code: it cannot mention anyone or add markup. */
const code = (text) => `\`${String(text).replace(/[`|\s]+/g, ' ').trim()}\``;

/** The issue's text, or null without findings. Throws when the audit failed. */
export function report(audit, lock) {
  if (audit.auditReportVersion !== 2 || typeof audit.metadata?.vulnerabilities?.total !== 'number') {
    throw new Error(`npm audit gave no result: ${audit.message ?? audit.error?.summary ?? 'unknown output'}`);
  }
  const found = Object.values(audit.vulnerabilities);
  if (found.length === 0) return null;
  const ships = ({ nodes }) => nodes.some((path) => lock.packages[path]?.dev !== true);
  const rows = found
    .map((entry) => ({ ...entry, ships: ships(entry), versions: [...new Set(entry.nodes.map((path) => lock.packages[path]?.version ?? '?'))] }))
    .sort((a, b) => Number(b.ships) - Number(a.ships)
      || SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity) || a.name.localeCompare(b.name));
  const advisories = new Map();
  for (const { via } of found) for (const entry of via) if (typeof entry === 'object') advisories.set(entry.url, entry);
  const fix = ({ fixAvailable }) => (fixAvailable === false ? 'none yet'
    : fixAvailable === true ? 'a newer version in range'
      : `${code(`${fixAvailable.name} ${fixAvailable.version}`)}${fixAvailable.isSemVerMajor ? ' (major)' : ''}`);
  return [
    `The weekly audit found ${rows.length} affected package${rows.length === 1 ? '' : 's'}; ${rows.filter((row) => row.ships).length} of them ship with the app.`,
    'Triage them as described in `docs/security-audit-npm.md`. Do not run `npm audit fix`.',
    '',
    '| Package | Installed | Severity | Ships | Fix according to npm |',
    '| --- | --- | --- | --- | --- |',
    ...rows.map((row) => `| ${code(row.name)} | ${row.versions.map(code).join(', ')} | ${row.severity} | ${row.ships ? '**yes**' : 'no'} | ${fix(row)} |`),
    '',
    'Advisories:',
    '',
    ...[...advisories.values()]
      .sort((a, b) => SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity) || a.url.localeCompare(b.url))
      .map(({ url, severity, title }) => `- ${severity}: ${code(title)} ${/^https:\/\/github\.com\/advisories\/[\w-]+$/.test(url) ? url : code(url)}`),
    '',
    'This issue is updated every Monday and closed when nothing is left.',
  ].join('\n');
}

/** Brings the issue in line with the report. `api(method, path, body)` calls GitHub. */
export function publish(body, api) {
  const open = api('GET', `issues?state=open&creator=${encodeURIComponent(AUTHOR)}&per_page=100`)
    .find((issue) => issue.title === TITLE && !issue.pull_request);
  if (body === null) {
    if (!open) return 'no findings';
    api('POST', `issues/${open.number}/comments`, { body: 'The audit finds nothing any more.' });
    api('PATCH', `issues/${open.number}`, { state: 'closed', state_reason: 'completed' });
    return `closed #${open.number}`;
  }
  if (!open) return `opened #${api('POST', 'issues', { title: TITLE, body }).number}`;
  if (open.body?.replace(/\r\n/g, '\n') === body) return `#${open.number} is up to date`;
  api('PATCH', `issues/${open.number}`, { body });
  // An edit notifies nobody.
  api('POST', `issues/${open.number}/comments`, { body: 'The findings have changed; the list above is the current one.' });
  return `updated #${open.number}`;
}

if (argv[1] === fileURLToPath(import.meta.url)) {
  const read = (path) => JSON.parse(readFileSync(path, 'utf8'));
  const body = report(read(argv[2]), read('package-lock.json'));
  stdout.write(`${body ?? 'No findings.'}\n\n`);
  if (env.GITHUB_REPOSITORY) {
    const api = (method, path, data) => JSON.parse(execFileSync('gh', [
      'api', '-X', method, `repos/${env.GITHUB_REPOSITORY}/${path}`, ...(data ? ['--input', '-'] : []),
    ], { encoding: 'utf8', input: data && JSON.stringify(data), stdio: ['pipe', 'pipe', 'inherit'] }));
    stdout.write(`${publish(body, api)}\n`);
  }
}

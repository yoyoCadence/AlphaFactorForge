# SEC-001 — npm dependency audit triage

Audit date: **2026-07-16 (Asia/Taipei)**

## Remediation status — SEC-002

SEC-002 completed the minimum coordinated upgrade on 2026-07-16 without using any form of `npm audit fix`:

- Direct dev tools are exact-pinned to `vite@6.4.3` and `vitest@3.2.6`.
- The resolved graph keeps `@vitejs/plugin-react@4.7.0`, upgrades `esbuild` to `0.25.12`, `@vitest/mocker` to `3.2.6`, and `vite-node` to `3.2.4`, with no invalid peers.
- The remediated `package-lock.json` Git blob is `1d19f2978b10c4e0a18c626044620f212965daab`.
- Both `npm audit --json` and `npm audit --omit=dev --json` report zero findings.
- Typecheck, 196 unit tests, production build, and 25 Playwright E2E tests pass; a short-lived local Vite smoke confirmed that the dev server still listens on loopback only (`::1`).

## Remediation status — 2026-10-04 follow-up (FU-3a, partial)

New advisories after SEC-002 brought `npm audit` back to 6 findings (3 high, 3 moderate), all development dependencies; `npm audit --omit=dev` stayed at 0 (PR #46–#55 acceptance review, H-R1). Handled without any form of `npm audit fix`:

- `npm update postcss nanoid browserslist baseline-browser-mapping` inside the existing ranges of their dependents (`vite@6.4.3` needs `postcss ^8.5.3`, postcss needs `nanoid ^3.3.12`, `@babel/helper-compilation-targets` needs `browserslist ^4.24.0`): postcss 8.5.15 → 8.5.28, nanoid 3.3.15 → 3.3.19, browserslist 4.28.4 → 4.29.3, baseline-browser-mapping 2.10.40 → 2.11.27. browserslist 4.29.3 raises its own minimums, which also moved caniuse-lite, electron-to-chromium, node-releases and update-browserslist-db.
- `package.json` is unchanged; the lockfile diff contains only those eight packages' versions, URLs, integrity hashes and the dependency ranges recorded inside them (reviewed line by line). The resulting `package-lock.json` Git blob is `8ec872663b3dccf91d102d716df7d7146e0c7c25`. Every updated package's `engines` range admits the CI Node 20 line; `npm ls --all` reports no invalid or missing packages.
- `npm audit --json` now reports only `vitest` and `@vitest/mocker` (2 moderate, GHSA-82fw-gwwq-j7x9, fixed in 4.1.11 with no 3.x backport); `npm audit --omit=dev` reports 0. The Vitest major upgrade is a separate task (FU-3b), and a CI step for `npm audit --omit=dev` is FU-3c.
- Typecheck, 1073 unit tests, the production build and 82/82 Playwright tests pass; a fresh Vite dev server still listens on loopback only (`[::1]:5199`, "use --host to expose").
- The prohibition on `npm audit fix` and `npm audit fix --force` stays in force.

## Remediation status — 2026-10-04 follow-up (FU-3b, complete)

- `vitest` 3.2.6 → **4.1.11** (`npm install -D --save-exact vitest@4.1.11`), the lowest release fixing GHSA-82fw-gwwq-j7x9; 3.x has no backport. Vitest 4.1.11 declares `vite ^6 || ^7 || ^8` and Node `^20 || ^22 || >=24`, both met (`vite@6.4.3`, CI Node 20).
- The direct `vite-node@3.2.4` dependency stays: Vitest 4 no longer depends on it, but the 14 `fixtures:*` scripts do. `fixtures:indicators`, `fixtures:backtest` and `fixtures:gate-score` regenerate byte-identical fixtures (no content diff).
- The lockfile changes stay inside Vitest's own tree (all `dev`): the `@vitest/*` packages, chai 6, std-env 4, tinyexec 1, tinyrainbow 3, new obug and `@standard-schema/spec`, and removed tinypool, tinyspy, loupe, deep-eql, check-error, pathval and strip-literal. `vite` and `vite-node` are unchanged; `npm ls --all` is clean.
- `npm audit --json` and `npm audit --omit=dev --json` both report **0** again, so the acceptance gates of this document hold. Typecheck, 1073 unit tests (now on Vitest 4.1.11), the production build and 82/82 Playwright pass; the dev server still listens on loopback only.

## CI guard — 2026-10-04 (FU-3c)

The `typecheck` job now runs `npm audit --omit=dev` after the typecheck. It guards **production dependencies only**: any advisory npm reports for them fails the job, and a registry outage fails it too (rerun; do not skip). devDependencies are not covered by CI and stay triaged by hand under this document — including the ban on `npm audit fix`. A scratch project confirmed the behaviour: a vulnerable production dependency exits 1, a vulnerable devDependency alone exits 0. Periodic full-audit tracking is `SEC-NPM-AUDIT-SCHEDULE-001`, below.

## Weekly report — 2026-12-23 (SEC-NPM-AUDIT-SCHEDULE-001)

`.github/workflows/npm-audit.yml` runs the full `npm audit` every Monday and on demand. It blocks no pull request.

- **Findings** go into one issue, "npm audit: known vulnerabilities in the dependencies": each package with its installed version, whether it ships with the app, the fix that npm names, and the advisories. When the findings change, the issue is edited and gets a comment. When none are left, it is closed.
- **Who acts:** whoever maintains the repository, or an agent asked to. Triage the issue under this document: explicit versions, a reviewed lockfile, no `npm audit fix`, and the acceptance gates at the end.
- **A red run** means that the audit or the report itself failed, for example because the registry was down. Run it again.
- The job installs nothing, so no package code runs beside its permission to write issues.
- GitHub stops scheduled workflows of a public repository after 60 days without activity in it. Turn it on again under Actions.

## Remediation status — 2026-12-22 (SEC-NPM-DEV-001, complete)

`npm audit` had 5 findings again: 1 critical (`vite`), 1 high (`source-map-js`) and 3 moderate (`vitest`, `@vitest/mocker`, `semver`). All are development dependencies, and `npm audit --omit=dev` stayed at 0.

- `vite` 6.4.3 → **6.4.6** and `vitest` 4.1.11 → **4.1.12**, exact-pinned: the lowest releases that fix every advisory. `source-map-js` 1.2.1 → 1.3.0 and `semver` 6.3.1 → 6.3.2 with `npm update`, inside the ranges of their dependents. No form of `npm audit fix` was used.
- The critical advisory (GHSA-p4f5-76q4-ffq7, code execution through the dev server) needs a server that other machines can reach. This project's server listens on loopback only, so it was not exposed unless someone had started it with `--host`.
- Only these packages and Vitest's own `@vitest/*` packages changed in the lockfile. npm also moved `tinyrainbow` to 3.2.1; that was unrelated and was put back.
- Use npm 11 for the lockfile. npm 10 drops the `libc` fields of the optional platform packages.
- Both audits report **0** after a clean install. Typecheck, 1612 unit tests, the production build and 135/135 Playwright tests pass, four `fixtures:*` scripts regenerate identical files, and the dev server listens on `127.0.0.1` only.

The remainder of this document preserves the original SEC-001 evidence and decision trail that led to the remediation.

## Executive summary

The SEC-001 `npm audit --json` snapshot reported **5 affected package nodes**: 3 moderate, 1 high, and 1 critical. All five were development-tool dependencies under Vite or Vitest. `npm audit --omit=dev --json` reported **0 production findings**.

This does not make the findings irrelevant. AlphaFactorForge development runs on Windows and starts a local Vite server, which overlaps with several advisory preconditions. No dependency was changed in SEC-001 because the smallest complete remediation crosses the current Vite 5 and Vitest 2 major-version boundaries.

The SEC-001 recommendation was to classify all five package nodes as **`needs-window`** and handle the coordinated Vite/Vitest upgrade as a separate, fully tested task. SEC-002 has now completed that task. The prohibition on `npm audit fix`, especially `npm audit fix --force`, remains in force for future advisories.

## Reproducible snapshot

| Item | Value |
| --- | --- |
| Repository commit audited | `bbc9d094d351a9d3150f33d42850b73344386a0d` |
| `package-lock.json` Git blob | `c8b8122d3982a9aa69ebae24c9313f5047efc647` |
| Local runtime | Node `v24.14.1`; npm `11.12.1` |
| Full command | `npm audit --json` |
| Full result | 161 dependencies; 3 moderate, 1 high, 1 critical; total 5 |
| Production-only command | `npm audit --omit=dev --json` |
| Production-only result | 7 production dependencies; total 0 |

The snapshot is time-sensitive: npm advisory metadata can change without a lockfile change. Re-run both audit commands before acting on this report.

## Affected package-node classification

The npm total counts affected nodes in the installed dependency graph. A transitive node can inherit a Vite advisory, so this table should not be read as five unrelated runtime vulnerabilities.

| Package node | Path from project | Severity | Production bundle? | Fix signal from audit | Classification |
| --- | --- | --- | --- | --- | --- |
| `vite@5.4.21` | direct `devDependency` | high | No | npm proposes `vite@8.1.5`, a semver-major change | `needs-window` |
| `vitest@2.1.9` | direct `devDependency` | critical | No | npm proposes `vitest@4.1.10`, a semver-major change | `needs-window` |
| `esbuild@0.21.5` | `vite -> esbuild` | moderate | No | Must be raised through a compatible Vite release; do not override it in isolation | `needs-window` |
| `@vitest/mocker@2.1.9` | `vitest -> @vitest/mocker -> vite` | moderate | No | Inherits Vite findings; npm proposes the Vitest major upgrade | `needs-window` |
| `vite-node@2.1.9` | `vitest -> vite-node -> vite` | moderate | No | Inherits Vite findings; npm proposes the Vitest major upgrade | `needs-window` |

Why none are `safe-now`: the current direct ranges are Vite 5 and Vitest 2, while a complete remediation requires coordinated major upgrades. Why none are `accept-risk`: the vulnerable tools are actively used on a Windows developer workstation, and the graph includes high and critical findings even though their strongest network/UI preconditions are absent in the repository configuration.

## Underlying advisories

| Advisory | Package surfaced by npm | Severity | Relevant condition | Patched line |
| --- | --- | --- | --- | --- |
| [GHSA-67mh-4wv8-2f99](https://github.com/advisories/GHSA-67mh-4wv8-2f99) | `esbuild` | moderate | The vulnerable `serve` behavior can expose development-server responses to a malicious website | `esbuild@0.25.0` |
| [GHSA-4w7w-66w2-5vf9](https://github.com/advisories/GHSA-4w7w-66w2-5vf9) | `vite` | moderate | Optimized-dependency source maps can escape the project when the dev server is exposed to the network | Vite `6.4.2`, `7.3.2`, or `8.0.5` |
| [GHSA-v6wh-96g9-6wx3](https://github.com/advisories/GHSA-v6wh-96g9-6wx3) | `vite` | moderate | On Windows, a crafted open-in-editor UNC path can disclose an NTLMv2 hash while the dev server is running | Vite `6.4.3`, `7.3.5`, or `8.0.16` |
| [GHSA-fx2h-pf6j-xcff](https://github.com/advisories/GHSA-fx2h-pf6j-xcff) | `vite` | high | Windows alternate paths can bypass `server.fs.deny` when the dev server is exposed to the network | Vite `6.4.3`, `7.3.5`, or `8.0.16` |
| [GHSA-5xrq-8626-4rwp](https://github.com/advisories/GHSA-5xrq-8626-4rwp) | `vitest` | critical | Vitest UI/API or Browser Mode can read/write files and execute tests, especially on Windows or when network-exposed | Vitest `3.2.6` or `4.1.0` |

The Vite advisory metadata changed recently. Although the npm JSON returned narrower Vite ranges during this audit, the latest reviewed advisories require **Vite 6.4.3** to cover all three Vite findings. The report uses that stricter floor.

## Repository exposure assessment

- `vite`, `vitest`, and all three transitive nodes are marked development-only in `package-lock.json`; the production-only audit is clean.
- `vite.config.ts` does not opt into `server.host`, and Playwright targets `localhost`. The repository therefore does not intentionally expose the Vite server to the LAN.
- The test script is `vitest run`. There is no repository command or configuration enabling Vitest UI, Browser Mode, or a network API host.
- The workstation is Windows. The UNC/NTLM and alternate-path advisories remain relevant whenever the local development server is running, even though the default project workflow removes important exploitation preconditions.
- The project does not call esbuild's `serve` API directly. Its affected version is present transitively through Vite, so it should be remediated through Vite rather than by forcing an unsupported override.

## Remediation decision

### Recommended next task: minimum patched stack

Test a coordinated upgrade to:

- `vite@6.4.3`
- `vitest@3.2.6`
- keep the installed `@vitejs/plugin-react@4.7.0`, whose peer range includes Vite 6

This is the smallest identified combination that covers the reviewed advisory floors: Vite 6.4.3 depends on `esbuild ^0.25.0`, and Vitest 3.2.6 supports Vite 5/6/7 while replacing its affected Vitest internals. Both support the CI Node 20 line. It still crosses two majors and therefore needs the full typecheck, unit, build, and browser E2E gates in a dedicated PR.

The npm automatic proposal (`vite@8.1.5` + `vitest@4.1.10`) is not the first choice for this remediation. Vite 8 would also require upgrading `@vitejs/plugin-react` and verifying a Node version of at least `20.19.0`, increasing the compatibility surface without being necessary to clear these advisory floors.

### Temporary controls until that task merges

- Do not start Vite with `--host` or add `server.host`.
- Do not enable Vitest UI, Browser Mode, or a network API host.
- Stop local dev/test servers after use; while they run on Windows, avoid browsing untrusted sites.
- Do not add dependency overrides for `esbuild`, `vite-node`, or `@vitest/mocker` independently.
- Never run `npm audit fix` or `npm audit fix --force`; apply explicit versions and review the resulting lockfile.

## Upgrade acceptance gates

The follow-up upgrade is complete only when:

1. `npm audit --json` and `npm audit --omit=dev --json` both report zero findings for the new lockfile.
2. `npm run typecheck`, `npm test`, `npm run build`, and `npm run e2e` pass.
3. The Vite dev server still binds only to the intended local interface and Playwright still starts it deterministically.
4. `package.json` and `package-lock.json` contain only the intentional toolchain upgrade; no unrelated package churn is accepted.

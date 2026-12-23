# Handoff: a weekly npm audit that blocks nothing (SEC-NPM-AUDIT-SCHEDULE-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `544b89a`
Status: implemented and verified locally; delivery pending

## Why

CI audits only the npm packages that ship. In December five findings, one of them critical, were in development tools
and nothing had reported them. The maintainer chose a weekly report ([decision 12](2026-12-22-open-decisions-v1.md)).

## What changed

- `.github/workflows/npm-audit.yml` audits all npm dependencies every Monday at 03:37 UTC and on demand.
- `alpha-factor-forge/scripts/npm-audit-report.mjs` keeps the findings in one GitHub issue: it opens the issue, edits
  it and comments when the findings change, and closes it when none are left.
- The `test` job in CI runs the script's tests.
- `docs/security-audit-npm.md` says who acts and what a red run means.

## Decisions

- **An issue instead of a red run.** A red scheduled run looks like a broken workflow and mails only one person. Red
  now means that the audit itself failed.
- **Nothing is installed.** The job may write issues, so no package code runs in it. The audit reads the lockfile.
- **Text from the registry is shown as code**, so an advisory's title cannot mention people or add links.
- npm only. `cargo audit` already runs in full on every pull request.

## Verification

- Three tests cover the report, a failed audit, and opening, keeping, changing and closing the issue.
- The script was run on the project's lockfile from before #304: it reported the five known findings, with
  the versions that fixed them. On today's lockfile it finds nothing and writes nothing.
- The calls to GitHub were checked with a stand-in for `gh`, not against GitHub.

## Risks

- The workflow cannot run before it is on `main`. Start it once by hand under Actions after the merge.
- GitHub stops scheduled workflows of a public repository after 60 days without activity.

## Resolution

<pending>

# Handoff: type-check e2e, scripts and tool configs (TEST-E2E-TYPECHECK-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `96f4d25` (#290)
Status: implemented and verified locally; delivery pending

## What changed

- `tsconfig.tools.json` (new) covers `e2e/`, `scripts/*.ts` and the root `*.config.ts` files
  with the same strict options as `src`, plus Node's types.
- `npm run typecheck` now checks `src` and then the tools, so CI's existing `typecheck` job
  covers both without a workflow change.
- `@types/node` (development only, v20 like CI), approved by the maintainer on 2026-12-22. The
  lockfile gains only it and its one dependency, `undici-types`.
- `tsconfig.json` sets `types: []`. Installing Node's types would otherwise let `src` use
  `process` and similar names, which do not exist in the app's web view. `src` still rejects them.

No existing file had a type error.

## Not covered

`.mjs`, `.cjs` and `.py` scripts are not TypeScript and stay unchecked.

## Verification

- A deliberate type error fails the command in `e2e/` (a spec and a helper), `scripts/`, both
  config files and `src`; `process.env` in `src` still fails.
- `npm ci` works from the edited lockfile.

## Resolution (added when acted on)

<pending>

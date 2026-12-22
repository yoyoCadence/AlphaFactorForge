# Handoff: numeric admission guard (NUMERIC-JSON-002b-1)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2b862ad` (#282)
Design: [`docs/plans/numeric-json-002b-v1.md`](../docs/plans/numeric-json-002b-v1.md) (D1–D3 accepted 2026-12-22; corrections in §9)
Status: delivered by [#284](https://github.com/yoyoCadence/AlphaFactorForge/pull/284)

## What changed

- **`discovery_runner/numeric_admission.rs` (new).** `first_unstorable_number` does the
  runner's exact storage round trip (`serde_json::to_string`, then the default parser) and
  returns the path, value and re-read value of the first number that changed. Floats are
  compared by bits.
- **New runs.** `DiscoveryRunner::start_inner` calls `refuse_unstorable_numbers` after
  parse and enumeration and before any write. All starts pass through it, campaigns
  included; resume does not.
  - The whole config is checked first, so the error names the field the caller wrote, for
    example `discoveryConfig.bases[0].strategy.feePct`.
  - Then each candidate. After the config has passed, a candidate can differ only by a
    computed axis value, so that error says to change the axis's `min` or `step`.
- **Agents (D2).** `strategy.save` refuses such a number. `strategy.validate` reports it
  too, for params and DSL, so validate never approves what save or a start would refuse.
- **Docs.** The config, runner-exec and DSL contracts, and agent API rule B6 (regenerated).

No identity, contract version, schema or stored byte changes.

## Why, and what was found while building it

The guard was designed for long decimals. Testing it against the real runner showed the
problem is wider (design §9):

- **Ordinary fractional sweeps cannot start.** An axis computes `min + i * step`, which
  gives values such as `1.9000000000000001`. On `main`, `slPct 0.5..2 step 0.1` and
  `slPct 1..2 step 0.05` both fail with "strategy identity mismatch". In a probe of 59,400
  axes with 1–3 decimal bounds and 20 values each, 84% had at least one such value.
- **A failed start left orphan strategies.** Candidates are saved one by one, so those
  before the failing one stayed in `strategy_def` (11 and 5 rows in the two cases above).
  The guard runs before any write, so this no longer happens.
- **F7 is real.** With an axis `max` that storage changes, the start succeeds, but the
  paused run can never resume ("input fingerprint changed before resume").

## Verification

- **Rust:** 1273 tests pass (305 library, 963 app, 5 binary), 1 ignored, 0 failed. Nine are
  new, in `discovery_runner/tests/numeric_admission_controls.rs`.
- **Mutants:** all 9 caught: no config check, no candidate check, first candidate only,
  first number only, `==` instead of bits, arrays skipped, guard on resume, and the agent
  check removed for params and for DSL.
- **The guard is the storage check itself:** over 400 random configs it admits a candidate
  exactly when the repository can verify it, and an admitted config re-reads to the same
  candidates. 20,000 decimals of up to 15 significant digits all pass.
- **Other:** clippy reports nothing in the changed files; the headless build passes.
- **Two existing tests changed one literal.** The agent CLI and MCP token tests saved
  `0.0036944444444444438`, which D2 now refuses. They use `0.00369444444444000169`
  instead: the default parser still misreads it, so both tests check the same property.
- No TypeScript changed, so the Vitest and E2E suites were left to CI.

## Risks and limits

- **Ordinary fractional sweeps are still refused**, now early and clearly. That is not
  good enough for the discovery panel, so NUMERIC-SWEEP-001 is the next task.
- A value that is misread once but then stable still runs one ulp away from what
  TypeScript meant (design §3, limits of C).
- A drifting strategy that a person saved on the desktop stays in the library; evaluating
  it is refused with the field named.

## Next

NUMERIC-SWEEP-001: let those sweeps run instead of refusing them. Two leads:

1. **Another decimal spelling of the same number.** If an integer `f` below 2^64 satisfies
   `f / 10^k == v` in binary64, the text `<f>e-<k>` reads as `v` under both the default and
   a correctly rounded parser. Identities hash values, not text, so nothing else changes.
   Measured, it is not enough alone: 18,254 of the 49,815 failing axes in the probe still
   hold a value with no such spelling, `1.9000000000000001` among them.
2. **Let the stored identity pick the reading.** Verify an unmarked definition with the
   default reading first and, only when that does not reproduce its hash, with the
   correctly rounded one. Every existing row passes the first reading, so none is
   reinterpreted. This touches durable identity verification and needs a design first,
   including the other readers of these rows (P13c).

## Resolution (added when acted on)

- 2026-12-22: merged as [#284](https://github.com/yoyoCadence/AlphaFactorForge/pull/284) (head
  `636b6db`, merge `ecab5d3`, workflow 50946034974, seven exact-head jobs all successful, no
  Codex findings). NUMERIC-JSON-002 is closed (D3).
- 2026-12-22: lead 2 above was tried in the real runner and is not enough either. The sweep
  starts, but resume fails with "input fingerprint changed before resume", because the axis
  value is also stored in the attempt fingerprint and re-read with the default parser. The
  [NUMERIC-SWEEP-001 design](../docs/plans/numeric-sweep-001-v1.md) fixes the values at their
  source instead.

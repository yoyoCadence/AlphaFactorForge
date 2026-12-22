# Handoff: fractional sweep values (NUMERIC-SWEEP-001 design)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `ecab5d3` (#284)
Design: [`docs/plans/numeric-sweep-001-v1.md`](../docs/plans/numeric-sweep-001-v1.md)
Status: design delivered by [#286](https://github.com/yoyoCadence/AlphaFactorForge/pull/286); D1–D2 accepted

## Why

A discovery axis computes `min + i * step`, so a fractional sweep gives
`1.9000000000000001` where the user meant `1.9`. Two consequences:

- **Most fractional sweeps cannot start.** 84% of 59,400 ordinary axes hold a value the
  runner's storage changes. Since #284 they are refused clearly, but they still do not run.
- **The maximum is silently skipped.** In 12.8% of 237,600 axes whose `max` is exactly on
  the grid, the computed last value is just above `max`, so it is never tested. For
  example, `0..1.9 step 0.1` stops at 1.8. Nothing reports this today.

## What was ruled out

- **Another decimal spelling of the same number:** 18,254 of the 49,815 failing axes hold a
  value with no such spelling, `1.9000000000000001` among them.
- **Letting the stored identity pick the parser:** tried in the real runner. The sweep
  starts, but a paused run cannot resume, because the attempt fingerprint stores the axis
  value too.
- **Correcting only the unstorable values without a new version:** TypeScript would have to
  imitate serde_json's parser, one axis would mix two rules, and the skipped maximum could
  not be fixed without changing runs that start today.

## Proposal (pending D1–D2)

- **D1:** `discovery-enumeration-v3`. Each axis value is rounded to 15 significant digits
  before the `<= max` check. In the probe every value then equals the decimal the user
  meant, and no maximum is lost.
- **D2:** pin v3 only when its grid differs from the current version's, so integer sweeps,
  runs without axes and agent evaluations stay byte-identical.

## For the P13c owner

P13c accepts only the v1 and v2 enumeration pins, so a v3 run is refused there. It estimates
capacity with `axis_values` before that refusal (`source_rows/selection.rs`), and that
function keeps the old grid. Until v3 is supported, please refuse the pin before the
estimate. No P13c file is changed by this design.

## Verification

Docs only. The probes and the runner experiment were temporary and are not committed;
design §5.1 gives the method.

## Next

The maintainer decides D1–D2 (design §8); then one implementation PR.

## Resolution (added when acted on)

- 2026-12-22: merged as [#286](https://github.com/yoyoCadence/AlphaFactorForge/pull/286) (head
  `e603b7d`, merge `ac707ad`, workflow 50949159686, seven exact-head jobs all successful, no
  Codex findings).
- 2026-12-22: the maintainer accepted D1 and D2 as recommended. Implemented on the same branch;
  see the [implementation handoff](2026-12-22-numeric-sweep-001-v3-v1.md) and design §9.

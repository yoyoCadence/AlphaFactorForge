# Handoff: agent dataset commands with the B2 boundary (AGENT-API-3a)

Date: 2026-12-09
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §2.4 (B2), §3, §4 (AGENT-API-3)
Status: resolved: delivered by #250 (merge `c83b367`) on 2026-12-09

## Summary

Agents can now bring their own data in and read it back without seeing anything that can
ever be Test. They can also run discovery on that data, all through
`alpha-factor-forge-service call`:

- `dataset.import` takes dataset metadata plus candles. The command line computes the
  content hash with the repository's own identity code
  (`identity::normalize_dataset_candles`, `dataset_content_hash`) and hands off to the
  unchanged `import_dataset_with_candles`. That function re-verifies the identity, runs
  the DATA-QUALITY admission before any transaction, and is idempotent by content: the
  same content returns the same dataset id, and conflicting content under one hash is
  refused.
- `dataset.list` lists the datasets with `agentVisibleBars`.
- `dataset.splitPlan` returns the v1 Train/Validation/Test **bar ranges** for an embargo.
  It never returns Test results.
- `dataset.candles` pages candles by bar index, and **only inside the B2 prefix**, page
  size ≤ 5000.

## Scope decision: AGENT-API-3 is split

AGENT-API-3 is split into **3a** (datasets, this slice) and **3b** (market instrument and
snapshot reads, plus `market.fetch` for crypto and TW ETF). 3b needs two things from the
maintainer:

- the market hosts allowed in the agent environment (N1);
- maintainer-committed operator settings, such as the TW ETF
  `corporate_actions_confirmed` attestation and the crypto listing registration, which an
  agent must never write itself.

Neither blocks 3a, and splitting keeps each PR small.

## Decisions taken inside the plan's bounds

- **Host scope.** The data commands run in the command line's own workspace layer (scope
  `host`), as `system.info` does. The dispatcher whitelist, the loopback API, the desktop
  and the TypeScript command mirror stay unchanged; the same Rust repository code is the
  single executor.
- **Explicit idempotency.** The catalog gains a derived `idempotency` field per command:
  `requestId` for dispatcher writes, `content` for `dataset.import`, `none` for reads. The
  generated doc no longer implies that every write takes `--request-id`.
- **B2 rule.** `agentVisibleBars(total) = plan_validation_split(total, 0).test.from`, and 0
  for fewer than 5 bars, which cannot be split. A property test checks every total from 5
  to 400 bars and every legal embargo. Test's start never moves earlier as the embargo
  grows, and Test always ends the series. So the prefix before the embargo-0 Test start is
  never Test under any embargo.
- **Strict payloads.** Payload keys are checked strictly: an unknown key such as a forged
  `datasetHash` is refused.

## Verification (local, Linux container, rustc 1.97.0)

- **New tests (4).**
  - Unit: the B2 property check and the idempotency/B2 catalog tags.
  - In-process:
    - Import, then re-import the reversed order, which gives the same id and hash. A
      changed candle gives a new hash.
    - The B2 page boundary: 192 of 240 bars, the exact last visible bar (191), +1 at bar
      192 returning nothing, and paging.
    - The split plan with an embargo.
    - **`discovery.start` on the agent-imported dataset completes.**
  - Refusals: empty, duplicate timestamp, quality-rule violation, unknown key, missing or
    blank metadata. None writes anything. A missing dataset is `NotFound`; bad paging is
    `Validation`.
- **Real-binary smoke (extended).** `dataset.import --payload-file` with 10 bars reports
  8 visible, and `dataset.candles` returns exactly 8. This passes with and without the
  `desktop` feature.
- **Mutants.** Moving the visible prefix one bar into Test is caught by the boundary and
  property tests. Ignoring the prefix is caught by the boundary test. The file was
  restored byte-for-byte.
- **Suite results.**
  - **Default features.** `cargo test --locked` passes **1196, with 1 ignored**: 297 lib,
    896 bin and 3 smoke.
  - **Clippy.** `cargo clippy --locked --all-targets` shows only the five pre-existing
    warnings.
  - **Headless.** The `--no-default-features` build and smoke pass 3 of 3.
  - **Lockfile and formatting.** `Cargo.lock` is unchanged, and the new code is
    rustfmt-clean.

## Next

AGENT-API-3b covers market reads and `market.fetch`. Before it starts, the maintainer
supplies the N1 host allowance and the operator settings files.

## Resolution (added when acted on)

Delivered by [#250](https://github.com/yoyoCadence/AlphaFactorForge/pull/250):

- head `36ce6d0`, normal merge `c83b367` on 2026-12-09, at the expected head SHA;
- workflow 48211198561 ran all seven exact-head jobs successfully;
- the automated Codex review reported no findings.

The board receipt was recorded by AGENT-API-4.

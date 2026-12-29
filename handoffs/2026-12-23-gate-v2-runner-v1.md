# Handoff: new runs are judged by `gate-v2` (Gate v2 slice S3)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `fbbf4cb`
Status: delivered by #332

## Request to the owner of P13c

**P13c refuses every new run from now on**, because its source reader accepts only the old versions. That is the safe
answer, and this slice does not touch P13c's files. Please add this set in `original_lineage/semantics.rs` (`contracts`
and `check_engine`), as one set that must not be mixed with the old one:

| Config pins | Records |
| --- | --- |
| `gate-v2`, `random-entry-v2` | `validation-record-v3`, `bench-record-v2` |

In a v3 record `contracts` also holds `randomEntry`, and `benchmark.randomEntry` is null exactly when the candidate
closed no Validation trades. The rules are in [`validation-record-contract.md`](../docs/validation-record-contract.md).

## Why

Slice S2 built `random-entry-v2` and `gate-v2`; no run could select them. The reasons and measurements are in the
[design](../docs/plans/gate-v2-v1.md).

## What changed

- **The config decides.** `contracts.gate` and `contracts.randomEntry` are both old or both new; a mixture is refused.
  New configs of the desktop, of campaigns and of agents pin the new pair.
- The four versions that belong together stand in one table in each language: `services/judgeVersions.ts` and
  `discovery_core/judge.rs`.
- **A candidate without trades is stored as rejected**, without a Score, and the run continues.
- Runs that pinned the old pair keep everything: results, record versions, engine fingerprint, and also the failure at a
  candidate without trades. A paused run resumes as it was started.
- 歷史結果 reads both record versions. It says when a candidate had no trades, and it warns at every result of the old
  Gate that the comparison is unreliable for short, two-sided or small-size strategies.
- The trial ledger accepts `random-entry-v2` as a benchmark, with evidence from a real run, as for version 1.
- No database migration.

## One decision that the design did not contain

**Agents cannot start a run with the old Gate** (rule B5: agents cannot tune the Gate). The old pair is weaker for short
strategies, so choosing it would be tuning. An agent that copies an old config gets a refusal that names the new pins.

## Verification

- 1,726 unit tests, 317 library tests, 1,008 program tests, 164 browser tests and the type check pass. The headless
  service builds.
- A run with and without trading candidates completes, and pausing it in the middle gives the same records.
- The fingerprint of an old run is compared with its full text. The old shared fixtures changed only by added cases and
  source hashes.
- Eleven combinations of wrong versions or evidence are refused when a record is stored.
- Sixteen deliberate faults were caught.

## Risks

- **Old results are not judged again.** Everything that passed the old Gate with a short, two-sided or small-size
  strategy should be run again. The app shows a warning but changes nothing.
- An older version of the app labels the new records 舊版紀錄 and does not show their content, and cannot resume a
  run with the new pins.
- Not checked in the packaged desktop app.

## Resolution

Delivered by [#332](https://github.com/yoyoCadence/AlphaFactorForge/pull/332): head `af92a8397541075cd0842e114e523915b683f697`, merge `2213e5415c3a8e68e79c022415ce287c70f55532`, workflow 51379575270.
All jobs passed on that head; Codex did not review it: over its usage limit.

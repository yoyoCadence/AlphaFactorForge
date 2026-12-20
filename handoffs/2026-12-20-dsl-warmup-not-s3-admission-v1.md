# Handoff: new runs refuse v1 DSL documents that use `NOT` (DSL-WARMUP-NOT-001 S3)

Date: 2026-12-20
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/dsl-warmup-not-v1.md`](../docs/plans/dsl-warmup-not-v1.md) §4.3, §9 (D3 accepted 2026-12-19)
Status: locally verified; the delivery PR records CI and merge. This closes the S1–S3 implementation.

## What changed

- **`discovery_core/dsl.rs`: `uses_legacy_negation(dsl)`.** It is true only for a
  `strategy-dsl-v1` document whose entry or exit uses `NOT` at any depth.
- **`discovery_runner/mod.rs`: `refuse_legacy_negation(&config)`.** It is called in
  `start_inner` right after the config parses, before enumeration and before any write.
  - Every new run passes through it: `start`, `start_for_request`, campaign starts, and
    stored campaigns started later.
  - The error names the base and points to v2.
  - Resume re-reads the stored config through its own path, without this check, so a run
    created before the rule continues with its own v1 meaning.
- **Test seam.** `ADMIT_LEGACY_NEGATION_FOR_TESTS`, a `cfg(test)` thread-local, exists only in
  test builds. It creates the kind of v1 run that existed before the rule.
- **Docs.**
  - `docs/strategy-dsl-contract.md` gains an "Admission of new runs" paragraph.
  - The generated `docs/agent-api.md` B6 text tells agents to write v2.
  - Design §9 records where the check lives.

## Verification

- **Rust tests:**
  - `only_v1_documents_that_use_not_carry_the_legacy_negation`: of the v1 fixture's cases,
    only `one-bar-shift-and-trend` is flagged; the same tree as v2 is not; a `NOT` deep
    inside an exit is flagged; a v1 document without `NOT` is not.
  - `new_runs_refuse_v1_dsl_that_uses_not_and_write_nothing`:
    - the refused start leaves `discovery_runs`, `discovery_jobs`, `strategy_def` and
      `research_attempts` empty;
    - the same tree as v2 starts and completes.
  - `a_paused_v1_run_that_uses_not_still_resumes_after_the_rule`:
    - a two-base v1 run with `NOT` is created through the seam and paused after one
      candidate;
    - a fresh start of the same document is refused;
    - the paused run resumes and completes both candidates.
- **Test fixture note.** The first test strategy (exit `NOT(entry)`) closed no trades on the
  fixture candles, so the Random Entry benchmark refused it under both versions. The exit is
  `NOT(fast > slow)`, which trades like the plain cross-down. The two bases differ by
  stop-loss so they do not deduplicate.
- **Mutants.** 5, each applied alone and reverted, and all caught:
  - no admission check;
  - checking only the entry;
  - any version;
  - checking on resume too;
  - no recursion into nested nodes.
- **Formatting.** `rustfmt --check` shows no new diff in the changed files; the remaining
  diffs predate this change.
- **Full suites.** Rust `cargo test --locked`: 303 (1 ignored) + 954 + 5 = 1262 passed.
  - Clippy shows no warning in the changed files. The headless service build passes.
  - No TS source changed.

## Residual risks

- **Requests in flight.** An agent or person whose request was accepted before the rule
  keeps that run; only new starts are refused.
- **P13c confirmation.** Still accepts only the v1 pin until its owner adds v2 (design §9
  request), so v2 runs cannot enter confirmation yet.

## Next

The DSL-WARMUP-NOT-001 implementation is complete. What remains is outside this session's
scope:
- the P13c owner's one-line acceptance of the v2 pin;
- making P15's AI emit v2 when P15 is built.

## Resolution

- **Delivered** by [#278](https://github.com/yoyoCadence/AlphaFactorForge/pull/278): head
  `7889474`, merge `49afb97`.
- **CI.** Workflow 50604592651 ran seven exact-head jobs, all successful.
- **Review.** The automated Codex review had no findings.
- **Board.** DSL-WARMUP-NOT-001 moves to Done in `tasks.md`.

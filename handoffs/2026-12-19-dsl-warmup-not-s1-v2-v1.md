# Handoff: `strategy-dsl-v2`, three-valued DSL evaluation (DSL-WARMUP-NOT-001 S1)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/dsl-warmup-not-v1.md`](../docs/plans/dsl-warmup-not-v1.md) §4.1, §9 (D1–D4 accepted 2026-12-19)
Status: locally verified; the delivery PR records CI and merge

## What changed

- **One evaluator, two meanings** (TS `src/core/strategy-dsl/evaluator.ts`, Rust
  `discovery_core/dsl.rs`).
  - Boolean series are three-valued: `true`, `false`, or unknown (`null` / `None`).
  - A comparison on a non-finite value yields `unknown`. That value is `false` for a v1
    document and real unknown for v2.
  - Logic is Kleene. Only a known-true root fires.
  - With unknown spelled `false`, Kleene logic is exactly v1. `RISING`'s early return and
    the crosses are included, so the legacy path cannot drift. The untouched v1 fixture
    proves it.
- **`strategy-dsl-v2`.** Admitted by both validators (schema, version check). Grammar,
  limits and lookback are unchanged.
- **Config pin** (TS `services/discoveryConfig.ts`, Rust `discovery_core/config.rs`).
  - `contracts.strategyDsl` may be `strategy-dsl-v1` or `-v2`, and every DSL base's
    `dsl.version` must equal it. A mismatch or an unknown pin is refused.
  - The v1 constants are unchanged, so existing configs, campaign authoring and P13c
    fixtures stay byte-for-byte valid.
  - P13c `semantics.rs` was not touched. It still refuses v2 pins (fail-closed) until its
    owner adds v2 (design §9).
- **Fixture.** `fixtures/rs-core/strategy-dsl-v2.json` is authored by
  `scripts/author-strategy-dsl-v2-fixture.py`, an independent three-valued reference that
  shares no code with either evaluator. `--check` re-derives it.
  - Each case pins the v2 signals and the legacy v1 signals of the same tree, so the
    fixture shows exactly which bars changed.
  - Every difference is a warm-up bar or the doji bar where `DIV` divides by zero.
- **Docs.** `docs/strategy-dsl-contract.md` gains an Evaluation section (rule table, P1,
  P2) and the pin rule. Its example now uses v2.

## Amendment to the design (recorded in §4.1)

The design said a cross is unknown when any of its four values is non-finite. That
contradicts D1's Kleene principle and the same table's `RISING` row. The implementation
makes a cross the Kleene `AND` of the previous and current comparisons: a current bar that
cannot cross is `false` even if the previous bar is unknown. The two readings differ only
under `NOT`. v1 is unchanged and P1 still holds.

## Verification

- **Rust tests:**
  - The v1 fixture is unchanged.
  - New:
    - the v2 fixture, as v2 and as v1 (legacy arrays);
    - P1 over the v1 fixture (the one case with `NOT` differs; all others are equal);
    - a seeded random-tree test: P1 on at least 200 admitted NOT-free documents, and the
      P2 complement law on at least 800 pairs, over candles with doji bars;
    - the config pin rules.
- **TS tests:** the same v2 fixture, P1, the version message, and the config pin rules.
  - Typecheck clean.
- **Mutants.** 26, each applied alone and reverted, and all caught: 13 in Rust (R) and
  13 in TS (T).
  - `NOT` maps unknown to true.
  - `AND` lets unknown beat false.
  - `OR` lets unknown beat true.
  - A v2 comparison on `NaN` is false.
  - A missing pair inside a `RISING` window reads as false.
  - The window scan stops at the first unknown. That is `try_fold`, which clippy
    suggested, so the Rust loop is a named `kleene_all` with a comment saying why.
  - `SHIFT` warm-up is false.
  - v1 documents are evaluated as v2, and the reverse.
  - Bar 0 of a cross is false.
  - The root fires on unknown.
  - The config skips the base/pin match.
  - The window scan no longer returns early at a known `false`.
- **Performance (Codex review of `59d0e2b`, P2).** The first head scanned every pair of a
  `RISING`/`FALLING` window even after a pair was already false; the old loop returned
  there.
  - The scan now returns at a known `false` (Kleene `AND` cannot change it) and still
    continues past unknown. This applies to Rust `kleene_all` and TS `kleeneEvery`.
  - Measured: `RISING`/`FALLING` with n = 399 over 250,000 bars went from 614–778 ms to
    54–92 ms in TS.
  - A unit test feeds each helper an input that panics or throws if it is read past a
    known `false`.
  - Two more mutants, removing the early return in each language, are caught.
- **Two test gaps found by mutants.** The first run left the two `RISING` mutants alive.
  Each got a new fixture case: `not-over-rising-with-a-missing-pair` and
  `unknown-does-not-end-the-scan`. A third case name containing "window" was refused by
  the suspicious-token scan (DSL-NAME-FALSEPOS-001), so it was renamed; that bug stays
  out of scope.
- **Full suites.**
  - Rust `cargo test --locked`: 301 lib (1 ignored) + 949 bin + 5 smoke = 1255 passed.
  - TS `npm test`: 1246 passed in 81 files.
  - `npm run typecheck` and `npm run build` pass.
  - The headless service build passes.
- **Lint and format.** Clippy shows no warning in the changed files. `rustfmt --check`
  leaves only the diffs that `main` already had (dsl 1, config 5).
- **Regenerated fixture.** `fixtures/rs-core/runner-config-v1.json` changes only its
  `sourceHashes.discoveryConfig`, regenerated with `npm run fixtures:runner-config`,
  because that fixture pins the TS source hash.

## Residual risks

- **P13c confirmation.** v2 runs are refused there until its owner accepts the v2 pin
  (design §9 request).
- **Code mode.** Still has the bug: that is S2, the `codeLogic` marker, which touches
  identity and is high risk.
- **New runs of v1 documents with `NOT`.** Still admitted: that is S3.

## Next

- S2 (code mode).
- S3 (refuse new runs of v1 documents that contain `NOT`, and make agent/AI output v2).

## Resolution

- **Delivered** by [#275](https://github.com/yoyoCadence/AlphaFactorForge/pull/275): head
  `e882492`, merge `bc5bf66`.
- **CI.** Workflow 50577690247 ran seven exact-head jobs, all successful.
- **Review.** Codex's one finding on `59d0e2b` (P2: the window scan visited every pair
  after a known `false`) was fixed in `d8484bd` and its thread resolved.
- **Branch update.** `main` was merged into the branch once (`e882492`) after the other
  agent's #269; there were no conflicts.

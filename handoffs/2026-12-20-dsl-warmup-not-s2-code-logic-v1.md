# Handoff: code-mode three-valued logic behind `codeLogic` (DSL-WARMUP-NOT-001 S2)

Date: 2026-12-20
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/dsl-warmup-not-v1.md`](../docs/plans/dsl-warmup-not-v1.md) §4.2, §4.3 (D2 accepted 2026-12-19)
Status: locally verified; the delivery PR records CI and merge

## What changed

- **Marker.** `ParamsStrategy.codeLogic?: 'kleene-nan-v1'` (`services/strategy.ts`), present only on
  code-mode strategies. `withMode`:
  - entering code mode marks the strategy (new authoring);
  - leaving code mode drops the marker;
  - staying in code mode keeps the strategy as it is, so a loaded legacy strategy stays
    legacy.

  `withCodeLogic` is the explicit upgrade.
- **Interpreter** (`services/exprInterpreter.ts`). `compileExpression(..., logic)` selects the
  legacy evaluator (unchanged) or a three-valued one, where unknown is `NaN`:
  - comparisons on a non-finite value give `NaN`;
  - `!`, `&&` and `||` follow Kleene logic;
  - a cross is the Kleene AND of the previous and current comparisons;
  - arithmetic carries `NaN`, which covers the hidden negations `(a > b) == 0` and
    `1 - (a > b)`.

  `buildCodeSignals` picks the logic from the strategy's marker.
- **Persistence.**
  - `manualStrategyDefinition` writes the marker exactly as carried in code mode, and never in
    another mode, so params and blocks definitions and hashes are unchanged.
  - `strategyFromDef` restores the marker, and refuses it outside code mode or with an
    unknown value.
  - Rust needs no change: identity hashes the whole document, and preparation returns
    every key.
- **Editor** (`StrategySection.tsx`).
  - Mode tabs go through `withMode`.
  - Code mode shows "三值邏輯" for marked strategies.
  - Legacy strategies get a warning with an explicit "改用三值邏輯" button.
- **Docs.**
  - Design §4.2/§4.3 amendments (below).
  - `STRATEGY_GUIDE.md` rule 4 note.

## Amendments to the design (recorded in §4.2 / §4.3)

1. **Cross rule.** The code-mode cross is the Kleene AND of its two bars, matching S1's DSL
   amendment. The original table said any non-finite value of the four gives unknown.
2. **No silent upgrade on save.** §4.3 said re-saving a legacy code strategy adds the marker.
   But the panel computes a run's result and its identity hash from the same in-memory
   strategy (`BacktestPanel` run → `buildStrategyDef`). Adding the marker only at save time
   would hash a three-valued definition over a legacy-logic result. So the marker lives on
   the strategy, and a legacy strategy is upgraded only through the editor's explicit
   action.

## Verification

- **TS** `src/services/codeLogic.test.ts`, 10 tests:
  - every negation spelling during warm-up;
  - Kleene AND/OR, including false-beats-unknown and true-beats-unknown;
  - division by zero mid-series;
  - cross composition;
  - expressions with no negation and no arithmetic on conditions keep their legacy results;
  - marked vs unmarked signals on real candles (RSI warm-up);
  - the mode helper;
  - the save boundaries (a stray marker on params is not saved; the marked and legacy
    hashes differ);
  - load round trip and refusals;
  - the marked definition JSON and hash literal.
- **Rust cross-check** (`identity/manual_definition/tests.rs`): the same definition JSON
  hashes to the same `strategy-v2` literal (`ccd071ce…`). It is inserted and prepared with
  its marker, and dropping the marker gives a different hash.
- **Parity fixtures regenerated**
  (`npm run fixtures:{benchmarks,gate-score,runner-config,signals-split}`): only the pinned
  `sourceHashes` of `strategy.ts` and `strategySignals.ts` changed (6 lines in 4 files).
  Every pinned signal, benchmark and score value is identical, which is direct evidence that
  legacy code mode and all other modes are unchanged.
- **Mutants.** 14 (C1–C14), each applied alone and reverted, and all caught:
  - interpreter: `!`, comparisons, AND, OR, cross;
  - signal routing, both directions;
  - mode helper: leave, enter, stay;
  - save in every mode, and save dropping the marker;
  - load accepting the marker outside code mode, and load dropping it.

  The mutants in `strategy.ts` and `strategySignals.ts` were re-run without the parity
  tests: they are caught by behavior, not only by source-hash pins.
- **E2E.** `strategy-modes.spec.ts` asserts the three-valued note in code mode.
  - The full Playwright suite passes: 98/98.
  - It was run locally through a temporary config that points at the preinstalled Chromium,
    because the pinned Playwright's browser build is absent in this container. CI uses its
    own.
- **Full suites.**
  - TS `npm test`: 1257 passed; typecheck and build pass.
  - Rust `cargo test --locked`: 302 (1 ignored) + 952 + 5 = 1259 passed.
- **Formatting.** `rustfmt --check` is clean on the changed Rust test file.

## Residual risks

- **Legacy code strategies keep the bug** until a person upgrades them. The editor warns on
  every one.
- **Mixed semantics in comparisons.** A legacy result and its upgraded copy differ on
  warm-up and missing-value bars by design; they are different identities.

## Next

S3: refuse new runs of v1 DSL documents that contain `NOT`, and make agents/AI produce v2.

## Resolution

- **Delivered** by [#277](https://github.com/yoyoCadence/AlphaFactorForge/pull/277): head
  `7ed6303`, merge `52bac22`.
- **CI.** Workflow 50581041020 ran seven exact-head jobs, all successful.
- **Review.** The automated Codex review had no findings.

# Handoff: logical negation over warm-up and missing values (DSL-WARMUP-NOT-001 design)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/dsl-warmup-not-v1.md`](../docs/plans/dsl-warmup-not-v1.md)
Status: design (Mode A, docs only); implementation waits for the maintainer's decisions D1–D4

## Why now

After SCORE-AGENT-001 the board's Next had nothing this session could start. The maintainer
chose this item over unblocking AGENT-API-3b (2026-12-19). The 2026-10-13 review (A3) had
listed it as needing a maintainer decision before P15 lets AI write DSL.

## What the design finds

- **The bug.** Comparisons on `NaN` are `false`. `NOT` (DSL) and `!` (code mode) then turn
  them into `true`, so a signal fires before its indicator exists.
  - Code mode has more ways to negate: comparison results are numbers, so `(a > b) == 0`
    and `1 - (a > b)` negate without any `!`.
- **The bug is locked into the parity fixture.** Case `one-bar-shift-and-trend` in
  `fixtures/rs-core/strategy-dsl-v1.json` expects `entry[0] = true` from
  `NOT(SHIFT(GT(CLOSE, 2), 1))`, on a bar that has no previous bar.
- **Where it lands.**
  - Warm-up bars fall in Train and in walk-forward inner Train.
  - Validation sits after an embargo of at least the maximum lookback, so warm-up `NaN`
    never reaches it. Mid-series `NaN` does: `DIV` by 0, or `ROC` with a zero base such as
    zero volume.
- **Correction to an earlier claim.** I told the maintainer this did not affect agents,
  because `evaluation.run` is params-only. That was wrong: an agent's `discovery.start` and
  `campaign.start` are not under B6 and freeze only gate and score, so agents can run DSL
  discovery today.
- **Key property (P1).** Under Kleene three-valued logic with "signal = value is true",
  mapping unknown to false is a homomorphism for `AND` and `OR`, but not for `NOT`.
  - Consequence: a DSL document without `NOT` gives bit-identical signals under the old and
    new rules. DSL types allow no other way to negate.
  - Only v1 documents that contain `NOT` change.
- **P2.** Under the new rule, `NOT(a > b)` equals `a <= b` on every bar, and De Morgan holds.

## Proposal (pending D1–D4)

- **Semantics.** Kleene three-valued logic: `strategy-dsl-v2`, with the same grammar,
  admission and lookback as v1.
- **Code mode.** Unknown is encoded as `NaN`, behind a code-only `codeLogic` marker that the
  strategy-v2 hash covers. Unmarked code strategies keep the old semantics.
- **Existing results.** Never rewritten or rehashed. The v1 fixture stays as the legacy lock.
- **New runs.** v1 documents containing `NOT` are refused for new runs; other v1 documents
  are accepted (P1). Agents and P15 produce v2.
- **Implementation slices.**
  - S1: DSL v2.
  - S2: the code-mode marker. This is identity code, so high risk.
  - S3: the admission policy.
  - S1 needs P13c's `semantics.rs` to accept v2. That line belongs to the other account's
    agent (D4).

## Verification

Docs only. Each fact in the design §1 was checked against the named sources at `main` @
`b09acc8`:

- TS `evaluator.ts`, Rust `dsl.rs` and `exprInterpreter.ts`, plus `strategySignals.ts`;
- the DSL contract text, and the v1 fixture case and its expectations;
- `execution.rs` (signals over the candle prefix; Train from bar 0) and the embargo
  derivation;
- the indicators `rsi`/`roc`;
- `check_agent_profile` and the B6 list;
- `manualStrategyDefinition.ts` and Rust `identity/manual_definition.rs`;
- P13c `semantics.rs`.

P1 was checked case by case against the v1 rules: comparisons, `CROSS_*`, `SHIFT`, and
`RISING`/`FALLING`, including v1's early return on a non-finite value.

## Next

The maintainer decides D1–D4 (design §8). Then S1, S2 and S3 follow, one PR each, in that
order. S1 waits on D4.

## Resolution (added when acted on)

<pending>

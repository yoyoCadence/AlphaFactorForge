# Handoff: search cost of agent evaluations (SCORE-AGENT-001 implementation)

Date: 2026-12-19
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `c171fee` (#270, the design)
Design: [`docs/plans/score-agent-001-v1.md`](../docs/plans/score-agent-001-v1.md)
Status: delivered (#271); see Resolution

## What changed

- **`runtime/agent_search_cost.rs` (new).** A pure function over one stored score-v1
  breakdown and the dataset's current trial count K. It returns the `search` block
  (`agent-search-cost-v1`):
  - fields: `datasetTrialCount`, `runTestedCombinations`, `dataMiningWeight`, `runPenalty`,
    `searchPenalty`, `scoreAtSearch`;
  - w and cap are read from the breakdown's own `config`;
  - before deriving anything it requires that the breakdown reproduces, bit for bit, its own
    data-mining contribution `w·clamp01(log10(N)/cap)` and its total.
  It never touches score-v1 (`discovery_core/score.rs` is unchanged) and writes nothing.
- **`evaluation.run`.** The result gains `search` beside `trials`. It is `null` when the gate
  fails or the run did not complete. The `agent-evaluation-record-v1` record and its
  `outcomeDigest` are built exactly as before.
- **`evaluation.searchCost {validationRecordId}` (new, read, host).**
  - Returns `{validationRecordId, datasetId, gatePassed, score, search}`, with K read now for
    the record's `datasetHash`.
  - B1 and B7 as for `validation.get`: the record passes the allowlist first.
  - It works for records no run wrote, such as desktop assessments.
  - It refuses when the gate verdict, the `score` column and the breakdown disagree.
- **Catalog and docs.** 33 commands. `docs/agent-api.md` was regenerated and gains a "Search
  cost (non-authoritative)" section. The B1/B7 boundary lists and the doc's B7 sentence name
  the new command. The MCP tool `evaluation_searchCost` comes from the catalog with no
  adapter change.
- **Docs.**
  - Design §3.1 records one amendment (next section).
  - The evaluation contract's R1 points to this work.
  - The design handoff's Resolution records #270.

## Amendment to the design (recorded in §3.1)

The design wrote `scoreAtSearch = score − (searchPenalty − runPenalty)`. In floating point
that can differ by an ulp from what score-v1 itself gives for N = max(N, K). The
implementation instead recomputes the total in score-v1's own order: components from left to
right, minus penalties from left to right, with dataMining replaced. That makes
`scoreAtSearch` bit-identical to score-v1 at N = max(N, K), and to `score` whenever K ≤ N.
The tests check this against the engine itself.

## Verification

- `cargo test --locked`: 297 (lib, 1 ignored) + 949 (bin) + 5 (smoke) = 1251 passed. New:
  - 5 unit tests in `runtime::agent_search_cost`. They use real score-v1 breakdowns from the
    engine, stored as text and read back with the rounded reader, under five configs
    (default, w 0.5, cap 2.5, w 2 with cap 3, w 0).
  - 3 workspace tests in `discovery_runner::tests::agent_search_cost`:
    - a failing gate gives `search: null`, and the record never carries it;
    - read-time K after a second and third evaluation, per dataset, plus a run-less record;
    - refusals and NotFound/Validation inputs, with no record, run or trial created.
- The default gate needs 30 Validation trades, so the fixture candles never pass it. The
  gate-passing cases put a real score-v1 breakdown (w 0.5, cap 3) into the run's own record
  and replay the run by request id, which reads that record again.
- Mutants, each applied alone and reverted; all 8 caught:
  1. K instead of max(N, K);
  2. no clamp;
  3. sign flip;
  4. `search` written into the record;
  5. weight hardcoded to 1;
  6. no data-mining reproduction check;
  7. no total reproduction check;
  8. no column/breakdown agreement check.
- `rustfmt --check`: no diff in the new files or `agent_cli.rs`. The `mod` lists in
  `runtime/mod.rs` and `discovery_runner/tests.rs` were already out of rustfmt order before
  this change, and are left alone.
- Clippy: no new warning. The restated `clamp01` keeps score-v1's literal form under
  `#[allow(clippy::manual_clamp)]`, because `f64::clamp` keeps `-0.0` where score-v1
  returns `0.0`.
- Headless build: `cargo build --locked --no-default-features --bin alpha-factor-forge-service`
  passes.

## Residual risks

- **Read as authoritative.** The only mitigations are naming, the schema description and the
  doc section. Any future use in ranking or promotion needs a new design (design §5).
- **K's scope.** K counts every effective trial in the bound registry on that dataset hash,
  from every workspace and source, desktop discovery included. Deleting the registry resets
  it.
- **One dataset only.** Cross-dataset repetition belongs to confirmation's family count.

## Next

No follow-up is required by this slice. AGENT-API-3b stays blocked on the maintainer's
network and settings decisions. The P13c line stays with the other account's agent.

## Resolution

- **Delivered** by [#271](https://github.com/yoyoCadence/AlphaFactorForge/pull/271): head
  `3d24e26`, merge `86c680d`.
- **CI.** Workflow 50457736340 ran seven exact-head jobs (typecheck, test, build, cargo-check,
  e2e, native-smoke, headless-service), all successful.
- **Review.** The automated Codex review of `3d24e26` had no findings.
- **Board.** `tasks.md` moves SCORE-AGENT-001 to Done.

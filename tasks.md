# AlphaFactorForge Tasks

This is the single active task board for the workspace. The former `task.md` legacy feature map has been merged into this file and should not be recreated as a second task board.

Task lifecycle: **Backlog -> Next -> In Progress -> Done**.

Findings of a review enter the Backlog in the same pull request. The story of a finished task goes into its handoff, not here.

## Current Snapshot

State of `main` on 2026-12-30. Keep this section short: replace what is no longer true. Older entries are in
[docs/history](docs/history/tasks-snapshots-until-2026-12-20.md).

- **What works.** The desktop app (`alpha-factor-forge/`) downloads or imports candles, backtests strategies, runs Strategy
  Discovery, judges the candidates on Validation data and keeps the research history. Agents use the same functions with a
  command line or MCP: 37 commands, see [docs/agent-api.md](docs/agent-api.md).
- **Data.** BTC and ETH from Binance serve research campaigns, with confirmed [costs](docs/research-costs-v1.md) and listing
  dates. The TW ETF settings cover 2025 only, too little for the Gate. US ETF costs are not confirmed.
- **Phases.** P00 to P12, P16 and P18 are done, P09 without its test on a real Tiingo account. Of P14, backup and restore are
  done. In work is P13, the evidence for confirming a strategy, now at P13c-4b-4a. No strategy can be confirmed before P13 is
  done. The table of all phases is in the Backlog.
- **Waits for the maintainer.** A FinMind token for the Taiwan out-of-sample run. A lost
  trial ledger without a backup, and what else is open in P14 ([handoff](handoffs/2026-12-24-workspace-backup-design-v1.md)).
- **Tests.** Rust: 1,049 backend, 368 library, 7 with the real program. TypeScript: 1,741 unit, 167 in the browser. Every pull
  request runs 14 jobs, described in [ci.yml](.github/workflows/ci.yml).
- **Not verified.** The packaged app, and most changes since 2026-12-20 on Windows.
- **Where else to look.** Architecture: `STRATEGY_DISCOVERY.md` and `README.md`. The old browser prototype
  `AlphaFactorForge.dc.html` shows what the UI is modelled on. Earlier history: `HISTORY.md` and `CONVERSATION_HISTORY.md`.

## Next

- **Maintainer decisions of 2026-12-23** — every recommendation in the [decision list](handoffs/2026-12-22-open-decisions-v1.md) is accepted. One PR per line, in this order:
  1. [x] **EXECUTION-TIMING-DECISION-001** — new strategies fill at the next bar's open.
  2. [x] **UX-LAYOUT-001** — the wheel scrolls the page; Ctrl or Cmd with the wheel zooms the chart.
  3. [x] **INTERVAL-CONTRACT-001** and **METRIC-ANNUALIZATION-001** — refuse unknown intervals; keep counting bars.
  4. [x] **FONT-OFFLINE-001** — ship the fonts with the app.
  5. [x] **SEC-NPM-AUDIT-SCHEDULE-001** — a weekly audit that reports and blocks nothing.
  6. [x] **PARITY-003** — hide strategies; the migration also does **DB-CANDLE-INDEX-001**.
  7. [x] **DECISION-ZERO-TRADE-001**, **BENCH-RANDOM-CONTRACT-001** and **TRADE-REASON-001** — see the [design](docs/plans/gate-v2-v1.md):
     - [x] Design. A simulation found a larger hole than the board item: a candidate that enters at random passes the random benchmark 95% of the time when it goes short in a falling market, and never when it is nearly always in the market. Version 2 compares with the candidate's own trades at other times ([handoff](handoffs/2026-12-23-gate-v2-design-v1.md)). Delivered by [#329](https://github.com/yoyoCadence/AlphaFactorForge/pull/329) (head `9ea7f1a`/merge `213cf79`, workflow 51371665112, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S1: every trade keeps its exit reason, stored, shown and exported; no contract version changes ([handoff](handoffs/2026-12-23-trade-reason-v1.md)). Delivered by [#330](https://github.com/yoyoCadence/AlphaFactorForge/pull/330) (head `fcc1e91`/merge `13f77b3`, workflow 51374549110, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S2: `random-entry-v2` and `gate-v2` in TypeScript and Rust, with a calibration test on this code: candidates that ignore the price pass 5% to 6% of the time in all six situations. No run can select them yet ([handoff](handoffs/2026-12-23-gate-v2-core-v1.md)). Delivered by [#331](https://github.com/yoyoCadence/AlphaFactorForge/pull/331) (head `d452a21`/merge `fbbf4cb`, workflow 51376875297, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S3: new runs use version 2 and store zero-trade candidates as rejected. P13c refuses such runs until its owner adds the new versions, as the handoff asks ([handoff](handoffs/2026-12-23-gate-v2-runner-v1.md)). Delivered by [#332](https://github.com/yoyoCadence/AlphaFactorForge/pull/332) (head `af92a83`/merge `2213e54`, workflow 51379575270, all exact-head jobs successful; Codex did not review it: over its usage limit).
  8. [x] **P18** — shared fill and accounting core, see the [design](docs/plans/execution-kernel-v1.md):
     - [x] Design: a new Rust core that applies one event at a time, next to the frozen `backtest-execution-v1`. It counts in whole units, only goes long at first, and decides an order's size when the order is placed ([handoff](handoffs/2026-12-23-execution-kernel-design-v1.md)). Delivered by [#333](https://github.com/yoyoCadence/AlphaFactorForge/pull/333) (head `76310dd`/merge `274b293`, workflow 51479024273, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S1: exact numbers, costs, and the ledger for buying and selling, checked against an independent script ([handoff](handoffs/2026-12-23-execution-kernel-ledger-v1.md)). Nothing uses it yet. Delivered by [#334](https://github.com/yoyoCadence/AlphaFactorForge/pull/334) (head `4297aaa`/merge `cb4acd8`, workflow 51480910351, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S2: orders, time rules, stops, repeated events and checkpoints, equal to the independent script to the byte ([handoff](handoffs/2026-12-23-execution-kernel-events-v1.md)). Delivered by [#335](https://github.com/yoyoCadence/AlphaFactorForge/pull/335) (head `0596b2c`/merge `7c8e3bd`, workflow 51522878109, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S3: dividends and splits, equal to P08's cases apart from named differences ([handoff](handoffs/2026-12-24-execution-kernel-actions-v1.md)). Delivered by [#336](https://github.com/yoyoCadence/AlphaFactorForge/pull/336) (head `cf0f33e`/merge `61e97a9`, workflow 51524662225, all exact-head jobs successful; Codex did not review it: over its usage limit).
     - [x] S4: a driver for historical bars. Same trades as `backtest-execution-v1`; on real hourly bars of 2025 the yearly return differs by at most 0.03 points with 10,000 USDT ([handoff](handoffs/2026-12-24-execution-kernel-history-v1.md)). Delivered by [#337](https://github.com/yoyoCadence/AlphaFactorForge/pull/337) (head `b47dd4f`/merge `d3f6dfc`, workflow 51526450634, all exact-head jobs successful; Codex did not review it: over its usage limit).
  - **CI-RUSTFMT-001** and **DOC-TASKS-ARCHIVE-001** are done. Not now: **PARITY-001**. Waits for a decision: the TW ETF part of **AGENT-API-3b**.
- **P14, first half: backup and restore** (proposed 2026-12-24, started ahead of P13 because all research history is in one file that nothing can back up) — see the [design](docs/plans/workspace-backup-v1.md). One PR per line:
  - [x] Design. Tested on the real program: copying the database file while the app is open gives an empty database, and a workspace without the trial ledger cannot be opened at all, not even to read ([handoff](handoffs/2026-12-24-workspace-backup-design-v1.md)). Delivered by [#340](https://github.com/yoyoCadence/AlphaFactorForge/pull/340) (head `eca25ce`/merge `926834e`, workflow 51573522265, all exact-head jobs successful; Codex did not review it: over its usage limit).
  - [x] S1: `backup --out <new folder>` and `verify-backup --from <folder>` in the headless program. They also work while the app is open ([handoff](handoffs/2026-12-24-workspace-backup-command-v1.md)). Delivered by [#341](https://github.com/yoyoCadence/AlphaFactorForge/pull/341) (head `58ee8e9`/merge `95d93ce`, workflow 51576279521, all exact-head jobs successful; Codex did not review it: over its usage limit).
  - [x] S2: `restore --from <folder>` into a new or empty folder. A lost trial ledger or a new computer is no dead end any more, if there is a backup ([handoff](handoffs/2026-12-24-workspace-restore-v1.md)). Delivered by [#342](https://github.com/yoyoCadence/AlphaFactorForge/pull/342) (head `5e3ce94`/merge `243ca93`, workflow 51578563790, all exact-head jobs successful; Codex did not review it: over its usage limit).
  - [x] S3: the desktop's backup button, and the way out in the message when the trial ledger is lost or outdated ([handoff](handoffs/2026-12-24-workspace-backup-desktop-v1.md)). Delivered by [#343](https://github.com/yoyoCadence/AlphaFactorForge/pull/343) (head `ae7dc05`/merge `a918760`, workflow 51580403516, all exact-head jobs successful; Codex did not review it: over its usage limit).
  - [x] S4: a checked copy of the database before each upgrade; without it there is no upgrade ([handoff](handoffs/2026-12-29-copy-before-upgrade-v1.md)). The maintainer accepted D1 on 2026-12-29. Delivered by [#346](https://github.com/yoyoCadence/AlphaFactorForge/pull/346) (head `288f5c0`/merge `0d5fe2c`, workflow 52471096602, all exact-head jobs successful; Codex reviewed the first head and found one problem, fixed in the second commit).
  - Still open: a lost trial ledger without a backup (D2). It and the other decisions are in the [design's handoff](handoffs/2026-12-24-workspace-backup-design-v1.md).

- [ ] **AGENT-API-1..7 - Agent-callable research API (extends P16)** (2026-12-08): queued per maintainer decision Q1 (no queue jump; clarified 2026-12-08: it waits only for P13c-4b-2c-5b-1, delivered by #247, and P13c children added later queue behind it). One PR per slice, each opened after the previous merges. Slices from [the plan](docs/plans/agent-api-plan-v1.md) §4:
  1. [x] **AGENT-API-1** (done 2026-12-08: [#248](https://github.com/yoyoCadence/AlphaFactorForge/pull/248), head `9b317d4`/merge `e37fa15`, workflow 48065261948 ran seven exact-head jobs including the new `headless-service`, all successful, and the automated Codex review had no findings; [handoff](handoffs/2026-12-08-agent-api-1-gui-free-build-v1.md)) - GUI-free build: `tauri` dependencies behind a default `desktop` feature, conditional `build.rs`, desktop bin `required-features`, a CI Linux job without webkit that builds the service binary with `--locked --no-default-features`. Desktop build, `cargo test` and native smoke unchanged.
  2. [x] **AGENT-API-2** (done 2026-12-09: [#249](https://github.com/yoyoCadence/AlphaFactorForge/pull/249), head `0c33e71`/merge `17218eb`, workflow 48068574249 ran seven exact-head jobs, all successful; both automated-review findings (JSON output on argument errors, catalog never touching a workspace) were fixed in the PR and resolved; [handoff](handoffs/2026-12-08-agent-api-2-agent-cli-v1.md)) - in-process `commands`/`call` subcommands, command catalog (`command-catalog-v1`) with JSON Schemas for the 10 existing commands plus `system.info`/`commands.list`, foreground waiting for long-running commands, generated `docs/agent-api.md` plus drift test, real-binary smoke.
  3. [ ] **AGENT-API-3** (split 2026-12-09):
     - [x] **AGENT-API-3a** (done 2026-12-09: [#250](https://github.com/yoyoCadence/AlphaFactorForge/pull/250), head `36ce6d0`/merge `c83b367`, workflow 48211198561 ran seven exact-head jobs, all successful, and the automated Codex review had no findings; [handoff](handoffs/2026-12-09-agent-api-3a-datasets-v1.md)) - `dataset.import`/`list`/`splitPlan`/`candles` with boundary rule B2.
     - [ ] **AGENT-API-3b** (crypto done; **TW ETF waits for a decision**, see the last line) - market read commands and `market.fetch` for crypto and TW ETF. It needs (1) the N1 market hosts allowed in the agent environment and (2) maintainer-committed operator settings (TW ETF `corporate_actions_confirmed`, crypto listing registration), which an agent must not write itself. While blocked, AGENT-API-4 proceeds; 3b resumes as soon as the inputs exist.
       - 2026-12-22, crypto: `market.instrument.list`, `market.fetch` (BTC and ETH from Binance) and `market.snapshot.list`. It needs neither input to run, only the host in the agent's environment. Left: TW ETF, and data that a campaign accepts; both need the settings of (2). [Handoff](handoffs/2026-12-22-agent-api-3b-crypto-v1.md). Delivered by [#317](https://github.com/yoyoCadence/AlphaFactorForge/pull/317) (head `850c93b`/merge `c311879`, workflow 51173097720, all exact-head jobs successful; the Codex review had no findings).
       - 2026-12-30, crypto data that a campaign accepts: with the costs and listing dates that the maintainer committed in #345, an agent can go from `market.fetch` to a finished campaign. A campaign on this data refuses lower costs. [Handoff](handoffs/2026-12-30-agent-api-3b-campaign-data-v1.md). Delivered by [#349](https://github.com/yoyoCadence/AlphaFactorForge/pull/349) (head `91f41b2`/merge `886ea11`, workflow 52652718904, all exact-head jobs successful; the Codex review of the first head had no findings, and only documents changed after it).
       - Left: TW ETF. The committed settings cover 2025 only, so Validation has 48 daily bars and the Gate wants 30 trades in them. The handoff lists what it would take; the recommendation is not now.
  4. [x] **AGENT-API-4** (done 2026-12-09: [#251](https://github.com/yoyoCadence/AlphaFactorForge/pull/251), head `743c4b2`/merge `a46b258`, workflow 48249599951 ran seven exact-head jobs, all successful; the automated review's rounding finding was fixed in the PR (number tokens kept under the rounded policy, with a regression test and a mutant) and resolved; [handoff](handoffs/2026-12-09-agent-api-4-strategies-v1.md)) - strategies: `strategy.validate`/`save`/`list`/`get` (params/dsl only, lifecycle candidate).
  5. [x] **AGENT-API-5-design** (done 2026-12-09: [#252](https://github.com/yoyoCadence/AlphaFactorForge/pull/252), head `a147031`/merge `b6fe487`, workflow 48252199718 ran seven exact-head jobs, all successful; the automated Codex review could not run (usage limit), so the PR had no review findings; [contract](docs/plans/agent-api-evaluation-v1.md), [handoff](handoffs/2026-12-09-agent-api-5-design-v1.md)).
     [x] **AGENT-API-5** (done 2026-12-10: [#253](https://github.com/yoyoCadence/AlphaFactorForge/pull/253), head `5324fa5`/merge `4b948d4`, workflow 48445932556 ran seven exact-head jobs, all successful, and the automated Codex review had no findings; [handoff](handoffs/2026-12-10-agent-api-5-evaluation-v1.md)) - `evaluation.run` (single-candidate runner reuse, own-run outcome, per-dataset trial count, reproducibility record B8 with `--record-out`) plus `validation.list`/`get` (B7 allowlist) and `result.list` (B1). Records are committed under `research-runs/agent/` (N2).
  6. [x] **AGENT-API-6** (split 2026-12-10) - research history, campaign read commands, `report.build`:
     - [x] **AGENT-API-6a** (done 2026-12-10: [#254](https://github.com/yoyoCadence/AlphaFactorForge/pull/254), head `440dea8`/merge `f78b240`, workflow 48483230947 ran seven exact-head jobs, all successful, and the automated Codex review had no findings; [handoff](handoffs/2026-12-10-agent-api-6a-history-campaign-v1.md)) - `research.attempt.list`/`get`, `research.hypothesis.list`, `campaign.list`/`preview`/`admission`, plus the plan's `result.get` (§3 row of slice 5, which the evaluation contract did not include), with fail-closed B1/B7 allowlists.
     - [x] **AGENT-API-6b** (done 2026-12-10: [#255](https://github.com/yoyoCadence/AlphaFactorForge/pull/255), head `653697a`/merge `ef323f5`, workflow 48486965404 ran seven exact-head jobs, all successful; the automated Codex review could not run (usage limit), so the PR had no automated review; [handoff](handoffs/2026-12-10-agent-api-6b-report-v1.md)) - `report.build`: one segment's `agent-report-v1` JSON or trades CSV text from an attempt's immutable result artifact, without writing files (B1, B7, B8). Stored-document reads use correctly rounded numbers.
  7. [x] **AGENT-API-7** (= P16; done 2026-12-10: [#256](https://github.com/yoyoCadence/AlphaFactorForge/pull/256), head `6872bcf`/merge `f0815f9`, workflow 48529265720 ran seven exact-head jobs, all successful; the automated review's `idempotentHint` finding was fixed in the PR and resolved; a live Claude Code or Codex session is still to be run by the maintainer; [design](docs/plans/agent-api-mcp-v1.md), [handoff](handoffs/2026-12-10-agent-api-7-mcp-v1.md)) - MCP stdio adapter generated from the catalog.
  8. [x] **AGENT-API-8** (2026-12-22) - an agent that followed the document got stuck at the second step: six commands had placeholder examples. All 33 examples run now, the payloads have full schemas, and README and AGENTS.md lead to `docs/agent-api.md`. [Handoff](handoffs/2026-12-22-agent-api-8-examples-v1.md). Delivered by [#316](https://github.com/yoyoCadence/AlphaFactorForge/pull/316) (head `74b6904`/merge `e2638cd`, workflow 51169028747, all exact-head jobs successful; the Codex review had no findings).

- [x] **P13c-4b-2c-5b-design-2 - Coupled original vectors and whole trial consumer joint work contract** (queued 2026-12-08 behind AGENT-API-1..7 per Q1; started 2026-12-10 after AGENT-API delivery, with 3b still blocked: a Mode A scope note fixes the verified inputs and carried obligations, and proposes design-2a (coupled corpus) then design-2b (joint work contract), with five source questions to answer before freezing; scope delivered by [#257](https://github.com/yoyoCadence/AlphaFactorForge/pull/257) (head `fac36cd`/merge `662d852`, workflow 48532522945 ran seven exact-head jobs, all successful, and the automated Codex review had no findings). Source answers 2026-12-12: no new graph input is needed. Each attempt's stored `trial_event_id` is the payload hash and binds `requestId`/`idempotencyKey`, and design-2a can be frozen next; [scope](handoffs/2026-12-10-p13c4b2c5b-design2-scope-v1.md). Source answers delivered by [#258](https://github.com/yoyoCadence/AlphaFactorForge/pull/258) (head `4f6bbe6`/merge `31b366e`, seven exact-head jobs all successful, Codex review had no findings). Design-2a coupled corpus frozen locally 2026-12-12: 3 positives and 12 coherent refusals over 10 link checks, 244344 LF bytes. Finding: the market families' `walkForward` disagrees with their campaign `samplePolicy`, so the coupled configs take the policy; [contract](docs/plans/research-original-coupled-trial-corpus-v1.md), [handoff](handoffs/2026-12-12-p13c4b2c5b-design2a-coupled-corpus-v1.md). Producer controls 2026-12-12: v1 positives are refused by the original start, so coupled corpus v2 uses longer market data, one walk-forward policy and holding allowance 0 for the link cases, with allowance 7 kept in one positive and one start refusal; all 4 positives, 12 refusals and the start refusal match the original producers; [contract](docs/plans/research-original-coupled-trial-corpus-v2.md), [handoff](handoffs/2026-12-12-p13c4b2c5b-coupled-producer-controls-v2.md), delivered by [#260](https://github.com/yoyoCadence/AlphaFactorForge/pull/260) (merge `49cb3d0`). Design-2b work contract frozen locally 2026-12-12: 14-stage order, exact trial quantities for every corpus case, audited trial coefficients with a required guard test (maintainer decision); [contract](docs/plans/research-original-trial-consumer-v1.md), [handoff](handoffs/2026-12-12-p13c4b2c5b-design2b-trial-work-contract-v1.md). Design-2b delivered by [#261](https://github.com/yoyoCadence/AlphaFactorForge/pull/261) (merge `a9b9be5`); the trial consumer and its guard by [#262](https://github.com/yoyoCadence/AlphaFactorForge/pull/262) (merge `5b8fc61`) and the §6 exact/+1 runs by [#263](https://github.com/yoyoCadence/AlphaFactorForge/pull/263) (merge `1708c56`), all with seven exact-head jobs successful; done 2026-12-13, [handoff](handoffs/2026-12-13-p13c4b2c5b-trial-consumer-v1.md)): after verified capture delivery, refine the coupled original market+trial corpus with genuine original ledger links, then the single bounded trial consumer's joint preparation/P/P+E/W/C/A/Q/O work contract. The contract consumes `capture_original_trial_rows` with the sealed workspace graph ([capture contract §5](docs/plans/research-original-trial-registry-capture-v1.md#5-meaning-of-success-and-required-later-composition)). Documentation/data first; parent 5b-design stays open.
- [x] **P13c-4b-3 - Immutable input pinning (file, candle, availability) scope note** (queued 2026-12-13 after design-2 delivery): Mode A first. Contract §7 of the [trial consumer contract](docs/plans/research-original-trial-consumer-v1.md#7-implementation-gates) keeps file, candle and availability (4b-3), supported action and cost originals, and the actual-owner and registry final fence (4d) mandatory before any `RegisteredSource`; [source reference observation](docs/plans/research-source-reference-observation-v1.md) names 4b-3 as the separate path/handle/candle/resource pinning slice. A scope note fixes the verified inputs and carried obligations and lists the source questions to answer before freezing a contract. Scope note written 2026-12-13 (main `406e74b`): three byte sources (raw provenance files, attempt result artifacts, candles in the workspace database), none of which any consumer reads today; the supported maxima (1000000 candles, about 48 MB of hash input; 64 MiB per raw file; 1024 files per snapshot) exceed the composed consumer's 32 MiB hash ceiling, so 4b-3 needs its own budget or lower confirmation limits (maintainer decision at contract time); proposed split 4b-3-design, 4b-3a bounded pinned file reader, 4b-3b candle pinning, 4b-3c final recheck; seven source questions. [Handoff](handoffs/2026-12-13-p13c4b3-input-pinning-scope-v1.md). Scope delivered by [#265](https://github.com/yoyoCadence/AlphaFactorForge/pull/265) (head `69c2d77`/merge `880589a`, seven exact-head jobs all successful; the automated Codex review could not run, usage limit). Source answers 2026-12-15: pin exactly the graph's captured sets (snapshot sources, attempts' artifacts); read candles in a separate DEFERRED transaction and recompute the dataset hash and coverage from them; rely only on owned buffers (no supported platform pins a file through a handle); the final guard reruns the existing row recheck; legacy dataset hashes are refused; result artifacts are evidence only. One maintainer decision remains: the 4b-3 budget. Answers delivered by [#266](https://github.com/yoyoCadence/AlphaFactorForge/pull/266) (head `a5b66de`/merge `6dc93e5`). Maintainer 2026-12-15: option 3, a limit per input kind plus a joint limit, numbers measured at contract time.
- [x] **P13c-4b-3-design - Input pinning contract and independent fixture** (2026-12-15, Mode A, docs and unconsumed data only): [contract](docs/plans/research-original-input-pinning-v1.md), [handoff](handoffs/2026-12-15-p13c4b3-design-input-pinning-contract-v1.md). Limits: 67108864 bytes per pinned file (the largest fetch cap), 1024 raw files, 4096 result artifacts, 1 to 1000000 candles at 48 bytes, 268435456 joint pinned bytes; result artifacts measured at about 194 bytes per trade. Stage order `measure`, `gate`, `candles`, `occupied_support`, `files`, `finish`; final recheck `pin_stale` belongs to the 4d guard; split 4b-3a file reader, 4b-3b candle pinning, 4b-3c operation and recheck. Fixture: Python author, Node verifier, nine exact/+1 recipes, eleven wrong models. Delivered by [#267](https://github.com/yoyoCadence/AlphaFactorForge/pull/267) (head `5257d2f`/merge `4ae624f`, workflow 49473734578 ran seven exact-head jobs, all successful; Codex had no findings). Amended in 4b-3a: raw files take all four `RAW_MEDIA_TYPES` (`text/plain` was missing), fifteen path cases.
- [x] **P13c-4b-3a - Bounded pinned file reader** (2026-12-16, Mode B per [contract](docs/plans/research-original-input-pinning-v1.md) §3 stages `measure`, `gate`, `files` and §4 files): `source_rows/graph/pinning.rs` measures the captured raw and result rows (path form, one binding per path, charged once), gates the per-file, count and joint limits before any I/O, then reads each distinct file once after a regular-file and open-handle length check, with `read_exact`, an end-of-file read and the hash; all or nothing, one static diagnostic, reasons and counters a cfg(test) tap. No consumer calls it yet. Controls on the four real original families: positives, a path shared by two rows, fourteen refusals each at its stage (two of them a file that grows or shrinks under the reader), `F` and `J` exact/+1 on real result artifacts, five source mutants caught. [Handoff](handoffs/2026-12-16-p13c4b3a-pinned-file-reader-v1.md). Delivered by [#268](https://github.com/yoyoCadence/AlphaFactorForge/pull/268) (head `a46a6d3`/merge `b3bf3d4`, workflow 49699893786 ran seven exact-head jobs, all successful; Codex had no findings at `85a94d0`; the first run failed on Windows in a test hook, fixed in the PR).
- [x] **P13c-4b-3b - Candle pinning** (2026-12-19, Mode B per [contract](docs/plans/research-original-input-pinning-v1.md) §3 stages `candles`, `occupied_support` and §4 candles): `pin_candles` refuses a connection inside a transaction, reads the dataset's candles in one `DEFERRED` transaction with no time-range filter and `LIMIT n+1`, recomputes the `dataset-content-v2` hash with the original `verify_dataset_identity`, then requires the calendar's expected bar starts to be exactly the pinned timestamps and the coverage report to equal the captured one. The verified calendar and instrument window come in as `Support`; wiring them from the market consumer is 4b-3c. Controls on the four real families: positives, ten refusals at their stage, five source mutants caught. One extra normalized copy is held while hashing because `identity.rs` is source-pinned; 4b-3c's scratch guard must count it. [Handoff](handoffs/2026-12-19-p13c4b3b-candle-pinning-v1.md). Delivered by [#269](https://github.com/yoyoCadence/AlphaFactorForge/pull/269) (first head `a1859da`, workflow 50450298087; brought up to date with `main` at head `79ac8c6`, workflow 50559088173, seven exact-head jobs all successful; merge `808ed9b`, merged at Yoyo's word 2026-12-20; Codex had no findings). The extra copy is gone in 4b-3c (preimage streamed).
- [x] **P13c-4b-3c - Pinning operation and final recheck** (2026-12-20, Mode B per [contract](docs/plans/research-original-input-pinning-v1.md) §3 order, §6, §9): `pin_inputs` runs `measure`, `gate`, `candles`, `occupied_support`, `files`, `finish` and returns owned `PinnedInputs` (dataset binding, file bindings with every row naming each path, candles, files); `recheck_pinned` compares them with a rechecked graph (`pin_stale`). The original market consumer now hands over its verified calendar and instrument window (`observe_with_support`). Contract amended: `Tpin` measured on the built stages (it was exceeded from about 300000 candles), preimage streamed into the hasher, buffers moved into `Arc<Vec<_>>` (the 4b-3a `Arc<[u8]>::from` held each file twice). A test-only counting allocator measures scratch; `Wpin` counted where hashed. [Handoff](handoffs/2026-12-20-p13c4b3c-pinning-operation-v1.md). Delivered by [#276](https://github.com/yoyoCadence/AlphaFactorForge/pull/276) (synced head `abbc13d`, workflow 51323447391, thirteen checks successful; merge `6f8698d`, merged at Yoyo's word 2026-12-23; Codex had no findings). The `strategy-dsl-v2` pin request was delivered separately by [#287](https://github.com/yoyoCadence/AlphaFactorForge/pull/287) (merge `8504b72`).
- [ ] **P13c-4b-4 - Action and cost originals scope note** (2026-12-23, Mode A, docs only): the next P13c slice after 4b-3 is not 4d (4c comes first, and parent 4b lacks supported action/cost originals). [Scope note](docs/plans/research-original-action-cost-scope-v1.md): cost and corporate-action "versions" are free-text labels that name no numbers. Options A code-frozen catalog, B stored originals (migration), C narrowest slice of A; recommended A delivered as C first. Maintainer chose A, C first (2026-12-23); `cost-profile-v1` numbers unknown, so existing snapshots stay refused. [Handoff](handoffs/2026-12-23-p13c4-action-cost-scope-v1.md).
- [ ] **P13c-4b-4a - Cost profile catalog contract, slice C** (2026-12-23, Mode A, design only): [contract](docs/plans/research-original-cost-catalog-v1.md). The confirmation record already needs `costProfileId`, `costProfileHash` and `numericCostsHash`; slice C supplies one code-frozen catalog entry for spot crypto, refuses ETFs, corporate-action labels on crypto, `cost-profile-v1` and every unknown label, and checks the run config's cost bits against the admission's. Decision needed: R1 model profile (numbers from the run, recommended) or R2 number profile (numbers fixed in the catalog). Not merged by the agent.






















































- **Acceptance follow-ups (decided 2026-10-04)** — order from [work order v2](handoffs/2026-10-04-acceptance-followups-work-order-v2.md) §3; one PR each, the next opened after the previous merges. They do not reorder the P12 items under In Progress; FU-1 does not block P12e-7b but must land before P13 and before any ledger import/export command.
  1. [x] **FU-1-design** — approved 2026-10-04 (new status code `registry_evidence_rolled_back`; the fence uses the shared event prefix, no empty evidence).
  2. [x] **FU-1** — done 2026-10-04 on `fix/ledger-evidence-rollback` (trial-ledger §23; see Done and [handoff](handoffs/2026-10-04-fu1-ledger-evidence-snapshot-v1.md)).
  3. [x] **FU-4** — done 2026-10-04 on `fix/expr-whitelist-own-property` (own-property whitelist check; see Done).
  4. [x] **FU-5** — done 2026-10-04 on `fix/campaign-preview-async` (async preview, per-instrument DB lock; see Done).
  5. [x] **FU-3a** (PR #146), **FU-3b** (PR #147) and **FU-3c** (2026-10-04 on `ci/npm-audit-production`: CI `npm audit --omit=dev`) — PR046-055-H-R1 closed; see Done.
  6. [x] **FU-2 + FU-8** — done 2026-10-04 on `docs/rust-msrv-and-progress` (Rust minimum points to `Cargo.toml`; README P12 progress; see Done).
  7. [x] **FU-6** (PR #150) and **FU-7** (2026-10-04 on `test/indicator-fixture-edges`: four authored edge cases, Rust test runs every case) — see Done.
  8. [x] **FU-9** — done 2026-10-04, [PR #152](https://github.com/yoyoCadence/AlphaFactorForge/pull/152); per-row validation, raw declarations, preserved history and refused invalid starts; see Done.

- **Project review quick fixes (decided 2026-10-13)** — evidence and reproduction steps in the [review handoff](handoffs/2026-10-13-project-review-v1.md); one PR each, the next opened after the previous merges.
  1. [x] **BUG-SWEEP-BLUR-001 (P2)** — done 2026-10-14 on `fix/number-input-blur-commit` (a blur reports only a changed value; see Done).
  2. [x] **REACT-STYLE-WARN-001 + HELPTIP-SHADOW-001 (P3)** — done 2026-10-14 on `fix/style-shorthand-and-icon-shadow` (whole-shorthand state borders, no shadow on small inline controls; see Done).
  3. [x] **CHART-PRECISION-001 (P3)** — done 2026-10-14 on `fix/chart-price-precision` (decimals from the visible range; see Done).
  4. [x] **METRIC-DISPLAY-001 (P3)** — done 2026-10-14 on `fix/metric-display` (non-finite rendering, short-sample note, UTC labels, typed Gate values; see Done).
  5. [x] **UX-FEEDBACK-001 (P2)** — done 2026-10-14 on `fix/status-message-visibility` (pinned, dismissible, self-clearing status message; see Done).
  6. [x] **APP-STARTUP-ERROR-001 (P2)** — done 2026-10-14 on `fix/startup-error-dialog` (visible startup failure report; see Done). All six quick fixes are complete.

## In Progress

- [x] **P13c-4b-2c-5b-design - Bounded original trial consumer contract**: after verified5a original-producer conformance delivery, refine the single bounded original trial/lineage projection API, complete original batch membership and joint preparation/work/output model. Preserve the sealed market/lineage/warmup reservations and one-preparation guarantees. Explicitly resolve required original registry capture/custody and authenticated-count inputs without caller-created parts/caps/count authority, receipts or unsupported historical-kind exemptions. Documentation/data only before consumer code; no RegisteredSource or current-owner fence. [Original contract](docs/plans/research-original-trial-projections-v1.md#5-required-conformance-and-later-source-boundary). Started2026-11-02 after verified #244 (`394dd10`); first child freezes missing raw registry capture, then capture implementation/controls precede final coupled consumer/work refinement. Parent stays open. [Handoff](handoffs/2026-11-02-p13c4b2c5b1-trial-capture-contract-v1.md). Children complete 2026-12-13: capture (design-1, #245/#247) and the coupled corpus, work contract and bounded consumer (design-2, #257–#263); [handoff](handoffs/2026-12-13-p13c4b2c5b-trial-consumer-v1.md).





























































- **P09 authenticated external acceptance** (2026-09-21): implementation/local verification Done (below), but live Tiingo download, free entitlement and payment coverage still require the operator's token in Windows Credential Manager. User intends to register; native status currently `credential_missing`. Re-run the documented bounded range after setup and append evidence to the P09 handoff.

## Backlog

- **Open decisions** (2026-12-22): 14 questions, answered 2026-12-23: all as recommended (order of work under Next). [Handoff](handoffs/2026-12-22-open-decisions-v1.md).

- **Reversal research** (2026-12-30, the maintainer's request) — [handoff](handoffs/2026-12-30-reversal-factor-research-v1.md), [report](handoffs/research/reversal-v1/REPORT.md).
  - [x] **RESEARCH-REVERSAL-001** — RSV, moving-average deduction, Fibonacci levels, waves and other rules on US stocks and crypto, delisted names included. Nothing passed out of sample.
  - [ ] **RESEARCH-REVERSAL-TW-001** — the one out-of-sample run for Taiwan. The four strategies are frozen. It needs daily prices of all listed companies for 2020-10 to 2026-11, delisted ones included. On 2026-12-30 `www.twse.com.tw` was opened for the cloud and then refused automated requests (HTTP 307, a security page); this is respected, not worked around. FinMind has the same data, delisted companies included, but its limit without an account is counted per address and used up at once in the cloud. Waits for the maintainer's free FinMind token, saved as a network secret for `api.finmindtrade.com`. The change of source needs an amendment before any result is seen.
  - [ ] **ETF-VALIDATION-001** — validate low-frequency ETF strategies on yearly folds and pooled funds instead of the last fifth and 30 trades. [Settled](docs/plans/tw-etf-validation-v1.md) on 2026-12-30, decisions D1 to D8 in §10. Slice V1 is done and [accepted](docs/yearly-validation-core-v1.md) on simulated data, in draft #353 until the independent review ([handoff](handoffs/2026-12-30-yearly-validation-core-v1.md)). V2 to V5 wait for a hypothesis.
  - [ ] **GATE-RANDOM-VOL-001** — `randomEntryPercentile` of `gate-v2` lets through more rules without skill than its 5%: 11 to 16% if they enter after wild days ([numbers](handoffs/research/tw-etf-validation-v1/results.txt), `review.py shift`; simulated, not measured on stored campaigns). The other criteria still apply. A fix changes the Gate, so it needs a new version and the maintainer's decision.
  - [ ] **GATE-PEER-CONTROL-001** — compare a candidate with other instruments on the same day. The random benchmark of Gate v2 moves a candidate's own trades to other times, so it tests timing and not selection. Needs the multi-asset backtest first.



- [x] **E2E-COLD-NAVIGATION-001 — Diagnose first mock-page navigation near the test deadline (P3)** (2026-10-30): local captured-range verification first annualization case times out at30s, other97 pass; unchanged exact-case trace passes with22.99s navigation/61.97ms fill/no page errors, then unchanged full98 passes/no retries. Frontend/E2E/config blobs are unchanged. Collect Vite readiness/navigation timing evidence in a separate bounded task before choosing a test-harness fix; preserve original deadline/assertions and do not reorder current product work. [Evidence](handoffs/2026-10-30-p13c4b2c4c1-captured-range-v1.md#local-verification).
  - 2026-12-22: done. The app is loaded once before the tests, outside their time limit. The slow load itself was not reproduced. [Handoff](handoffs/2026-12-22-e2e-offline-v1.md). Delivered by [#311](https://github.com/yoyoCadence/AlphaFactorForge/pull/311) (head `d21c97c`/merge `386ff26`, workflow 51114508401, all exact-head jobs successful; the Codex review had no findings).

- [x] **CI-HOST-GAP-NOTIFICATION-001 — Assert distinct resnapshot causes instead of a total count (P3)** (2026-10-30): #239 CI attempt1 observed initial5/no-event version7/gap8, all allowed by the existing runtime contract, but host.rs:792 globally limits notifications to two. Gap-once assertion passed; runtime/test blobs equal main. Attempt2 and isolated local single/full Rust pass. Scope a separate test-only semantic assertion/controlled-sequence fix; preserve every production notification and gap-once/no-Done/completed/no-loss checks. Do not reorder current product work. [Evidence](handoffs/2026-10-29-p13c4b2c4c-market-consumer-contract-v1.md#resolution--pr-239-delivery).
  - 2026-12-22: done. The test now requires each notification to have its own cause. [Handoff](handoffs/2026-12-22-host-gap-notification-v1.md). Delivered by [#312](https://github.com/yoyoCadence/AlphaFactorForge/pull/312) (head `575865f`/merge `05ef734`, workflow 51116978117, all exact-head jobs successful; the Codex review had no findings).









- [x] **TEST-WINDOWS-TEMP-ISOLATION-001 — Investigate PID-reused fixture state and cleanup (P3)** (2026-10-24): three campaign/admission and two alpha-transfer cases failed with old counts/Replayed in default TEMP; unchanged source passed all 1011 Rust tests in a unique TEMP/TMP root. Existing PID+counter helpers and deletion before DB-field drop can leave reusable SQLite state on Windows. Reproduce and scope a test-only identity/handle-close/cleanup fix for the three fixture groups; preserve original receipts and production behavior. Separate from P13; do not reorder the current product work. [Evidence](handoffs/2026-10-24-p13c4b2b2a-root-selection-v1.md#full-verification--windows-temp-evidence).
  - 2026-12-22: done. The failures were reproduced: the fixtures removed their directory while its database was open. They now close it first and start from an empty directory. [Handoff](handoffs/2026-12-22-test-temp-isolation-v1.md). Delivered by [#313](https://github.com/yoyoCadence/AlphaFactorForge/pull/313) (head `5e44ee3`/merge `2b3e3f3`, workflow 51119440237, all exact-head jobs successful; the Codex review had no findings).


- [x] **TEST-E2E-FONT-SETTLE-002 — Deterministic font readiness in chart tests (P3)** (observed 2026-10-16): PR #191 final-head CI run `38925249196`, E2E job `117055010997`: pan.spec.ts:21 first attempt hit the existing 30 s wait for `link#afs-fonts[data-e2e-fonts="settled"]` in chartLayout.ts:24; configured retry passed (97 first-pass + 1 flaky, overall job success). Investigate controlled font-request success/error/hang readiness without raising timeout/retry settings or changing chart assertions. Separate test-only slice; preserve current research task order. [PR evidence](https://github.com/yoyoCadence/AlphaFactorForge/pull/191).
  - 2026-12-22: done. The E2E browser can reach only localhost, so the font request fails at once and nothing waits for it. [Handoff](handoffs/2026-12-22-e2e-offline-v1.md). Delivered by [#311](https://github.com/yoyoCadence/AlphaFactorForge/pull/311) (head `d21c97c`/merge `386ff26`, workflow 51114508401, all exact-head jobs successful; the Codex review had no findings).
  - Additional occurrence (2026-10-23): [PR #212](https://github.com/yoyoCadence/AlphaFactorForge/pull/212), run `39893573470`, zoom.spec.ts:27 / chartLayout.ts:24; 97 pass + one internal-retry flake. Same-head E2E-job-only repeat passed 98 (1.3m), no test retry. Source/helper/config/timeouts/assertions unchanged; root cause remains open. [Delivery receipt](handoffs/2026-10-23-p13c4b2a-original-json-v1.md#resolution-pr-212-delivery).


- [ ] **P13c-4 — Integrated final admission and registry-first enqueue**: after P13c-3 storage/transfer; cross-process registration/import/manual-overlap contention, workspace observation/epoch guard, actual-share P12a and all commit-boundary crashes. No protected execution. [Design §5/10](docs/plans/research-confirmation-exposure-recovery-plan-v1.md).
- [ ] **P13c-5 — Dormant execution/sealing/recovery and typed interfaces**: after P13c-4; started/sealed evidence, original-origin recovery, no interrupted re-execution, exact artifact replay, service/Tauri authority. Activation waits for statistical policy and P13c-6 mediation acceptance. [Design §6/9/10](docs/plans/research-confirmation-exposure-recovery-plan-v1.md).
- [ ] **P13c-6 — Managed/manual exposure mediation and native workflow**: after backend gates; raw/chart/Holdout/worker/export bypass audit, manual-read/admission race, legacy unknown state, original-origin restart/history acceptance. Production qualification also needs explicit statistical policy. [Design §4/9/10](docs/plans/research-confirmation-exposure-recovery-plan-v1.md).

- [ ] **PR172-174-NATIVE-ACCEPTANCE — Remaining OS interaction checks** (2026-10-14). Actual metrics-window OS close/reopen and #174 release-dialog OK → exit 1 remain unexecuted because the Windows automation native pipe is unavailable. Real ∞/sample-note/clear/update/listener-reload/window-reuse checks now pass under PR172-NATIVE-METRICS-001; listener reload is not OS close/reopen. [Evidence and checklist](handoffs/2026-10-14-pr169-174-acceptance-review-v1.md).


- [x] **PR146-165-DOC-R1 (P3) — Record PR #165's checked merge in its handoff and current snapshot** — resolved 2026-10-07 under the direct fix request. Appended Resolution, updated Status/PR and feature snapshot with head `8de16ac`, six-green CI run `37475179586`, merge `060f3d6` (2026-10-06); original benchmark/verification preserved. No product change. [Evidence](handoffs/2026-10-07-pr146-165-acceptance-review-v1.md).

- [x] **PR138-R1 (P2) — Bound or stabilize the new candidates' square-free comparison arithmetic** — done 2026-10-03 on the PR branch (see Done). Original entry: before PR #138 merges/P12e-6b runs: prevent unchecked squared-product overflow/underflow from silently changing valid finite-input decisions; check relevant resample/variance/flat-top intermediates, synchronize draft/reference and add large/small exact-scale coverage. Real Rust S1 probe flips rejection after multiplying the same binary-exact series by 2^400; scale 2^-400 makes every resample extreme. Keep v1 unchanged. [Evidence](handoffs/2026-10-03-pr138-candidate-statistics-acceptance-review-v1.md#r1--p2-keep-the-square-free-comparison-valid-over-its-accepted-numeric-domain).
- [x] **PR138-R2 (P2) — Settle and pin S1's constant-series behavior** — done 2026-10-03 on the PR branch (see Done). Original entry: before PR #138 merges/P12e-6b runs: sixteen identical 0.1 returns with L=2/B=799/seed=17 yield extremeCount=0, p=1/800, rejection, contradicting the draft's unconditional p=1/no-rejection claim. Decide an explicit edge policy and synchronize implementation/reference/contract with decimal and dyadic constants; no result-driven epsilon. [Evidence](handoffs/2026-10-03-pr138-candidate-statistics-acceptance-review-v1.md#r2--p2-make-s1s-declared-constant-series-behavior-match-the-implementation).
- [x] **NUMERIC-JSON-001 — Audit JSON float round-trip and durable identity compatibility** — completed 2026-10-04; see Done and [report](docs/numeric-json-identity-audit-v1.md). Original entry: separate follow-up recommended by the PR #138 review, not a dependency change in that PR. Reproduced one-ulp drift for `0.0036944444444444438`, lost f64 round-trip bits and changed canonical identity bytes; product definition JSON is parsed before hashing/verification. Inventory product read/rehash paths, pin Rust/TypeScript round-trip evidence and assess float_roundtrip performance plus existing hash compatibility before proposing a fix. No evidence yet that existing user data is affected. [Scope/evidence](handoffs/2026-10-03-pr138-candidate-statistics-acceptance-review-v1.md#answers-to-the-screenshots-two-questions).
- [x] **NUMERIC-JSON-002 (P2) — Decide versioned JSON numeric policy and legacy identity compatibility** — follow-up from the completed audit. Real verified saves refuse a legal frontend hash for the long decimal; switching the parser globally would invalidate the corresponding legacy backend identity. Design a correctly rounded policy for new versioned documents, explicit legacy verification and additive re-freeze lineage; retain original JSON/hashes/artifacts/trial links. Before code changes, settle policy and compatibility scope in a bounded design slice; include frontend save/DB read, candidate admission/resume, idempotent retry and artifact replay acceptance. No silent global feature flip, rehash or calibration fixture regeneration. [Evidence and proposal](docs/numeric-json-identity-audit-v1.md).
  - 2026-10-07 bounded resolution: NUMERIC-JSON-002a is delivered in merged PR #166 for manual save/load and additive copy lineage. Discovery/admission/resume, idempotent request, dataset and artifact carriers remain open; see [manual compatibility contract](docs/manual-strategy-numeric-policy-v1.md).
  - 2026-12-21: NUMERIC-JSON-002b design (the maintainer picked it; [design](docs/plans/numeric-json-002b-v1.md), [handoff](handoffs/2026-12-21-numeric-json-002b-design-v1.md)).
    - **Two failures confirmed** (temporary tests, not committed):
      - a discovery start with a 17-digit decimal fails with "strategy identity mismatch" and writes nothing;
      - an agent can `strategy.save` a value it can never `evaluation.run`.
    - **Frequency:** the default parser misreads 29% of 17-digit decimals and none of up to 10 digits.
    - **Proposal:** an admission guard on new runs and on agent saves (no identity change); a versioned correctly rounded runner contract is deferred.
    - **Unchanged, by finding:** idempotency, dataset import and artifacts.
    - **Delivered** by [#282](https://github.com/yoyoCadence/AlphaFactorForge/pull/282) (head `f0929b3`, merge `2b862ad`, workflow 50791097515, seven exact-head jobs all successful, no Codex findings).
  - 2026-12-22: the maintainer accepted D1–D3, so this parent closes with NUMERIC-JSON-002b-1 ([handoff](handoffs/2026-12-22-numeric-json-002b1-guard-v1.md)).
    - **What.** A new run refuses any config or candidate number its own storage would change, before any write, naming the field. Agent `strategy.validate` and `strategy.save` do the same. Resume is untouched. No identity, contract version or schema change.
    - **Corrections to the design** (§9): ordinary fractional sweeps fail on `main` too, not only 17-digit decimals; a failed multi-candidate start left orphan `strategy_def` rows; the resume failure is reproduced, no longer derived.
    - **Verification.** 1273 Rust tests pass (1 ignored; +9), all 9 mutants caught, clippy clean in the changed files, headless build passes. Delivered by [#284](https://github.com/yoyoCadence/AlphaFactorForge/pull/284) (head `636b6db`, merge `ecab5d3`, workflow 50946034974, seven exact-head jobs all successful, no Codex findings).
    - Option B (a versioned, correctly rounded runner contract) is not scheduled; NUMERIC-SWEEP-001 comes first and may make it unnecessary.
- [x] **NUMERIC-SWEEP-001 (P2) — Let ordinary fractional sweeps run** (found 2026-12-22 while building NUMERIC-JSON-002b-1; next in the maintainer's continuous cycle). An axis computes `min + i * step`, which gives values such as `1.9000000000000001` that the default parser reads back as a neighbour. `slPct 0.5..2 step 0.1` and `slPct 1..2 step 0.05` therefore cannot start, and in a probe 84% of 59,400 axes with 1–3 decimal bounds and 20 values had at least one such value. Since 002b-1 they are refused with a clear error, but they still do not run.
  - **Also found:** when `max` is exactly on the grid, 12.8% of 237,600 ordinary axes silently skip it (`0..1.9 step 0.1` stops at 1.8), because the computed last value is just above `max`.
  - **Design** ([design](docs/plans/numeric-sweep-001-v1.md), [handoff](handoffs/2026-12-22-numeric-sweep-001-design-v1.md)): a new `discovery-enumeration-v3` rounds each axis value to 15 significant digits before the `<= max` check, pinned only when its grid differs. Two smaller fixes were measured or tried and are not enough. Delivered by [#286](https://github.com/yoyoCadence/AlphaFactorForge/pull/286) (head `e603b7d`, merge `ac707ad`, workflow 50949159686, seven exact-head jobs all successful).
  - **Acceptance.** Those sweeps start, pause, resume and complete, and a `max` on the grid is tested; TypeScript and Rust give the same v3 grid bit for bit; every v1/v2 grid, candidate and hash is unchanged.
  - 2026-12-22: the maintainer accepted D1 and D2; implemented ([handoff](handoffs/2026-12-22-numeric-sweep-001-v3-v1.md)). The acceptance above is met, including a runner test that pauses, restarts and resumes all three failing sweeps.
    - **Corrections to the design** (§9): v3 refuses bounds longer than 15 significant digits; integers are never rounded; a sweep whose skipped maximum was its 65th value is now refused by the limit.
    - **Verification.** 1276 Rust tests (1 ignored) and 1268 TypeScript tests pass, the discovery panel E2E passes, all 21 mutants are caught, clippy is clean in the changed files, headless build passes. Delivered by [#288](https://github.com/yoyoCadence/AlphaFactorForge/pull/288) (head `f485516`, merge `7ac02fd`, workflow 50953665520, seven exact-head jobs all successful, no Codex findings).
    - **Open outside this session:** P13c refuses v3 runs until its owner adds the pin (design §7).

- [x] **PR136-R1 (P2) — Bound the calibration plan's supported-range claim to its tested configurations** — done 2026-10-02 on the PR branch (see Done). Original entry: before PR #136 merges, make plan §7 consistent with §3/§11: the minimum is the lowest supported tested length, and evidence covers only the declared lengths/coefficient values, generator, family shape, bootstrap count and frozen block rule. Do not claim all larger lengths, intermediate coefficients or arbitrary light-tailed processes without separately declared justification. No matrix expansion or simulation run is requested by this fix. See [acceptance handoff R1](handoffs/2026-10-02-pr136-recalibration-plan-acceptance-review-v1.md#r1--p2-keep-the-supported-range-within-the-declared-calibration-grid).

- [x] **PR135-R1 (P2) — Align AR(1) warm-up and its supported coefficient domain** — done 2026-10-02 on the PR branch (see Done). Original entry: Make the fixed warm-up's stationarity claim/domain valid, or introduce a declared bounded warm-up/initialization rule; add high-coefficient boundary coverage and synchronize the reference. Preserve the original phi=0/0.3 declarations/results and P12e-FINDING-1. See [acceptance handoff R1](handoffs/2026-10-02-pr135-noise-simulation-acceptance-review-v1.md#r1--p2-暖機-64-根不足以保證所有允許係數的平穩狀態).
- [x] **PR135-R2 (P2) — Keep failed host startup under cleanup control after deadline plus grace** — done 2026-10-02 on the PR branch (see Done). Original entry: A delayed real service must not survive an already-failed startup wait and acquire the workspace; retain controlled cleanup or isolate the test service in a terminable process. Verify no endpoint/service/lease remains, preserve production timeouts, and keep the original timeout diagnostic. See [acceptance handoff R2](handoffs/2026-10-02-pr135-noise-simulation-acceptance-review-v1.md#r2--p2-等待與寬限都逾時後服務仍被留在背景).

- [x] **CI-HOST-STARTUP-001 — Diagnose and stabilize the host-test service startup wait** — done 2026-10-02 on `feat/p12e3-noise-simulation` (the maintainer asked for it to ship in the P12e-3 PR rather than a separate one); see Done. Original entry: (2026-10-02, separate follow-up proposed by PR #134 re-review). Scope: the shared `wait_for_published` test helper and its service-thread harness; expose early service errors and startup-stage timings, retain a finite configurable test-only wait, and clean up failed startups. Use the evidence to select the deadline or test concurrency; preserve production timeouts and do not hide failures with retries. Acceptance: failures report the startup cause, and the three reproduced timeout tests pass with the full backend suite. Evidence: [re-review Resolution](handoffs/2026-10-01-pr134-alpha-allocation-acceptance-review-v1.md#separate-ci-follow-up--does-not-block-pr-134). Not started; existing product task order is unchanged.

### Project review follow-ups (2026-10-13)

Evidence, reproduction steps and options: [review handoff](handoffs/2026-10-13-project-review-v1.md). Separate tasks; the existing product task order is unchanged. *decision* marks an item that needs a maintainer decision before any code. The `FEAT-*` entries are bounded themes, not one-session tasks: split each into one-session sub-items before it moves to Next (AGENTS.md §9).

Correctness and contracts:

- [x] **DSL-WARMUP-NOT-001 (P2, decision)** — `NOT` / `!` turns a warm-up comparison (false because an operand is NaN) into true, so a signal fires before its indicator exists. Code mode and `strategy-dsl-v1`, TypeScript and Rust alike. Needs a versioned evaluation rule before P15. → moved to Next 2026-12-19; delivered 2026-12-20 by #273/#274/#275/#277/#278 (see Done).
- [x] **TRADE-REASON-001 (P3, decision; done 2026-12-23 as slice S1 of the [Gate v2 design](docs/plans/gate-v2-v1.md))** — the engine computes the exit reason and drops it; `trades.reason` and the explorer's column stay empty. Adding it changes the trade shape and the parity fixtures.
- [x] **DSL-NAME-FALSEPOS-001 (P3, decision)** — the suspicious-token scan covers the DSL `name`, so a name containing `window`, `process`, `import` or `document` is rejected. → fixed 2026-12-20 at the maintainer's request, delivered by [#280](https://github.com/yoyoCadence/AlphaFactorForge/pull/280) (head `936b52d`, merge `8f9cf3b`, workflow 50633684332, seven exact-head jobs all successful; Codex's P2 clone finding fixed in the PR) ([handoff](handoffs/2026-12-20-dsl-name-scan-v1.md)): `name` is scanned with code-shaped tokens only, each containing a general token, so admission only widens; a shared TS/Rust fixture pins parity. Parameter names keep the general scan, a possible follow-up. Note for the P13c owner: the warmup-consumer contract's DSL charge says "all 26 suspicious-token scans"; validation adds no Value clone (the scan reads root pieces) but adds a name scan with 28 tokens over the name only, still O(J).
- [x] **EXECUTION-TIMING-DECISION-001 (decision)** — the default fill is the signal bar's own close; decide and version the default (2026-08-07 review).
  - 2026-12-23: new strategies fill at the next bar's open. Saved strategies, stored drafts, benchmarks and parity fixtures keep the close. [Handoff](handoffs/2026-12-23-execution-timing-default-v1.md). Delivered by [#321](https://github.com/yoyoCadence/AlphaFactorForge/pull/321) (head `24cfa18`/merge `f1492da`, workflow 51225394800, all exact-head jobs successful; the Codex review had no findings).
- [x] **METRIC-ANNUALIZATION-001** — annualization uses bar count and interval, not elapsed time; settle a missing-candle policy together with INTERVAL-CONTRACT-001 (2026-08-07 review).
  - 2026-12-23: bars are still counted as they are, by the maintainer's decision. The dataset section and imports warn about missing ones. See INTERVAL-CONTRACT-001.
- [x] **BENCH-RANDOM-CONTRACT-001 (decision; done with Gate v2, see Next)** — 2026-08-07 review item, re-verified 2026-12-22. The random benchmark shortens a trade that does not fit before the end and drops the later ones. That is documented, but it makes the comparison uneven for strategies that are nearly always in the market: at 95% exposure and 30 trades in 500 bars it drops 6.5% of the trades and holds 92% of the bars; at 50% it drops none. Changing it changes the Gate, so it needs a new version. **2026-12-23:** measured again; short, two-sided and small-size strategies are also compared unfairly, and version 2 fixes all of them ([design](docs/plans/gate-v2-v1.md) §1.1).
- [x] **PERSIST-RESULT-HISTORY-001** — 2026-08-07 review item, re-verified 2026-12-22: solved by P05. `0007_research_history.sql` keeps every attempt and its result; `backtest_summary` is only the latest one.
- [x] **RUNNER-FAILSAFE-001 (low)** — 2026-08-07 review item, re-verified 2026-12-22. Failed thread starts and panics in workers are handled.
  - 2026-12-22: the rest is done. A panic in the coordinator fails its run, where before the run stayed `running` until the app restarted. [Handoff](handoffs/2026-12-22-runner-failsafe-v1.md). Delivered by [#319](https://github.com/yoyoCadence/AlphaFactorForge/pull/319) (head `4f267d2`/merge `0a23a91`, workflow 51179441019, all exact-head jobs successful; the Codex review had no findings).
- [x] **One-bar Holdout** — item 6 of the 2026-08-07 review, re-verified 2026-12-22. With 20 bars or fewer, 5% out of sample is one bar, which cannot hold a trade. This is no longer silent: the results show 0 trades there, and the decay flag says it cannot judge.
- [x] **TEST-HIDDEN-TEST-001 (low)** — the Rust runner already stops at the Validation end; align the TypeScript reference `validationRun.ts`, which still builds signals over the full array.
  - 2026-12-22: the reference now passes only the bars up to the Validation end. No result changes. A test in all three strategy modes throws if a later bar is read. [Handoff](handoffs/2026-12-22-test-hidden-test-v1.md). Delivered by [#292](https://github.com/yoyoCadence/AlphaFactorForge/pull/292) (head `6d49ddd`/merge `f87144b`, workflow 50968007425, seven exact-head jobs all successful; the Codex review had no findings).

Desktop and UI:

- [x] **FONT-OFFLINE-001 (P2, decision)** — the packaged app's CSP blocks the Google Fonts stylesheet, so every skin falls back to system fonts; bundle a reviewed local subset without widening the CSP (2026-08-07 review).
  - 2026-12-23: the 20 font families of the skins ship with the app (22 MB, all OFL-1.1, unmodified files). The Chinese ones hold the most frequent characters, all of the interface included. The CSP is unchanged. [Handoff](handoffs/2026-12-23-fonts-offline-v1.md). Delivered by [#324](https://github.com/yoyoCadence/AlphaFactorForge/pull/324) (head `08b115a`/merge `544b89a`, workflow 51363400718, all exact-head jobs successful; the Codex review had no findings).
- [x] **UX-LAYOUT-001 (P2)** — Run sits about 1,550 px down a 900 px window and the chart consumes wheel scrolling; restructure the workspace (tabs, pinned action bar). The wheel behaviour is a *decision*: `zoom.spec.ts` and `pan.spec.ts` lock it.
  - 2026-12-22, the bar: Run, what it runs on, and the last result stay at the bottom of the window. Open: the wheel (decision), and whether tabs are still needed. [Handoff](handoffs/2026-12-22-ux-layout-run-bar-v1.md). Delivered by [#315](https://github.com/yoyoCadence/AlphaFactorForge/pull/315) (head `e29340e`/merge `8fec136`, workflow 51125556526, all exact-head jobs successful; the Codex review had no findings).
  - 2026-12-23, the wheel: it scrolls the page, and Ctrl or Cmd with the wheel zooms the chart. No tabs. [Handoff](handoffs/2026-12-23-chart-wheel-v1.md). Delivered by [#322](https://github.com/yoyoCadence/AlphaFactorForge/pull/322) (head `c6ec331`/merge `2e7245f`, workflow 51253984346, all exact-head jobs successful; the Codex review had no findings).
- [x] **UX-002 (promote)** — no top-level error boundary exists, so one render exception blanks the window; the spec is already in `docs/improvement-backlog.md`.
  - 2026-12-22: implemented for the main window, both pop-outs and the theme provider. A render failure now shows its copyable text and a reload button. Four unit tests and three E2E tests, which all fail without the boundary. Not run in the packaged desktop app. [Handoff](handoffs/2026-12-22-ux-002-error-boundary-v1.md). Delivered by [#290](https://github.com/yoyoCadence/AlphaFactorForge/pull/290) (head `3d641be`/merge `96f4d25`, workflow 50959962046, seven exact-head jobs all successful; the Codex review had no findings).
- [x] **A11Y-SEMANTICS-001** — clickable table rows and heatmap cells are not keyboard-operable, there are no alert roles, and icon-only buttons rely on `title` (2026-08-07 review).
  - 2026-12-22: history rows, sweep cells and the candle chart work from the keyboard, every control has its own name, and errors inside sections are announced. Not tested with a real screen reader. [Handoff](handoffs/2026-12-22-a11y-semantics-v1.md). Delivered by [#296](https://github.com/yoyoCadence/AlphaFactorForge/pull/296) (head `8c58107`/merge `0e73b23`, workflow 50998124099, seven exact-head jobs all successful; no Codex review, its usage limit was reached).
- [x] **IMPORT-UX-001 (P3)** — import accepts only pasted object-array JSON; untrimmed symbols and second-resolution timestamps surface raw internal errors.
  - 2026-12-22: fixed as part of FEAT-DATA-ENTRY-001 S1 below.
- [x] **FAVICON-001 (low)** — browser mode requests a missing `/favicon.ico` (2026-08-07 review).
  - 2026-12-22: `index.html` links the existing `src-tauri/icons/32x32.png`, which Vite serves in development and copies into the build. `e2e/favicon.spec.ts` checks that it loads. Delivered by [#294](https://github.com/yoyoCadence/AlphaFactorForge/pull/294) (head `2265a94`/merge `e79b375`, workflow 50990859547, seven exact-head jobs all successful; the Codex review had no findings).

Features, in the order the maintainer chose on 2026-10-13 (result visualization first):

- [x] **FEAT-RESULT-VIZ-001** — equity curve with underwater drawdown (Holdout boundary, buy-and-hold overlay), KPI tiles instead of the long table, a trade table inside the run result, a monthly-return heatmap. `result.equity`, `result.trades` and `metrics.monthlyReturns` are already computed.
  - 2026-12-22: all parts implemented in one PR with one commit per slice. In the built desktop app only the metrics table and its window are covered (CI `native-smoke`); the metrics pop-outs still show the table only. Delivered by [#293](https://github.com/yoyoCadence/AlphaFactorForge/pull/293) (head `84dde33`/merge `59cbffc`, workflow 50987704728, seven exact-head jobs all successful; the Codex review of `2fb4211` had no findings, and `84dde33` only adds the missed native-smoke step).
    - S1: equity curve against buy-and-hold, underwater drawdown and the Holdout boundary. [Handoff](handoffs/2026-12-22-feat-result-viz-s1-equity-v1.md).
    - S2: monthly-return table and trade list. [Handoff](handoffs/2026-12-22-feat-result-viz-s2-details-v1.md).
    - S3: six headline tiles; the 12-row table folds under 「全部指標」. [Handoff](handoffs/2026-12-22-feat-result-viz-s3-kpi-v1.md).
- [x] **FEAT-CHART-AXES-001** — time axis, crosshair value labels, a diverging heatmap scale for signed metrics, Holdout boundary and position shading on the chart.
  - 2026-12-22: UTC time axis, crosshair time and value labels, tinted holding periods, the out-of-sample line, and heatmaps that shade away from break-even for net return, Sharpe, Calmar and Profit Factor. The native chart window was checked against a stand-in bridge, not in the built desktop app. [Handoff](handoffs/2026-12-22-feat-chart-axes-v1.md). Delivered by [#295](https://github.com/yoyoCadence/AlphaFactorForge/pull/295) (head `f23c32e`/merge `5bdcf82`, workflow 50994889276, seven exact-head jobs all successful).
- [x] **FEAT-DATA-ENTRY-001** — file/CSV import with column mapping, dataset details with a gap/interval health badge and delete. UI download through the existing Binance adapter stays PARITY-002.
  - S1, 2026-12-22: import from CSV and JSON files or pasted text with column mapping. The interval now comes from the timestamps: a missing label used to become `1h`, and an unsupported one was annualised as daily. The selected dataset shows gaps and a wrong interval label, also for data stored earlier. [Handoff](handoffs/2026-12-22-feat-data-entry-v1.md). Delivered by [#297](https://github.com/yoyoCadence/AlphaFactorForge/pull/297) (head `01989a1`/merge `75d06bb`, workflow 51002119853, seven exact-head jobs all successful; no Codex review, its usage limit was reached).
  - S2, 2026-12-22: delete a dataset after one question, only when nothing saved depends on it. [Handoff](handoffs/2026-12-22-feat-data-entry-s2-delete-v1.md). Delivered by [#297](https://github.com/yoyoCadence/AlphaFactorForge/pull/297) (head `01989a1`/merge `75d06bb`, workflow 51002119853, seven exact-head jobs all successful; no Codex review, its usage limit was reached).
- [x] **FEAT-ROBUSTNESS-001** — overfit risk flags, sweep neighbourhood stability with a minimum-trade threshold, session run log, A/B compare, trade-order Monte Carlo (roadmap F2 / F5 / F3 / F7 / F6).
  - S1 (F5), 2026-12-22: a sweep shows how the best combination's worst neighbour did and can apply the combination whose worst neighbour is best. Edges and cells under 10 trades (editable) do not qualify. [Handoff](handoffs/2026-12-22-feat-robustness-s1-stability-v1.md). Delivered by [#298](https://github.com/yoyoCadence/AlphaFactorForge/pull/298) (head `f7b86e4`/merge `2b0349e`, workflow 51043249670, seven exact-head jobs all successful; the Codex review's one finding was fixed).
  - S2 (F3, F7), 2026-12-22: a log of this session's backtests with a count of the settings tried, a way back to each setting, and two runs side by side. In memory only. [Handoff](handoffs/2026-12-22-feat-robustness-s2-session-log-v1.md). Delivered with S1 in #298.
  - S3 (F6), 2026-12-22: a stress test replays the backtest's trades 1,000 times, reordered (drawdown) and redrawn (drawdown and net return). Reordering cannot change the net return, so the roadmap's band for it comes from redrawing. [Handoff](handoffs/2026-12-22-feat-robustness-s3-trade-stress-v1.md). Delivered by [#299](https://github.com/yoyoCadence/AlphaFactorForge/pull/299) (head `93e6cd8`/merge `2bef9f5`, workflow 51048109172, seven exact-head jobs all successful; the Codex review's one finding was fixed).
  - F2, 2026-12-22: five risk flags above the metric tiles: few trades, out-of-sample decay, lucky parameters, exposure, and luck of the trades. No total score and no green light. The maintainer accepted the [rules](docs/plans/overfit-risk-flags-v1.md) as proposed. [Handoff](handoffs/2026-12-22-feat-robustness-f2-risk-flags-v1.md). Delivered by [#308](https://github.com/yoyoCadence/AlphaFactorForge/pull/308) (head `57ab8cb`/merge `96396ce`, workflow 51106310419, all exact-head jobs successful; the Codex review had no findings).
- [x] **FEAT-UI-STATE-001** — persist non-sensitive workspace state through a typed `app_settings` wrapper.
  - 2026-12-22: the dataset, strategy draft, Holdout, chart overlays and open sections come back after a restart. The library lists the default strategy, and the crash screen can start from the defaults. [Handoff](handoffs/2026-12-22-feat-ui-state-v1.md). Delivered by [#305](https://github.com/yoyoCadence/AlphaFactorForge/pull/305) (head `e3004aa`/merge `b49055d`, workflow 51071040607, all exact-head jobs successful; the Codex review had no findings).
- [x] **FEAT-DISCOVERY-UI-001** — more than one axis in the panel (the config already takes an array), a progress bar, result rows that open the matching record.
  - 2026-12-22: done. The panel also counts only the combinations a run will test, and refuses more than 256 before anything is sent. [Handoff](handoffs/2026-12-22-feat-discovery-ui-v1.md). Delivered by [#306](https://github.com/yoyoCadence/AlphaFactorForge/pull/306) (head `f4a755b`/merge `dedffc6`, workflow 51073267836, all exact-head jobs successful; the Codex review had no findings).

Engineering:

- [x] **TEST-E2E-TYPECHECK-001** — `tsconfig.json` includes only `src`; `e2e/` and `scripts/` are never type-checked in CI.
  - 2026-12-22: `npm run typecheck` now also checks `e2e/`, `scripts/*.ts` and the root tool configs through `tsconfig.tools.json`. Adds `@types/node` for development only, approved by the maintainer on 2026-12-22; `src` still rejects Node globals. No existing file had a type error. [Handoff](handoffs/2026-12-22-test-e2e-typecheck-v1.md). Delivered by [#291](https://github.com/yoyoCadence/AlphaFactorForge/pull/291) (head `7f9493d`/merge `e7e8bed`, workflow 50965626624, seven exact-head jobs all successful; the Codex review of `35f6140` had no findings).
- [x] **TEST-NO-LOOKAHEAD-001** — property test: signals computed from the first k bars equal the first k signals computed from all bars.
  - 2026-12-22: implemented in TypeScript (73 tests) and Rust (4 tests) for every indicator, params signal and DSL operator, plus blocks and code mode in TypeScript. No look-ahead was found. All 28 mutants that read a later bar are caught. Order timing is outside this test: the engine still fills at the signal bar's own close by default (EXECUTION-TIMING-DECISION-001). [Handoff](handoffs/2026-12-22-test-no-lookahead-v1.md). Delivered by [#289](https://github.com/yoyoCadence/AlphaFactorForge/pull/289) (head `b15e7a3`, merge `51503eb`, workflow 50957068655, seven exact-head jobs all successful).
- [x] **AGENT-IMPORT-INTERVAL-001** — `dataset.import` accepts any interval label, so an agent can file daily bars under `1h` and get wrong annualised metrics without a warning.
  - 2026-12-22: an unsupported interval, or one that is not the most common distance between the bars, is refused before any write. [Handoff](handoffs/2026-12-22-agent-import-interval-v1.md). Delivered by [#300](https://github.com/yoyoCadence/AlphaFactorForge/pull/300) (head `df4ad14`/merge `4c3754e`, workflow 51051267578, seven exact-head jobs all successful; the Codex review had no findings).
- [x] **DB-CANDLE-INDEX-001 (low)** — `candles` has both `UNIQUE(dataset_id, timestamp)` and an index on the same columns; drop the duplicate in a new migration.
  - 2026-12-23: dropped by migration 0011, together with PARITY-003.
  - 2026-12-22, measured with 500,000 bars: without the duplicate the file is 15% smaller (50.2 instead of 59.4 MB) and the import about 10% faster; reads do not change. Alone it is not worth a new schema version, which older builds refuse to open. Do it together with the next migration that is needed anyway.
- [x] **SEC-NPM-DEV-001** — full `npm audit` reports one high advisory (`source-map-js` 1.2.1 through `vite → postcss`, GHSA-68fv-2mgg-jv7q); the production audit is 0. Triage by hand per `docs/security-audit-npm.md`; this is the case SEC-NPM-AUDIT-SCHEDULE-001 describes.
  - 2026-12-22: by then there were 5 findings, one of them critical (`vite`). Fixed with patch upgrades of `vite`, `vitest`, `source-map-js` and `semver`; both audits report 0. [Record](docs/security-audit-npm.md#remediation-status--2026-12-22-sec-npm-dev-001-complete). Delivered by [#304](https://github.com/yoyoCadence/AlphaFactorForge/pull/304) (head `273d339`/merge `2b2fb08`, workflow 51067359203, all exact-head jobs successful; the Codex review had no findings).
- [x] **DOC-TASKS-ARCHIVE-001 (decision)** — this file is about 367 KB with 88 snapshot bullets; move Done and historical snapshot entries to `docs/history/` and require review follow-ups to enter Backlog in the same PR.
  - 2026-12-30: done. The board went from 592 KB to 110 KB, and its first section says what is true now. [Handoff](handoffs/2026-12-30-tasks-archive-v1.md). Delivered by [#350](https://github.com/yoyoCadence/AlphaFactorForge/pull/350) (head `8c0c5a8`/merge `7e7799f`, workflow 52654397204, all exact-head jobs successful; the Codex review had no findings).

### PR #1–#130 backward acceptance follow-ups (2026-10-04)

Evidence and per-batch handoffs: [index](handoffs/2026-10-04-pr001-130-acceptance-index-v1.md). Separate follow-ups; the existing product task order is unchanged. **Agent-ready work order** (FU-1–FU-9 with files, acceptance criteria and commands; maintainer decisions D1–D7 to confirm first; operator acceptance steps O1–O4): [work order v1](handoffs/2026-10-04-acceptance-followups-work-order-v1.md), superseded by the executable [work order v2](handoffs/2026-10-04-acceptance-followups-work-order-v2.md) (D1–D7 decided 2026-10-04; slices and order in its §3; FU-1 Mode A design in §5.1).

- [x] **PR126-130-A-R1 (P2) — Keep event-less ledger evidence under the workspace binding's rollback protection** — done 2026-10-04 (FU-1, trial-ledger §23). Original entry: — before P13 uses ledger counts. An import that detects a conflict records a permanent family quarantine but adds no event, so restoring a pre-import registry copy keeps `check_binding` `Current` and `read_admission_count` returns a plain count; no fence catches it (an earlier decision becomes `Unchanged`). Same root cause as PR131-140-R1 (protocol upgrades): handle both in one task, e.g. chain-anchored evidence events or a binding digest of conflicts/upgrades, and check `registry_conflicts`/`origin_genesis` too. Counterexample: `review_a_restored_registry_releases_an_import_quarantine_unseen`. [Evidence](handoffs/2026-10-04-pr126-130-acceptance-review-v1.md). 2026-10-04 correction: `import_json_lines`/`export_json_lines`/`fence_admission`/`read_admission_count` have no production caller yet, so this cannot be triggered in the product today; it stays P2 and must land before any ledger import/export command and before P13. Decided approach D1 (a): versioned monotone evidence snapshot in the binding (work order v2 §5.1).
- [x] **PR106-115-B-R1 (P3) — Align the documented Rust minimum with `Cargo.toml`** — done 2026-10-04 (FU-2). Original entry: — `rust-version = "1.89"` since P03a (`e8f6934`), but `README.md` (three languages), `alpha-factor-forge/README.md` and `AGENTS.md` say 1.77/1.77.2+. AGENTS.md wording is the maintainer's call. Related to, but distinct from, `TOOLCHAIN-001`. [Evidence](handoffs/2026-10-04-pr106-115-acceptance-review-v1.md).
- [x] **PR046-055-H-R1 (P3) — Clear the new dev-dependency audit findings** — done 2026-10-04 (FU-3a/3b/3c; both audits 0, CI guards production). Original entry: — `npm audit`: 6 (postcss, browserslist, nanoid high; baseline-browser-mapping, @vitest/mocker, vitest moderate); `--omit=dev`: 0. Per `docs/security-audit-npm.md`: no `npm audit fix`, explicit versions and a reviewed lockfile; Vitest goes to 4.1.11 in its own PR (D4), keeping the direct `vite-node` dependency the fixture scripts use; CI gains `npm audit --omit=dev` (D5). Slices FU-3a/3b/3c in work order v2 §5.3. [Evidence](handoffs/2026-10-04-pr046-055-acceptance-review-v1.md).
- [x] **PR001-035-J-R1 (P3) — Make the code-mode function whitelist an own-property check** — done 2026-10-04 (FU-4). Original entry: — `exprInterpreter.ts:228` uses `name in FN_ARITY`, so `constructor`/`toString`/`__proto__` pass and are refused only by a type mismatch (error text leaks native function source). Use `Object.prototype.hasOwnProperty.call` (the project lib is ES2020, so not `Object.hasOwn`) and add a regression test (work order v2 §5.4). [Evidence](handoffs/2026-10-04-pr001-035-acceptance-review-v1.md).
- [x] **SEC-NPM-AUDIT-SCHEDULE-001 (low)** — decide how the full `npm audit` (including devDependencies) is tracked periodically now that CI guards production dependencies only (D5, 2026-10-04): e.g. a scheduled workflow that reports without blocking PRs, its frequency, and who triages per `docs/security-audit-npm.md`.
  - 2026-12-23: a workflow audits all npm dependencies every Monday and keeps the findings in one GitHub issue. It blocks nothing. [Record](docs/security-audit-npm.md#weekly-report--2026-12-23-sec-npm-audit-schedule-001), [handoff](handoffs/2026-12-23-npm-audit-weekly-v1.md). Delivered by [#327](https://github.com/yoyoCadence/AlphaFactorForge/pull/327) (head `fccfc56`/merge `8d85308`, workflow 51366024490, all exact-head jobs successful; Codex did not review it: over its usage limit).
- [x] **Low / optional** — ~~G-N1 `deriveEmbargoBars` NaN~~ (FU-6, PR #150); ~~indicator fixture edge cases~~ (FU-7, PR #151); ~~README P12 progress~~ (FU-8, PR #149); ~~stored campaign contract compatibility~~ (FU-9, `feat/campaign-row-status`). All work-order items complete locally; unrelated `DOC-STATE-002` work remains separate. [Index](handoffs/2026-10-04-pr001-130-acceptance-index-v1.md).

### PR #131–#140 acceptance follow-ups (2026-10-04)

Evidence, counterexample patch and options: [review handoff](handoffs/2026-10-04-pr131-140-acceptance-review-v1.md). Separate follow-up; the existing product task order is unchanged.

- [x] **PR131-140-R1 (P3) — Decide whether event-less test-count upgrades need rollback protection** — done 2026-10-04 with PR126-130-A-R1 (FU-1). Original entry: — before P13 feeds ledger counts into `familyTests` (does not block P12e-7b). A §22 upgrade recorded by a replay (or an upgrade-only import) adds no event, so the §7 binding cannot see it: restoring a pre-upgrade registry copy keeps `check_binding` `Current` while `testsPerTrial` falls 2 → 1. Options: document it as a §22 limit and require P13 to use the counts only through the snapshot fence (which already blocks such a fall as `Inconsistent`), or anchor upgrades (e.g. only record them with new events, or bind the family test count). Also check whether other event-less evidence (family/registry conflicts, origin genesis) shares the property — not verified. Counterexample: `review_a_restored_registry_drops_a_protocol_upgrade_unseen`. [Evidence](handoffs/2026-10-04-pr131-140-acceptance-review-v1.md#r1--p3沒有新增事件的檢定數升級不受-workspace-binding-保護). 2026-10-04: the backward review reproduced the same property for import quarantines (PR126-130-A-R1, P2); handle both together.

### PR #116–#125 acceptance follow-ups (2026-09-29)

Evidence, reproduction patch and acceptance conditions: [review handoff](handoffs/2026-09-29-pr116-125-acceptance-review-v1.md). These are separate repair tasks; the existing product task order is unchanged.

All five items below moved to Done on 2026-09-29 (P12-AUDIT-R1–R5); kept here as the original acceptance wording.

- [x] **P12-AUDIT-R1 (P1)** — preserve permanent family/origin conflicts across complete registry export/import, including repeated transfers; update the wire contract.
- [x] **P12-AUDIT-R2 (P1)** — refuse replacement authority from an origin with recorded registry divergence, including later imports and reopened bindings.
- [x] **P12-AUDIT-R3 (P2)** — bind trial split identity to actual derived embargo/windows and applicable fold declarations; treat incomplete legacy identities conservatively.
- [x] **P12-AUDIT-R4 (P2)** — persist the current registry head and accepted replacement ID on every successful workspace adoption.
- [x] **P12-AUDIT-R5 (P2)** — support verified empty-registry transfer and restoration of seq=0 workspace bindings.

### AlphaBTC capability transfer and persistent service (2026-09-15)

User-directed scope: preserve AlphaBTC's useful research/data/accounting/operations capabilities in AlphaFactorForge, including a UI that controls a service able to run without the UI. Capability inventory C01–C20, source evidence, limitations, dependencies, and acceptance specifications are in [the transfer handoff](handoffs/2026-09-15-alphabtc-capability-transfer-v1.md). This extends the product requirements; it does not claim headless/24-hour AI automation is already implemented or silently complete existing Phase C/D work. This section is the status owner; the handoff is a specification, not a second task board.

Ordering: this section does not change the existing Phase B sequence. The Results Explorer UI (Done as plan phase P01, 2026-09-16) and the remaining Post-PR #76 order stay ahead; the plan-phase table below now sequences the ABC work (ABC-02a landed as P02; P03 is the next eligible phase).

Granularity: each ABC item is a bounded specification, not a one-session task. Before any ABC item moves to Next, split it into sub-items that each fit one session (AGENTS.md §9); the parent stays in Backlog as the status owner for its sub-items.

- [x] **ABC-01** — specify service/UI/CLI lifecycle, workspace ownership, recovery authority, and versioned command/event contracts. **Done across P00 (contract), P03a (ownership), and P03b (envelopes + ledger), 2026-09-17; `STRATEGY_DISCOVERY.md` §4 and README updated.** Original text: specify service/UI/CLI lifecycle, workspace ownership, recovery authority, and versioned command/event contracts. Recovery/migration authority follows the workspace lease holder, not the process type: the desktop still recovers when it starts in embedded mode (today's `main.rs` path, asserted by the PR #103 native smoke lane), and only skips recovery in connect mode. Must list the affected existing contracts (RUNNER-OWNERSHIP-001 OS-level guard retained; PR #103 smoke lane unchanged) and update `STRATEGY_DISCOVERY.md`/README on completion.
- [x] **ABC-02a** — extract the Tauri event sink (`TauriDiscoveryEventSink`/`AppHandle`) out of runner orchestration with zero behavior change; existing Rust tests prove event order and commit-then-emit are unchanged. Independently mergeable. **Done as plan phase P02 (2026-09-17)**; see the Done section.
- [ ] **ABC-02b** — add one bounded headless execution host using the existing computation/store; prove UI exit and competing-owner behavior.
- [ ] **ABC-03** — connect UI/CLI to the common service contract with idempotent commands and restart-safe state/event recovery; remove the desktop's connect-mode recovery path only (embedded mode retained; native smoke lane stays green).
- [ ] **ABC-04** — extend DATA-QUALITY-001/PARITY-002 with raw-response provenance, revisions, venue/quote/availability identity, and rejection fixtures. (Contract/storage, crypto, US ETF adapter code and TW ETF public-source acceptance are done across P06/P07/P09/P10. Still open only because P09 authenticated Tiingo entitlement/coverage/payment evidence awaits the operator token.)
- [x] **ABC-05** — freeze hypothesis/candidate artifacts before execution and preserve lineage and rejection evidence alongside existing run records. (P05, 2026-09-19: `hypotheses` / `research_attempts` / `research_artifacts`, `docs/research-history-v1.md`; the AI path that states failure modes is P15.)
- [ ] **ABC-06** — specify research feasibility, numerical precision, trial-family accounting, and adaptive-search/confirmation separation.
- [ ] **ABC-07** — extend the existing hidden Test task with atomic consumption, crash/restore invariants, and an overlapping-period disclosure ledger.
- [x] **ABC-08** — produce execution/accounting differential fixtures before porting fill modes or changing metrics semantics. Done 2026-12-24 with P18, see [contract](docs/execution-kernel-v1.md).
- [ ] **ABC-09** — specify and implement archived engine artifacts and verified replay beyond contract hashes alone.
- [ ] **ABC-10** — extend Phase D with a bounded single-account forward-paper slice, shared ledger, idempotent checkpoint, and persistent risk latch.
- [ ] **ABC-11** — specify consistent workspace backup and isolated restore preserving artifacts, risk states, and Test consumption.
- [ ] **ABC-12** — extend Results Explorer/result-context work with service reconnection, provenance, stable selections, and persistent visible feedback; require real UI acceptance.
- [ ] **ABC-13** — specify durable scheduling, finite budgets, restart/sleep/update policies, and service health; split implementation/OS packaging after the contract.
- [ ] **ABC-14** — extend Phase C/full automation with a finite AI-batch contract covering executable DSL, information boundaries, generation evidence, budgets, and uncertain provider-call recovery.

Existing multi-asset/portfolio, supervised allocation reduction, and long-run operational validation remain separate follow-ups. The corresponding existing tasks below are retained; ABC work supplies additional contracts/acceptance rather than authorizing duplicate implementations.

#### Implementation plan phases (`docs/plans/active-plan.md`, 2026-09-16)

The maintainer-approved implementation plan sequences the ABC specifications (plus the AI-subscription, market-data, and paper work) into 23 bounded phases, P00–P22 (`docs/plans/active-plan.md` §5). **One phase per implementation session**; the next eligible phase is the first unfinished one whose dependencies are Done, and each phase needs its own explicit authorization. Phase rows below are the status owner for that phase; the ABC parent items above stay the specification owner and are not duplicated as tasks. Living capability status: `docs/autonomous-research-capability-registry.md`.

| Phase | Scope (module) | Depends on | ABC / existing task | Status |
| --- | --- | --- | --- | --- |
| P00 | Contract & compatibility precheck (runtime / AI / market contracts, local Codex and dependency check, capability registry) | — | ABC-01 contract half, ABC-14 contract half | **Done** (2026-09-16, see Done section) |
| P01 | Results Explorer over existing records/summaries/trades; no calculation change | P00 | "Build Results Explorer UI" (Phase B) | **Done** (2026-09-16, see Done section) |
| P02 | Runtime decoupling: runner event sink, DB path init, shared orchestration | P00 | ABC-02a | **Done** (2026-09-17, see Done section) |
| P03a | Cross-host ownership: OS lock, epoch, heartbeat, runner epoch checks, migration guard | P02 | ABC-01 implementation (ownership half) | **Done** (2026-09-17, including R1/R2 fencing regressions; Rust 179) |
| P03b | Idempotent command requests (`research-command-v1` requestId store) and the persistent event ledger (`research-event-v1` eventId, snapshot + cursor) | P03a | ABC-01 implementation (contract half), ABC-03 (part) | **Done** (2026-09-17, see Done section) |
| P04a | Headless service binary (`alpha-factor-forge-service`) and the loopback control API (`control-endpoint-v1`: manifest + token, `/v1/info`, `/v1/commands`, `/v1/events` long-poll, `/v1/shutdown` drain) | P03 | ABC-02b, ABC-03 (part) | **Done** (2026-09-17, see Done section) |
| P04b | Desktop connect mode: the desktop proxies through the published endpoint when another host owns the workspace, forwards ledger events to the window, the background hand-over (plan §3.1), and the P04 native smoke | P04a | ABC-02b, ABC-03 | **Done** (2026-09-18, see Done section) |
| P05 | Full research history: hypothesis, attempt, lineage, immutable artifacts | P03 | ABC-05 | **Done** (2026-09-19, see Done section) |
| P06 | Market foundation: instrument, calendar, raw, revision, snapshot | P03 | ABC-04 | **Done** (2026-09-20, see Done section) |
| P07 | Crypto adapter (Binance archive/REST) | P06 | ABC-04 | **Done** (2026-09-20, see Done section) |
| P08 | ETF market semantics (calendar, annualization, split, dividend, native currency, cost) | P06 | new | **Done** (2026-09-20; pure daily contracts, see Done) |
| P09 | US ETF adapter (Tiingo); authenticated acceptance needs the operator's account | P08 | new | **In Progress** — implementation/local validation Done (2026-09-21); authenticated external acceptance pending |
| P10 | TW ETF adapter (FinMind + TWSE) | P08 | new | **Done** (2026-09-21; five-symbol public-source smoke, see Done) |
| P11 | Executable DSL (TS + Rust evaluators, whitelist intersection) | P05 | Phase C "DSL validator" | **Done** (2026-09-22; see Done section) |
| P12 | Research feasibility & trial ledger | P05, P06, P11 | ABC-06 | **Done** (2026-10-15; closure audit linked in Done) — P12a precision precheck merged PR #115; P12b spec PR #116; P12b-1 registry and transfer merged PRs #117–118; P12b-2 merged PR #120; P12c-1 merged PR #121; P12c-2a merged PR #122; P12c-2b merged PR #123; P12d-1 merged PR #124; P12d-2a completed locally (2026-09-29); P12e pure statistics/calibration complete for the declared tested set (2026-10-04); O3 BTC native campaign acceptance verified 2026-10-15; P12 parent criteria verified (see Done and closure audit) |
| P13 | One-time Validation/Test reveal registry — also owns (2026-09-23 decision) confirmation-batch freezing, atomic alpha reservation/consumption, and crash/retry recovery using the P12e contracts. Maintainer decisions 2026-10-01 ([`research-alpha-allocation-v1`](docs/research-alpha-allocation-v1.md) §9.1): confirm with the allocated alpha share and re-run P12a before reveal; deduplicate replayed reservations but stop a family on conflicting reservations of one confirmation number, keeping the evidence; per-family budgets with no overall guarantee | P12 | ABC-07 | **In Progress** — P13a merged #181; P13b design merged #182; P13b-1 merged #183; P13b-2a merged #184; P13b-2b merged #185; P13c design merged #187; P13c-1 merged #188; P13c-2 merged #189; P13c-3 design merged #190; P13c-3a-1a merged #191; P13c-3a-1b merged #192; P13c-3a-2a merged #193; P13c-3a-2b merged #194; P13c-3b-1a merged #195; P13c-3b-1b-1 merged #196; P13c-3b-1b-2 design merged #197; P13c-3b-1b-2a-1 merged #198; P13c-3b-1b-2a-2 merged #199; P13c-3b-1b-2b-1 merged #200; 2b-2 actual context/strict IO/restoration implemented and verified (delivery PR records final-head CI/merge); 3b-1b-3 whole-graph binding observation/adoption Next, later slices Backlog; production activation awaits policy and mediation acceptance |
| P14 | Engine archive & workspace backup/restore | P03, P05, P13 | ABC-09, ABC-11 | Backup and restore: S1 to S4 done on 2026-12-29 ([design](docs/plans/workspace-backup-v1.md)); its decision D2 is open. Engine archive: Backlog, after P13 |
| P15 | Codex subscription adapter — **AI unattended mode blocked until isolation is proven** (registry §2) | P00, P11, P12 | ABC-14, Phase C | Backlog |
| P16 | VS Code MCP adapter | P04, P05, P12 | new | **Done** (2026-12-10, AGENT-API-7; a live VS Code session was not run) — scope extended 2026-12-08 by the agent API plan (in-process catalog CLI first, MCP as AGENT-API-7; [plan](docs/plans/agent-api-plan-v1.md)) |
| P17 | Persistent research scheduler | P07, P12, P13, P15 | ABC-13 | Backlog |
| P18 | Shared fill/accounting kernel | P08, P11 | ABC-08 | **Done** (2026-12-24) — [contract](docs/execution-kernel-v1.md); nothing uses it yet |
| P19 | Single-account paper | P14, P18 | ABC-10 | Backlog |
| P20 | Real paper scheduling, multi-account, auto-open authorization | P17, P19 | Phase D paper-live | Backlog |
| P21 | Integrated UX (onboarding, work center, notifications) | P01, P04, P17, P20 | ABC-12 | Backlog |
| P22 | Windows operational acceptance (7-day soak) | P14, P20, P21 | new | Backlog |

Ordering note: with this plan the maintainer has explicitly reordered — P01 (Results Explorer) was the next Phase B step and is Done; P02 (ABC-02a) follows without waiting for the ABC-01 implementation half, which is P03.

### Post-PR #76 project audit follow-ups (2026-07-31)

The detailed evidence, shortest reproductions, contract cautions, and per-task acceptance plan live in `handoffs/2026-07-31-pr76-post-merge-audit-v1.md`. The order below is deliberate. Promote and complete one small task at a time; do not bundle these findings into RUNNER-UI-001 or rewrite the merged PR #76 scope.

#### Correctness and audit-integrity gates before RUNNER-UI-001

- **METRIC-002 (P1)** — completed locally; see the Done section.
- **PERSIST-AUDIT-001 (P1)** — completed in PR #89; see the Done section.
- **RUNNER-OWNERSHIP-001 (P1)** — completed in PR #90; see the Done section.
- **RUNNER-UI-001b-1 / b-2** — completed on `feat/discovery-run-config` and `feat/discovery-runner-panel`; see the Done section. The rich Results Explorer remains the separate Phase B task below.
  - **RUNNER-UI-001a** — completed on `feat/runner-event-contract`; see the Done section. It unblocked itself: every gate it waited on (BUG-RESULT-CONTEXT-001, METRIC-002, PERSIST-AUDIT-001, RUNNER-OWNERSHIP-001, DATA-QUALITY-001, BUG-SWEEP-CONTEXT-001, STRATEGY-VALIDATION-001) is in Done. When promoted, replace the stale frontend event DTOs with the backend `discovery-event-v1` contract, add the active-run wrapper, and make the throttle cancelable and stale-timer-safe.

#### High-priority input and anti-overfitting guards

- **DATA-QUALITY-001 (P1)** — completed in PR #94; see the Done section.
- **BUG-SWEEP-CONTEXT-001 (P1)** — completed on `fix/sweep-result-context`; see the Done section.
- **STRATEGY-VALIDATION-001 (P1)** — completed on `fix/strategy-period-validation`; see the Done section.

#### Persistence, I/O, CI, and test fidelity

- **PERSIST-INVARIANT-001 (P2)** — completed on `fix/persist-bundle-invariants`; see the Done section.
- **IO-ROBUSTNESS-001 (P2)** — completed on `fix/atomic-report-filenames`; see the Done section.
- [x] **DB-ASYNC-001 (P2)** — done 2026-10-06 with DB-ASYNC-001f; see Done and the [closing inventory](handoffs/2026-10-06-discovery-progress-read-async-v1.md#command-inventory-after-this-slice-db-async-001-closure). Original entry: move large dataset import, result persistence, and filesystem writes behind async Tauri commands plus `spawn_blocking`; retain the single SQLite coordinator boundary and add a controlled slow-operation responsiveness test before considering pagination/batching. 2026-10-04: also `preview_research_campaign` (PR #130), a sync command that loads and re-verifies every declared snapshot's candles on the main thread ([PR126-130 A-R2](handoffs/2026-10-04-pr126-130-acceptance-review-v1.md)). First slice done 2026-10-04 (FU-5): the preview is async with a per-instrument lock (~27 ms per instrument for 10 years of hourly bars, release); DB-ASYNC-001b also completed 2026-10-04: async bulk candle reads/import, result/validation saves and report writing with controlled responsiveness tests. DB-ASYNC-001c completed locally 2026-10-04: remaining Phase A DB handlers, including read/list mutex waits, strategy save and explicit migrations. DB-ASYNC-001d (campaign reads, PR #162) and DB-ASYNC-001e (research-history reads + artifact files, PR #163) and DB-ASYNC-001f (discovery progress/active-run readers, 2026-10-06) done; the re-inventory found no remaining synchronous command with blocking I/O.
- **CI-TAURI-SMOKE-001b (P2)** — completed locally 2026-10-05: existing Playwright WebView2 CDP removes the original WebDriver dependency blocker; real invoke/event round trip and success/failure cleanup verified. See Done and [handoff](handoffs/2026-10-04-native-bridge-smoke-v1.md).
  - **CI-TAURI-SMOKE-001a** — completed on `feat/native-tauri-smoke-lane`; see the Done section.
- **TEST-MOCK-PARITY-001 (P2)** — completed locally 2026-10-05: same-hash mock saves retain one stable row/id, update name/source and preserve immutable definition/lifecycle. See Done and [handoff](handoffs/2026-10-05-mock-strategy-upsert-v1.md).
- **TEST-E2E-LAYOUT-001 (P3)** — completed locally 2026-10-05: all pan/zoom coordinate reads wait for stylesheet/font/layout completion with unchanged assertions; delayed font and failed stylesheet checks pass. Original cold-CDN font-swap finding from PR #81 retained in [handoff](handoffs/2026-10-05-chart-layout-ready-v1.md); see Done.

#### Performance, documentation, and tooling debt

- [x] **PERF-001 (P2)** — Done locally 2026-10-05; see Done and the existing `docs/improvement-backlog.md` plan. Maximum-256-combination worker sweep, cancellation, stale-result protection and sync/worker determinism verified; final-head CI gates merge.
- [x] **PERF-CHART-COMPUTE-001 (P2)** — done 2026-10-06; see Done and the [handoff](handoffs/2026-10-06-chart-compute-memo-v1.md). Original entry: memoize full-series indicators and the trade map independently of hover/replay repaint, then throttle pointer rendering with `requestAnimationFrame`; benchmark a large dataset before and after.
- [x] **PERF-CHART-BRIDGE-001 (P2)** — split native chart-window dataset transfer from lightweight view-state updates so strategy/overlay/trade changes do not repeatedly serialize all candles; retain the ready-handshake and targeted-event permissions.
  - 2026-12-22: done. It also fixes a chart window that stayed empty after the dataset changed. The native smoke covers the chart window for the first time. [Handoff](handoffs/2026-12-22-perf-chart-bridge-v1.md). Delivered by [#309](https://github.com/yoyoCadence/AlphaFactorForge/pull/309) (head `126651b`/merge `b439da5`, workflow 51109288590, all exact-head jobs successful; the Codex review had no findings).
- **DOC-STATE-002 (P2)** — completed locally 2026-10-05; root/local READMEs, module map and verification guide reconciled without contract/product edits. See Done and [handoff](handoffs/2026-10-05-current-doc-state-v1.md).
- [x] **CI-RUST-SPLIT-001 (P3)** — every PR waits 14 to 20 minutes for one job, `cargo-check`, and all other jobs finish within 7.
  - 2026-12-22: the backend runs in four parallel parts: the check, and the tests in three groups (51, 72 and 126 seconds here). Together they run each of the 1,286 tests once. A first version with two groups took 11 minutes. `cargo-check` keeps its name, because `main` requires it, and passes only if every part passed. Also measured: `opt-level = 1` makes the tests faster (198 to 78 seconds here) but the build slower by more (110 to 310 seconds), so it is not used. Delivered by [#303](https://github.com/yoyoCadence/AlphaFactorForge/pull/303) (head `7c2d636`/merge `19b219b`, workflow 51065090569, all exact-head jobs successful; the Codex review of the first commit had no findings, and the run took 10 minutes).
- [x] **TOOLCHAIN-001 (P3)** — pin the supported Rust toolchain in repository/CI and either prove the declared MSRV in a lane or update the claim; keep the native Tauri dependency floor explicit.
  - 2026-12-22: CI uses one pinned Rust version, and a new job builds both programs with the `rust-version` that Cargo.toml declares. There is no `rust-toolchain.toml`, because it would make every developer's computer download that version. [Handoff](handoffs/2026-12-22-toolchain-v1.md). Delivered by [#310](https://github.com/yoyoCadence/AlphaFactorForge/pull/310) (head `09fe88c`/merge `208bc56`, workflow 51112010375, all exact-head jobs successful; the Codex review had no findings).
- [x] **RAW-SPLIT-GUARD-001 (P1, proposed 2026-12-23)** — a backtest over prices with a split in them was wrong, without a warning.
  - 2026-12-24: done. Imports, datasets and results now warn, and a new discovery run or agent evaluation is refused when its Train or Validation bars contain such a jump. It is not only an ETF problem: of 65 random Binance markets, 3 have one. [Contract](docs/market-data-quality-contract.md), [handoff](handoffs/2026-12-24-raw-split-guard-v1.md). Delivered by [#338](https://github.com/yoyoCadence/AlphaFactorForge/pull/338) (head `d661aa0`/merge `d16a02e`, workflow 51527983538, all exact-head jobs successful; Codex did not review it: over its usage limit).
- [x] **CI-RUSTFMT-001 (P3)** — format the Rust code and check it in CI, without other changes.
  - 2026-12-24: done. 54 files are formatted and the new job `rust-format` keeps them so. Nine stay as they are: tests compare the text of seven, and P13c is changing two ([list](alpha-factor-forge/src-tauri/rustfmt-exempt.txt)). Use `npm run format:rust`, not `cargo fmt`. [Handoff](handoffs/2026-12-24-rustfmt-v1.md). Delivered by [#339](https://github.com/yoyoCadence/AlphaFactorForge/pull/339) (head `d6172a9`/merge `e3839cb`, workflow 51571558378, all exact-head jobs successful; Codex did not review it: over its usage limit).
- [x] **DB-MIGRATION-DIAGNOSTIC-001 (P3)** — replace migration existence-query `unwrap_or(false)` with `OptionalExtension`-style not-found handling while propagating real SQLite errors; add the diagnostic regression without changing append-only migration semantics.
  - 2026-12-22: done; both callers share one lookup that reports the real error. [Handoff](handoffs/2026-12-22-db-migration-diagnostic-v1.md). Delivered by [#307](https://github.com/yoyoCadence/AlphaFactorForge/pull/307) (head `b57c1bd`/merge `c5bb8b2`, workflow 51103754352, all exact-head jobs successful; the Codex review had no findings).
- [x] **SEC-RUST-001 (P3)** — add a pinned Rust advisory scan to CI or document the chosen equivalent; the 2026-07-31 audit could not run `cargo audit` because it was not installed.
  - 2026-12-22: the first scan found 14 vulnerabilities in crates that ship with the app. 13 are fixed by compatible updates; the scan now runs on every PR. [Audit](docs/security-audit-cargo.md). Delivered by [#301](https://github.com/yoyoCadence/AlphaFactorForge/pull/301) (head `6358ac1`/merge `1e7dd45`, workflow 51055140879, all eight exact-head jobs successful; the Codex review had no findings).
- [x] **SEC-RUST-SQLITE-001 (P2)** — upgrade the bundled SQLite to 3.54.0 or later (RUSTSEC-2026-0459) with a major `rusqlite` upgrade from 0.31. It changes the engine under every stored result: compare the stored values and the migrations before and after, then remove the entry in `src-tauri/.cargo/audit.toml`.
  - 2026-12-22: SQLite 3.55.0 through `rusqlite` 0.44. The same work with both versions stores the same values, and each opens the other's workspace. [Audit](docs/security-audit-cargo.md). Delivered by [#302](https://github.com/yoyoCadence/AlphaFactorForge/pull/302) (head `440544b`/merge `591367d`, workflow 51057958237, all exact-head jobs successful; the Codex review had no findings).

#### Accepted contracts requiring an explicit decision before code changes

- [x] **INTERVAL-CONTRACT-001** — decide whether unknown/alias intervals remain the intentionally tested daily fallback or become a strict canonical interval set. If changed, version the contract, update TS/Rust parity fixtures and annualization tests, and record the behavior change in `CHANGELOG.md`; do not fold this decision silently into DATA-QUALITY-001.
  - 2026-12-23: an unknown interval is refused by backtests, benchmarks, discovery and evaluations. All use the seven intervals of `market-interval-v1`. [Handoff](handoffs/2026-12-23-interval-contract-v1.md). Delivered by [#323](https://github.com/yoyoCadence/AlphaFactorForge/pull/323) (head `d777345`/merge `735123b`, workflow 51256305438, all exact-head jobs successful; the Codex review had no findings).
- [x] **DECISION-ZERO-TRADE-001** (done with Gate v2, see Next) — decide whether a zero-trade candidate should continue to fail Random Entry/run execution under `random-entry-v1`, or become a persisted Gate rejection with explicit insufficient-evidence status. Any implementation requires coordinated Random Entry/Gate/record contract versioning and mixed/all-zero runner tests.

### Legacy-parity gaps (split out of the UI port umbrella, 2026-07-30)

These were named inside the UI port entry and must not be buried by closing it. They stay in Backlog — naming a deferred gap does not schedule it, and none of them blocks the runner slices. Promoting any of them to Next is a product decision.

- [ ] **PARITY-001** — core STOCH indicator, then the `stoch*` params signals and blocks operands that have been deferred since Slice 1/4a.
- [x] **PARITY-002** — backend candle fetch command. The webview CSP is `default-src 'self'`, so live exchange `fetch` cannot come from the frontend; today data arrives only via file/JSON import or the seeded sample seam.
  - 2026-12-22: the dataset section downloads BTCUSDT and ETHUSDT from Binance through the P07 retrieval. Not tried against the real Binance yet. [Handoff](handoffs/2026-12-22-parity-002-download-v1.md). Delivered by [#314](https://github.com/yoyoCadence/AlphaFactorForge/pull/314) (head `b41e029`/merge `76ede35`, workflow 51122854136, all exact-head jobs successful; the Codex review's one finding, a cancel during the last file, was fixed in the PR).
  - 2026-12-22, follow-up: a download that began before the page loaded is shown and can be cancelled, and the keyboard focus no longer gets lost when a download ends. [Handoff](handoffs/2026-12-22-parity-002-form-v1.md). Delivered by [#318](https://github.com/yoyoCadence/AlphaFactorForge/pull/318) (head `4da7c7d`/merge `ab5a18f`, workflow 51175485547, all exact-head jobs successful; the Codex review had no findings).
- [x] **PARITY-003** — strategy delete in the library (left optional/deferred by Slice 7-3).
  - 2026-12-23: hidden instead of deleted, by the maintainer's decision. A saved strategy can leave the library list and come back; everything that refers to it stays. Agents have `strategy.setHidden`. [Handoff](handoffs/2026-12-23-hide-strategies-v1.md). Delivered by [#328](https://github.com/yoyoCadence/AlphaFactorForge/pull/328) (head `7c8f26e`/merge `7930973`, workflow 51369016413, all exact-head jobs successful; Codex did not review it: over its usage limit).

### Phase B: Discovery And Validation

- [ ] Implement Phase B validation foundations
  - [x] VAL-001: lock the pure deterministic 60/20/20 bar split and equal-embargo range contract.
  - [x] VAL-002: run the split plan through the backtest pipeline (Train + Validation segments only; Test never executed).
  - [x] VAL-003: usage-aware embargo derivation (max used-signal lookback + explicit holding allowance, recordable breakdown).
  - Keep Test hidden from ranking and prompts (holds so far: nothing runs or reads the Test segment).
  - Add walk-forward only after the basic split is stable.

- [ ] Implement Gate + Score and benchmarks
  - Gate: minimum trades, cost-adjusted average trade, rolling-window consistency, max drawdown, concentration limits, benchmark wins.
  - [x] GATE-001: §5.1 hard elimination gate as a pure judgment with explicit thresholds and fail-closed evidence.
  - [x] SCORE-001: §5.2 score-v1 ranking breakdown per the PR #61 handoff Resolution (regime component deferred to REGIME-001; Gate→Score orchestration remains with the runner).
  - Score: OOS CAGR, Sortino, Calmar, regime robustness, profit factor, consistency, complexity/turnover/data-mining penalties.
  - Benchmarks: Buy & Hold, SMA, RSI, Bollinger, Random Entry.
  - [x] BENCH-001: the four deterministic benchmarks (Buy & Hold, SMA 50/200, RSI 14 30/70, Bollinger 20/2) as a pure suite.
  - [x] BENCH-002: seeded Random Entry Monte Carlo with matched trade count + holding periods; returns the distribution + candidate percentile (no pass/fail — Gate owns the threshold).

- [ ] Add duplicate skip and result reuse
  - Use `strategy_hash`, `dataset_hash`, and segment.
  - Never retest the same strategy/data/segment combination unnecessarily.

- [x] Implement the Tauri backend discovery job runner (completed by RUNNER-CONFIG-001, RUNNER-STORE-001, and RUNNER-EXEC-001; detailed entries are under Done)
  - Support start, pause, resume, cancel, checkpoint, and progress events.
  - Keep heavy discovery off the UI thread and out of the Web Worker.
  - Persist run/job progress in SQLite.

- [x] Build Results Explorer UI — completed as plan phase P01 (2026-09-16); see the Done section.
  - [x] Show Validation ranking only by default (gate-passed by persisted score, then gate-failed, newest first).
  - [x] Filters (strategy / dataset / gate), record detail (contracts, fingerprints, embargo + Train/Validation ranges, all eight Gate criteria, Score components/penalties, benchmark net returns + Random Entry), latest Train/Validation summaries, and on-demand trades.
  - [x] Keep Test hidden: `test` segment rows are filtered by the reader and the split plan's Test range is never rendered.
  - Deferred (not in P01): DSL tree inspection (no executable DSL yet — P11), benchmark *deltas* beyond the persisted net returns, and service reconnection / provenance / stable-selection extensions (ABC-12 / P21).

- [ ] Implement minimum strategy lifecycle
  - `candidate -> validated -> rejected`.
  - Defer `paper_live`, `promoted`, and `quarantined` automation to Phase D.

### Phase C: Minimal AI Strategy Lab

- [ ] Implement secure AI key storage
  - Store AI API keys only through OS keychain/secure storage.
  - Frontend may set/check/delete key status but must never read key values back.

- [ ] Add backend AI connection test
  - Route all AI calls through Tauri backend commands.
  - Handle rate limits, retries, and quota errors in backend.

- [ ] Implement JSON Strategy DSL generation and validation
  - AI may output JSON DSL only.
  - Validate via whitelist schema and suspicious-token checks.
  - Mirror validator behavior in Rust for defense in depth.

- [ ] Add manual approval before AI strategies enter the queue
  - Save prompt/raw/parsed/validation records in `ai_generations`.
  - Approved strategies become `strategy_def(source=ai, type=ai_dsl)`.

### Deferred / Optional Product Work

- [ ] Walk-forward analysis beyond the initial split.
- [ ] Multi-asset portfolio backtesting. (C08 in the AlphaBTC transfer handoff informs it; not an ABC item — see that section's closing note.)
- [ ] Alerts and webhooks.
- [ ] Paper-live forward test flow. (Specification: ABC-10.)
- [ ] Hidden Test one-time reveal and promotion flow. (Specification: ABC-07.)
- [ ] Strategy clustering and family refinement.
- [ ] Meme/low-liquidity risk filters and dynamic slippage.
- [ ] Full closed-loop AI automation. (Specification: ABC-14.)

## Done

Tasks that were finished up to 2026-12-30 are in [docs/history](docs/history/tasks-done-until-2026-12-30.md). Later ones stay
where they were planned, with the link to their handoff.

## Legacy PWA Feature Map

This section preserves the useful planning content from the former `task.md`. It describes what the prototype already demonstrated, not what has been ported to Tauri.

### Market Data

- Historical candles and live prices via Binance / OKX / Coinbase fallback.
- Multiple intervals: 1m / 3m / 5m / 15m / 1h / 4h / 1d.
- Manual data source selection and visible active source.
- Deep historical paging: 500 / 2000 / 5000 / max available.
- Dataset export/import as JSON/CSV for reproducible frozen backtests.

### Strategy Definition

- Params mode.
- Rule-block mode.
- Manual JavaScript expression code mode.
- Built-in example strategies for learning/testing.
- Indicator operands include MA, EMA, RSI, MACD, Bollinger, ATR, stochastic, volume MA, and price fields.

### Execution Model

- Fees/commission.
- Slippage.
- Position sizing.
- Fill assumption: current close vs next open.
- Direction: long, short, both/reversal.
- Stop-loss / take-profit.
- Bar Magnifier for intrabar SL/TP ordering.
- No-future-function discipline by using closed-bar data.

### Performance And Analysis

- Net return, buy-and-hold comparison, win rate, trade count, max drawdown, profit factor, average trade, ending equity.
- Sharpe, Sortino, Calmar.
- Average win/loss, win/loss ratio, expectancy, max win/loss streaks, largest win/loss, average holding bars, time in market.
- Equity curve, buy-and-hold overlay, underwater drawdown.
- Round-trip trade table with MAE/MFE.
- Focus Data mode that collapses the chart and enlarges statistics.

### Robustness And Workflow

- Real date-range backtesting.
- Holdout / sample-out comparison.
- Parameter sweep heatmap.
- Bar Replay.
- Strategy library in localStorage.
- Backtest report JSON export and trade CSV export.

### Remaining Legacy/PWA Options

- Walk-forward analysis.
- Multi-asset portfolio backtesting.
- Alerts/webhooks.
- Service Worker if the PWA line is kept alive.

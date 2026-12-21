# Handoff: the DSL name scan no longer refuses ordinary words (DSL-NAME-FALSEPOS-001)

Date: 2026-12-20
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Origin: 2026-10-13 project review A12, `tasks.md` Backlog. The maintainer picked it on 2026-12-20.
Status: locally verified; the delivery PR records CI and merge

## Problem

The suspicious-token scan lowercased the whole DSL payload and refused it if any of 26
words appeared anywhere. `name` is the payload's only free text: every other string is a
whitelisted enum or an identifier. So names like "Rolling window breakout", "Process
momentum" or "Import/export flow" were refused. This session hit it while writing a v2
fixture case. P15's AI-authored names would hit it constantly.

## Change (TS `validator.ts`, Rust `dsl.rs`, identical)

- The general scan runs over the payload with `name` blanked.
- `name` gets its own list, `NAME_SUSPICIOUS`, of code-shaped tokens:
  - calls: `eval(`, `fetch(`, `import(`, `require(`, `function(`, `while(`, `for(`,
    `constructor(`;
  - member access: `window.`, `document.`, `process.`, `fs.`, `.prototype`,
    `prototype.`, `.constructor`;
  - other code identifiers and syntax: `=>`, backtick, `__proto__`, `settimeout`,
    `setinterval`, `xmlhttp`, `readfile`, `writefile`, `localstorage`,
    `sessionstorage`, `globalthis`, `child_process`, `new function`.
- Refusals read `suspicious token in name: "<token>"`.
- **Why it can only widen admission.** Every name token contains a general token, so a
  name the new scan refuses was refused before. Tokens cannot span the blanked `name`,
  because none contains JSON punctuation. Stored documents are re-validated on resume and
  execution, so tightening would have broken existing runs.
- **Out of scope.** Parameter names keep the general scan; for example a parameter named
  `window` is still refused. That is a possible follow-up, and the board notes it.

## Verification

- **Shared fixture** `fixtures/rs-core/strategy-dsl-name-scan-v1.json`:
  - 12 names now admitted, under both DSL versions. Each was refused by the old scan,
    which the tests assert.
  - 12 code-shaped names still refused, each with its exact token.
  - Both languages test against it.
- **Properties, in both languages:**
  - every name token contains a general token;
  - parameter names are still scanned.
- **TS only:** 3,000 seeded random names (more than 200 refused) show that a refusal by
  the new scan implies a refusal by the old one.
- **Mutants.** 10 (5 TS, 5 Rust), all caught:
  - name still in the general scan;
  - name scan off;
  - a name token dropped;
  - a word-only name token;
  - a token outside the old list.
- **Full suites.**
  - TS `npm test`: 1261 passed; typecheck and build pass.
  - Rust `cargo test --locked`: 304 (1 ignored) + 954 + 5 = 1263 passed, every P13c test
    included. After the Codex fix: 305 + 954 + 5 = 1264 passed.
  - Clippy shows no warning in `dsl.rs`. The headless build passes. `rustfmt` adds no new
    diff.

## Codex review of `27cc16e` (P2), fixed in the PR

- **The finding.** The first head blanked `name` by cloning the whole payload, a second
  `Value` clone per DSL. `CandidateStrategy::parse` already clones the DSL once, and P13c's
  original warmup consumer reserves exactly that one clone (`clones: n` in
  `original_lineage/warmup.rs`) against an enforced whole-stage limit. So the extra clone
  broke that bound. Verified in the code.
- **The fix.** The general scan now reads each root key and value separately, skipping a
  string `name`, and clones nothing.
  - No token contains JSON punctuation, so the pieces match exactly what the whole
    serialized payload would.
  - `the_piecewise_payload_scan_matches_scanning_the_blanked_payload` pins this
    equivalence over the v1 fixture, smuggled keys, parameters and unknown fields,
    non-string and missing names, non-object input, and 200 random trees.
  - Three more mutants are caught: keys not scanned, a non-string `name` skipped, a string
    `name` scanned too.
- **What no test pins.** Behavior tests cannot count clones. The code comment states the
  one-clone budget, so a reviewer has to keep it that way.

## Note for the P13c owner

`docs/plans/research-original-warmup-consumer-v1.md` charges DSL validation as "all 26
suspicious-token scans" plus textual copies within 16·J. After the Codex fix, validation
makes **no extra `Value` clone**. It serializes each root value separately (about J bytes
in total, as before), and also scans the lowercased name (≤ J) with 28 tokens. The textual
work is still O(J); this session estimates it stays inside the 16·J copy allowance. The
contract wording "26 scans" is that owner's to update.

## Resolution

- **Delivered** by [#280](https://github.com/yoyoCadence/AlphaFactorForge/pull/280): head
  `936b52d`, merge `8f9cf3b`.
- **CI.** Workflow 50633684332 ran seven exact-head jobs, all successful.
- **Review.** Codex's P2 finding (an extra payload clone breaking P13c's clone reservation)
  was fixed in `936b52d`, and its thread was resolved.

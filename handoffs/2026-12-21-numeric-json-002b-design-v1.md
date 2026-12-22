# Handoff: numeric JSON at runtime boundaries (NUMERIC-JSON-002b design)

Date: 2026-12-21
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Design: [`docs/plans/numeric-json-002b-v1.md`](../docs/plans/numeric-json-002b-v1.md)
Status: design (Mode A, docs only); implementation waits for the maintainer's decisions D1–D3

## Why now

The maintainer picked NUMERIC-JSON-002 on 2026-12-21. NUMERIC-JSON-002a (#166) had fixed
manual save and load. The parent task kept discovery (admission and resume), idempotent
requests, dataset import and artifact replay. At the time those were exposure only, never
reproduced.

## What the design finds

- **Frequency** (fixed-seed probes, 1M samples each, release build). The default serde_json
  parser:
  - misreads 29.1% of 17-significant-digit decimals;
  - misreads 9.9% of the shortest form of random f64s;
  - misreads 0 decimals of up to 10 digits;
  - drifts in 5.5% of "default read → write → default read" round trips.
- **Two confirmed failures**, reproduced in temporary tests that were removed and not
  committed:
  - **Discovery start** fails with "strategy identity mismatch", writing nothing. This
    happens when a config value does not survive the runner's write of an unmarked
    candidate definition and the repository's re-read with the default parser. It was
    seen both through the JSON transport (fee `0.0097041736903000409`) and in process
    (`0.0076775681202877035`).
  - **Agents** can `strategy.save` a fee of `0.0076775681202877035`, because the save uses
    the 002a rounded markers, but `evaluation.run` on that strategy then fails with
    `Validation: strategy identity mismatch`.
- **Derived, not reproduced.** A config-only float, such as an axis bound, can drift when
  resume re-reads `config_json`, and that would strand a paused run.
- **No change needed for:**
  - idempotency, which is deterministic per build;
  - dataset import: market data is short decimals, and the agent import is self-consistent;
  - artifacts, which are byte-verified and read with the rounded reader.

## Proposal (pending D1–D3)

- **C: an admission guard on new runs**, with no version, identity or contract change.
  - In `start_inner`, after parse and enumeration and before any write, perform the exact
    "write → default re-read" round trip on every candidate definition and on the whole
    config.
  - Refuse when any number changes, naming the path and value and advising at most 15
    significant digits.
  - Agent `strategy.save` gets the same check.
  - It refuses only what fails today or would fail at resume.
- **B: a versioned, correctly rounded runner contract**, deferred. It would mark candidate
  definitions and carry configs as text. That changes every new candidate identity and the
  desktop command signature, and P13c's original producers model unmarked candidates.
- **Not adopted:** a global `float_roundtrip` (it reinterprets legacy reads) and silent
  rounding (it silently changes semantics).

## Verification

Docs only. Each fact in the design §1 was checked against the named sources at `main` @
`8f9cf3b`:
- `candidate_strategy_def`;
- `dispatch_research_command(envelope: Value)`;
- control API `from_slice`;
- `payload_hash`;
- the resume path.

The probe method is in design §5.1.

## Next

The maintainer decides D1–D3 (design §8). Then 002b-1 (the guard plus docs) follows as one
PR.

## Resolution (added when acted on)

- 2026-12-21: the design merged as [#282](https://github.com/yoyoCadence/AlphaFactorForge/pull/282)
  (head `f0929b3`, merge `2b862ad`, workflow 50791097515, seven exact-head jobs all
  successful, no Codex findings).
- 2026-12-22: the maintainer accepted D1 (guard C), D2 (agent saves refuse too) and D3
  (close the parent after 002b-1; option B becomes a separate task).
- 2026-12-22: 002b-1 implemented; see
  [its handoff](2026-12-22-numeric-json-002b1-guard-v1.md). It corrects this handoff in two
  places: a failed multi-candidate start did leave orphan `strategy_def` rows, and ordinary
  fractional sweeps fail too, not only 17-digit decimals (design §9).

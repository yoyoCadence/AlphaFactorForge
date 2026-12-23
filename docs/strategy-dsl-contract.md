# Executable Strategy DSL (`strategy-dsl-v1`, `strategy-dsl-v2`)

Status: v1 implemented in P11 (2026-09-22). v2 was added on 2026-12-19 by
DSL-WARMUP-NOT-001 (design: [`docs/plans/dsl-warmup-not-v1.md`](plans/dsl-warmup-not-v1.md)):
it has the same grammar and changes only how missing values are evaluated (see
[Evaluation](#evaluation)). New documents should use v2. This contract is pure and
versioned; it does not call an AI provider and does not add an automatic research
loop.

Owning implementations:

| Concern | TypeScript | Rust |
| --- | --- | --- |
| Schema / validation | `alpha-factor-forge/src/core/strategy-dsl/{schema,validator}.ts` | `alpha-factor-forge/src-tauri/src/discovery_core/dsl.rs` |
| Evaluation | `alpha-factor-forge/src/core/strategy-dsl/evaluator.ts` | `alpha-factor-forge/src-tauri/src/discovery_core/dsl.rs` |
| Shared acceptance | `alpha-factor-forge/fixtures/rs-core/strategy-dsl-v1.json` (v1, legacy lock) and `strategy-dsl-v2.json` (v2, from `scripts/author-strategy-dsl-v2-fixture.py`) | same fixtures |
| Runner admission | `discovery-config-v2` | `discovery_core/config.rs` |

The shared fixture contains six focused vocabulary groups in addition to the
parameterized cross and mixed-tree cases. Together they exercise every v1
indicator and operator in both evaluators, and every valid case requires both
`true` and `false` in its entry and exit signals so a constant result cannot
masquerade as parity.

## Executable surface

Both versions use only the unambiguous single-series intersection already
implemented by both cores:

- Indicators: `EMA`, `SMA`, `WMA`, `RSI`, `ROC`, `ATR`, `STDDEV`, `HIGHEST`,
  `LOWEST`, plus raw `CLOSE`, `OPEN`, `HIGH`, `LOW`, `HLC3`.
- Sources: `CLOSE`, `OPEN`, `HIGH`, `LOW`, `HLC3`, `VOLUME`.
- Arithmetic: `ADD`, `SUB`, `MUL`, `DIV`, `ABS`, `MIN`, `MAX`, `CLAMP`.
- Comparison: `GT`, `LT`, `GTE`, `LTE`, `CROSS_UP`, `CROSS_DOWN`.
- Logic: `AND`, `OR`, `NOT`.
- Causal time operations: `SHIFT`, `RISING`, `FALLING`; every offset is an
  integer in `[1, 400]`, so `SHIFT(..., 1)` can express the previous bar.
  There is no zero, future, or negative shift.
- Constant: `CONST`.

MACD and Bollinger Bands exist in both indicator libraries but produce more
than one series. They are deliberately not executable in v1 because the DSL
does not yet define an output selector. The larger historical design whitelist
is not an execution promise; each addition requires a contract bump or a
backward-compatible, both-language parity extension.

## Admission rules

The root must contain exactly `version`, `name`, `params`, `entry`, and `exit`.
`version` is `strategy-dsl-v1` or `strategy-dsl-v2`; entry and exit must type-check as boolean.

Validation rejects before execution:

- unknown fields, indicators, operators, sources, parameter references, or
  contract versions;
- wrong operator arity or numeric/boolean operand types;
- non-finite constants/defaults and constants outside ±1e9;
- indicator periods outside integer `[2, 400]`, or causal time-operation
  offsets outside integer `[1, 400]`;
- AST depth over 8 or total entry+exit node count over 64;
- code/IO/network/import-like tokens anywhere in the JSON payload.

Parameter entries are either a finite fixed number or an exact
`{type,min,max,default}` object. An `int` spec requires safe-integer bounds and
default. Evaluation uses the frozen fixed value/default; P11 does not tune DSL
parameters.

Warm-up numeric values are `NaN`. Division by zero yields `NaN`, as does `ROC`
over a zero base. Both evaluators derive and return the maximum causal signal
lookback, and both run every document through one evaluator, so the two
versions cannot drift apart except where their meaning differs.

## Evaluation

v1 and v2 share every grammar, admission, limit and lookback rule. They differ
only in what a comparison on a non-finite value means.

**v1 (legacy).** Such a comparison is `false`. `NOT` then turns it into `true`,
so `NOT(RSI > 70)` fires on every warm-up bar, and on any mid-series bar where
`DIV` divides by zero. v1 documents keep this meaning forever, so stored v1
results replay bit for bit. Do not use v1 for new documents.

**v2 (three-valued).** Such a comparison is *unknown*, and logic follows Kleene:

| Node | v2 rule |
| --- | --- |
| `GT`, `LT`, `GTE`, `LTE` | unknown if either side is not finite |
| `CROSS_UP`, `CROSS_DOWN` | Kleene `AND` of the previous bar's comparison (`LTE` / `GTE`) and the current bar's (`GT` / `LT`); bar 0 has no previous bar, so it is unknown. A current bar that cannot cross is `false` even when the previous bar is unknown |
| `RISING`, `FALLING` (n) | unknown before bar n; otherwise the Kleene `AND` over the window's pairs, where a pair with a non-finite value is unknown |
| `SHIFT` (boolean, n) | unknown before bar n |
| `AND` | `false` if either side is `false`; else unknown if either is unknown; else `true` |
| `OR` | `true` if either side is `true`; else unknown if either is unknown; else `false` |
| `NOT` | swaps `true` and `false`; unknown stays unknown |
| root (entry / exit) | the signal fires only on `true` |

Two properties follow, and both evaluators test them:

- **P1.** A document without `NOT` fires identically under v1 and v2. Mapping
  unknown to `false` commutes with `AND` and `OR` but not with `NOT`, and DSL
  types allow no other way to negate.
- **P2.** Under v2, `NOT(a > b)` equals `a <= b` on every bar, and De Morgan's
  laws hold. Under v1 they differ on warm-up bars.

## Runner envelope

Existing `discovery-config-v1` remains byte-for-byte params-only. A fixed DSL
candidate uses `discovery-config-v2`, pins `enumeration: discovery-enumeration-v2`,
and uses `presetVersion: discovery-dsl-preset-v1`. `contracts.strategyDsl` pins
`strategy-dsl-v1` or `strategy-dsl-v2`, and every DSL base's `dsl.version` must
equal the pin; a mismatch is refused. P13c confirmation still accepts only the v1
pin, so a v2 run is refused there, failing closed, until its owner adds v2.

**Admission of new runs (DSL-WARMUP-NOT-001 S3).** Every new run (`discovery.start`,
campaign starts) refuses a DSL base whose document is `strategy-dsl-v1` and uses `NOT`
anywhere in its entry or exit, with an error that points to v2. This applies only to the
start path: an existing run created before the rule resumes with its own v1 meaning, and
stored v1 results replay unchanged. v1 documents without `NOT` stay admitted, because P1
guarantees they fire identically under v2.

New runs also refuse a number that the runner's storage would change
(NUMERIC-JSON-002b); write DSL params, constants and costs with at most 15
significant digits ([config contract](discovery-config-contract.md)). Example
envelope:

```jsonc
{
  "mode": "dsl",
  "dsl": {
    "version": "strategy-dsl-v2",
    "name": "SMA cross",
    "params": { "fast": 10, "slow": 30 },
    "entry": { "op": "CROSS_UP", "args": [
      { "ind": "SMA", "src": "CLOSE", "len": "$fast" },
      { "ind": "SMA", "src": "CLOSE", "len": "$slow" }
    ]},
    "exit": { "op": "CROSS_DOWN", "args": [
      { "ind": "SMA", "src": "CLOSE", "len": "$fast" },
      { "ind": "SMA", "src": "CLOSE", "len": "$slow" }
    ]}
  },
  "slPct": 2,
  "tpPct": 4,
  "feePct": 0.05,
  "slipPct": 0.02,
  "sizePct": 100,
  "fillMode": "nextOpen",
  "direction": "long"
}
```

The base's `axes` must be empty. Risk, costs, sizing, fill mode, and direction
are outside the DSL and frozen for the candidate. The config parser validates
the DSL before enumeration; execution validates it again. An admitted DSL is
persisted as `strategy_def.type = dsl` with `dsl_json` and parameter schema,
and its P05 hypothesis/attempt lineage is created in the same enqueue
transaction before worker execution.

The `validate_strategy_dsl` Tauri command returns the structured validation
report for preview. `generate_strategy_dsl` and all provider/AI behavior remain
P15; no P11 path automatically approves or queues model output.

The suspicious-token defence scans the whole payload, lowercased, for code, IO
and network tokens, **except `name`** (DSL-NAME-FALSEPOS-001, 2026-12-20).
`name` is the only free-text field; every other string is a whitelisted enum or
an identifier. The word list refused ordinary names such as "Rolling window
breakout" or "Process momentum", so `name` is scanned with code-shaped tokens
only: calls and member access such as `eval(`, `fetch(`, `import(`, `window.`,
`process.`, `fs.`, `.prototype`, plus `=>`, backtick, `__proto__`, `settimeout`
and similar.

Every name token contains a token of the general list, so the change only
admits more: no document the old scan accepted is refused now. That matters
because stored documents are re-validated on resume and execution. Both
validators share `fixtures/rs-core/strategy-dsl-name-scan-v1.json`, which lists
names now admitted and code-shaped names still refused. Parameter names are
still scanned with the general list.

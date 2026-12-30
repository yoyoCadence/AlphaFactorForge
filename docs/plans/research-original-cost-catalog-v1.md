# P13c-4b-4a cost profile catalog contract, slice C (spot crypto)

Status: Mode A, design only. Baseline `main` @ `fdab3b2`. Follows the
[action/cost scope note](research-original-action-cost-scope-v1.md): option A (a code-frozen
catalog), delivered first as slice C. No code, migration, `RegisteredSource`,
`numericCostsHash` or `sourceEvidenceHash` follows from this document alone.

## 1. What the confirmation record already requires

The pure confirmation batch ([contracts v1](../research-confirmation-contracts-v1.md) §2,
`discovery_core/confirmation_contracts.rs` `DataBinding`) carries, for the data a batch ran
on: `costProfileId` (1 to 128 ASCII letters, digits or `-_.:/`), `costProfileHash` (64
lowercase hex), `numericCostsHash` (64 lowercase hex) and `corporateActionsHash` (nullable;
required unless the instrument's market is crypto). The
[source reference contract](research-source-reference-observation-v1.md) §4 fixes how two of
them must be derived:

- `costProfileHash` and `corporateActionsHash`: from actual immutable supported original
  documents, never from a version string or a synthesised document.
- `numericCostsHash = H("p13-numeric-costs-bits-v1", [fee_pct f64 bits u64be, slip_pct f64
  bits u64be])`, with `H` the framing of that contract (SHA-256 of the ASCII domain, a zero
  byte, the part count and each part as u64 big-endian length plus bytes); finite,
  nonnegative and consistent with the run config and the authenticated cost profile.

This contract supplies the missing "supported original" for slice C.

## 2. Slice C scope

- Instruments whose market is `crypto` (spot pairs). ETFs refuse: no corporate-action
  document exists yet, and `corporateActionsHash` must then be non-null.
- `corporateActionsHash` is `null`, and the snapshot's `corporate_action_version` must be
  NULL: a crypto snapshot that names a corporate-action label refuses rather than having the
  label ignored.
- One catalog entry. Every other `cost_profile_version`, including `cost-profile-v1` (whose
  numbers the maintainer could not give), refuses. Nothing is migrated or rewritten.

## 3. The catalog entry: two readings (maintainer decision)

Decision (2026-12-27): **R1**.

A cost profile has to say what the run's costs mean. Two readings fit the record:

**R1. Model profile (recommended).** The profile fixes the cost model and no numbers: a
commission of `feePct` percent and a slippage of `slipPct` percent of traded notional, each
applied as the engine applies them today, with no transaction tax, funding or borrow cost.
The numbers are the run's own, bound by `numericCostsHash` and checked against the run config
(below). This describes exactly what the engine did, guesses no venue's fees, and lets each
campaign keep its chosen costs. Its weakness: it does not say the costs were realistic.

**R2. Number profile.** The profile also fixes `feePct` and `slipPct` (for example a venue's
taker fee and a slippage allowance), and a run qualifies only if its costs equal them bit for
bit. This says more, but the maintainer has to pick the numbers, and runs with other costs
refuse.

R1 is recommended for slice C: it needs no numbers nobody has given, and a later R2 entry can
be added to the same catalog without changing R1's identity.

Under R1 the entry is the document:

```json
{
  "version": "cost-profile-catalog-v1",
  "id": "crypto-spot-commission-slippage-v1",
  "markets": ["crypto"],
  "components": [
    { "name": "commission", "unit": "percent-of-notional", "source": "benchmarkCosts.feePct" },
    { "name": "slippage", "unit": "percent-of-notional", "source": "benchmarkCosts.slipPct" }
  ],
  "excluded": ["transaction-tax", "funding", "borrow"]
}
```

`costProfileId` is its `id`. `costProfileHash` is the SHA-256 of its existing canonical JSON
bytes (`research::canonical_json`), the same rule the calendar and instrument documents use.
The document lives in code as a constant and in an independent fixture that pins its bytes
and hash; neither is read from the workspace.

## 4. What confirmation checks

In the market consumer's order, after the snapshot and instrument are verified:

1. The instrument's market is `crypto`, else refuse.
2. The snapshot's `corporate_action_version` is NULL, else refuse.
3. The snapshot's `cost_profile_version` equals a catalog `id` exactly (no trimming, no
   aliases), else refuse. `cost-profile-v1` therefore refuses.
4. The run config's `benchmarkCosts.feePct` and `slipPct`, read with the config's own parser,
   are finite and nonnegative, and their f64 bits equal the admission's frozen `fee_pct` and
   `slip_pct` read back from SQLite `REAL`. A difference refuses: the numeric-JSON work may
   show that some stored values do not round-trip, and those runs then refuse rather than
   being repaired. (Every base's `feePct`/`slipPct` already equals `benchmarkCosts`, checked
   by the config parser.)
5. Under R2 only: those bits also equal the catalog entry's numbers.

Then `costProfileId`, `costProfileHash` and `numericCostsHash` are produced from the catalog
entry and the checked bits; `corporateActionsHash` is `null`. One static diagnostic,
`original_cost_profile_invalid`; reasons are a `cfg(test)` tap.

## 5. Producers

No producer changes in slice C. A user or the CLI already chooses the snapshot's cost label;
writing `crypto-spot-commission-slippage-v1` instead of `cost-profile-v1` is what lets a new
snapshot qualify. A later slice may make the producers offer only catalog labels; that is a
behaviour change and gets its own contract.

## 6. Independent fixture and implementation gates

Before code: a Python author and a Node verifier (the earlier contracts' pattern) freeze the
catalog document bytes and hash, the `numericCostsHash` of chosen bit patterns (including
`0.0`, `-0.0` refused as negative zero or accepted as zero, to be decided with the numeric
audit, and a value that does not round-trip through `REAL`), and the refusal order.

The implementation adds, on real workspaces from the original producers:

- a spot crypto family with the catalog label confirms and yields the three hashes;
- refusals at their check: an ETF, a crypto snapshot with a corporate-action label,
  `cost-profile-v1`, an unknown label, a label with surrounding spaces, admission costs whose
  bits differ from the config's, a negative or non-finite cost;
- mutants that must fail: hashing the label instead of the document, trimming the label,
  comparing costs as decimal text, skipping the admission comparison, accepting an ETF.

## 7. Questions for the maintainer

1. R1 or R2? **Decided 2026-12-27: R1** (the maintainer: "選 R1"). The research cost numbers the
   maintainer confirmed the same day are in `docs/research-costs-v1.md` (#345).
2. Is the entry id `crypto-spot-commission-slippage-v1` acceptable?

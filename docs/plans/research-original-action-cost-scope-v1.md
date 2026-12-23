# P13c-4 after input pinning: what remains, and the action/cost originals scope note

Status: Mode A, docs only. Baseline `main` @ `6f8698d` (after #276 and #287). No code, no
migration, no `RegisteredSource`, `numericCostsHash` or `sourceEvidenceHash`.
Decision 2026-12-23 (maintainer: "選 A 先做 C"): option A, delivered as C first. What
`cost-profile-v1` stood for was not answered, so existing snapshots stay refused and only
snapshots written with a catalog label can qualify; no numbers are guessed for it.

## 1. Where P13c-4 stands

The [final-admission order](research-final-admission-implementation-v1.md#3-remaining-bounded-slices)
is 4a, 4b, 4c, 4d, 4e, each with its own contract before code.

- **4a** transaction-owned observations: delivered.
- **4b** workspace and input observation: 4b-1 (workspace observations), 4b-2 (original
  source rows, lineage, warmup, market and trial consumers) and 4b-3 (input pinning: files,
  candles, occupied support, the operation and `pin_stale`, #267, #268, #269, #276) are
  delivered. Parent 4b is still incomplete: the
  [semantic adapter matrix](research-original-semantic-adapters-v1.md) keeps "supported
  action and cost originals" open, to be "resolved with a separately scoped supported
  storage/input design".
- **4c** actual-share transaction preparation, **4d** private integrated registry admission
  and **4e** registry-first workspace projection: not started.

The input pinning and trial consumer contracts say the final recheck runs "in the 4d final
guard". That names where `recheck_source_rows_in` and `recheck_pinned` will run, not the next
slice: 4d needs 4c's actual-share preparation and the open 4b row first. So the next slice is
the action/cost originals, and this note scopes it.

## 2. What exists today

Verified at `6f8698d`:

| Fact | Where |
| --- | --- |
| A snapshot stores `cost_profile_version` and `corporate_action_version` as optional free text; NULL makes the snapshot degraded. | `migrations/0008_market_foundation.sql` (`market_snapshots`) |
| The snapshot producer marks only NULL as degraded (`cost_profile_unconfirmed`, and `corporate_actions_unverified` for ETFs); any non-empty label passes. | `src/market/snapshot.rs` `semantics_events` |
| Campaign admission requires a non-empty cost label, and a non-empty corporate-action label for ETFs; it never reads what the label means. | `src/research/campaign_snapshot.rs` |
| No table, document or code defines what `cost-profile-v1` (the label producers and tests use) contains. | repository-wide |
| The numbers a run uses are its config's `benchmarkCosts.feePct` and `slipPct`, frozen per admission as `REAL` `fee_pct` and `slip_pct`; the migration records "P06 cost-profile-v1 carries no numbers, so these are not cross-checked against the snapshot (recorded limitation)". | `src/discovery_core/config.rs`, `migrations/0010_campaign_admission.sql` |
| No corporate-action events (dividends, splits) are stored anywhere; spot crypto has none by definition. | repository-wide |
| The market consumer binds the two labels' bytes only (`measure.rs`), and the semantic adapter matrix forbids hashing a version string or synthesising empty originals as cost evidence. | `original_lineage/market/measure.rs`, semantic adapters §1 |

So the "originals" are missing, not unverified: the labels name nothing. Confirmation can
authenticate that the run used the costs it recorded, but nothing says those costs are the
profile the snapshot claims.

## 3. Options (maintainer decision)

**A. Code-frozen catalog, no migration.** Each supported cost profile and corporate-action
version becomes an immutable document in code, pinned by an independent fixture (the way the
calendar and instrument formats are frozen). A cost profile fixes commission, slippage and
transaction tax as exact numbers. Confirmation accepts a snapshot only when its label is in
the catalog and the run's frozen `fee_pct`/`slip_pct` bits equal the profile's; any other
label refuses. Custom user profiles stay unsupported (refused, never guessed). ETFs need a
corporate-action catalog entry that states which adjustments the price basis already
includes; without one they refuse.

**B. Stored originals, with a migration.** New immutable tables hold cost profile documents
and corporate-action event sets, written by the producers and referenced by content hash from
new snapshots. Old snapshots keep their bare labels and refuse. This is the general solution
but changes the production schema and the producers, so it waits for the maintainer at a
computer (the agreed merge rule holds migrations).

**C. Narrowest first slice of A.** Support only spot crypto (no corporate actions) with one
frozen cost profile whose numbers must equal the run's frozen costs; ETFs and every other
label refuse. It can ship first and grow into A.

**Recommendation: A, delivered as C first.** It adds no migration, refuses instead of
guessing, keeps B open for later, and unblocks the crypto families the controls already use.
The decision also fixes what `cost-profile-v1` means for existing snapshots; if the maintainer
cannot say what numbers it stood for, existing snapshots stay refused and only new ones
(written with a catalog label) qualify.

## 4. Source questions before the contract

1. Which numbers did `cost-profile-v1` stand for when users chose it (commission, slippage,
   tax per market)? If unknown, existing snapshots stay refused.
2. Do the frozen `REAL` `fee_pct`/`slip_pct` columns reproduce the config's `feePct`/`slipPct`
   bits exactly? The open [numeric audit](../numeric-json-identity-audit-v1.md) and the
   NUMERIC-JSON work (#284 and later) bear on this; compare bits, never decimal text.
3. Which price basis does each ETF source deliver (raw, split-adjusted, total return), and is
   that already recorded per snapshot (`price_basis`)?
4. Is transaction tax part of the profile or of the venue (Taiwan ETF sell tax)?
5. Does any existing consumer read `cost_profile_version` beyond requiring it to be non-empty?

## 5. Order after this note

1. Maintainer chooses A, B or C, and answers question 1.
2. Action/cost contract and independent fixture (Mode A), then its implementation (Mode B);
   parent 4b completes.
3. 4c actual-share preparation: its own contract first. It touches alpha share history, not
   inputs, so its scope note may be written while step 2 is reviewed.
4. 4d integrated registry admission (the final guard that runs `recheck_source_rows_in` and
   `recheck_pinned` and hands the pinned copies to the runner), then 4e.

Activation stays unavailable throughout
([parent §5](research-final-admission-implementation-v1.md#5-activation-remains-unavailable)).

# P13c-4b-2c-5b-design-2b trial consumer joint work contract v1

Status: design only (docs and unconsumed data). Baseline `main` @ `49cb3d0`.
Amended 2026-12-13 (maintainer, option 1): the split identity is reserved at its widest form
(§3, §4), because its exact size needs the embargo, which only warmup derives after the gate.
Amended 2026-12-13 (implementation): §6 records how the exact/+1 runs were actually built.

This contract freezes how the bounded trial consumer measures, reserves and spends its
work. It follows the scope note
([2026-12-10 design-2 scope](../../handoffs/2026-12-10-p13c4b2c5b-design2-scope-v1.md))
and the coupled corpus v2
([research-original-coupled-trial-corpus-v2.md](research-original-coupled-trial-corpus-v2.md)).
It changes no runtime, schema or existing fixture.

## 1. One composed entry

The trial consumer is the only semantic entry for a campaign run's trial lineage. It takes
three inputs together:

- the sealed workspace graph (`SourceRowsObservation`) and its single prepared lineage,
  warmup and market preparation, which it borrows;
- the sealed registry capture (`OriginalTrialRegistryRowsCapture`), which it reads whole;
- nothing else. It runs no SQL, opens no registry and calls no producer.

It does not stack the old observers, does not call `candidate_split_hashes` and does not
enumerate candidates a second time. Every value it needs from the workspace comes from the
prepared lineage:

| Need | Borrowed from |
| --- | --- |
| workspace ID | the graph root's `workspace.workspace_id` |
| enumerated candidates `m`, their indexes and attempt `trial_event_id`s | prepared lineage attempts |
| `strategyHash`, seeds | the prepared input fingerprint (materialized by the lineage preparation) |
| engine fingerprint | the prepared engine fingerprint (materialized by the lineage preparation) |
| hypothesis content hash | the lineage's hypothesis hash (already charged in lineage `Wl`) |
| dataset hash, snapshot, instrument | the market binding |
| split identity | reserved from the declaration before the gate (§3); built once per candidate after warmup from the single prepared plan, the declared `candle_count` and the warmup's own embargo derivation |

`candle_count` stays declared historical input. No source authority follows (§6).

## 2. Fixed stage order and refusal

| # | Stage | Reads | May refuse with |
| ---: | --- | --- | --- |
| 1 | `measure` | capture lengths and node counts, prepared values | arithmetic overflow |
| 2 | `joint_gate` | the measured totals | any joint P/P+E or whole-stage ceiling |
| 3 | `reserve` | nothing new | none |
| 4 | `warmup_market_verify` | unchanged existing order | the existing reasons |
| 5 | `global_validation` | every event and batch | `global_validation_broken` |
| 6 | `conflicts` | family and registry conflict rows (existence only) | `conflict_recorded` |
| 7 | `admission_batch` | the admission's `batch_id` | `admission_batch_missing` |
| 8 | `origin` | target batch and member events' `origin_registry_id` | `unsupported_target_origin` |
| 9 | `kind` | target member events' kind and origin | `unsupported_target_kind` |
| 10 | `identity` | target payloads' `workspaceId`, `familyId`, `requestId`, `idempotencyKey` | `target_identity_mismatch` |
| 11 | `market_links` | target payloads' `snapshotId`, `datasetHash` | `market_link_mismatch` |
| 12 | `membership` | member candidate indexes against the enumeration | `extra_batch_event`, `missing_member` |
| 13 | `attempt_links` | each attempt's `trial_event_id`, then field-by-field reconstruction | `attempt_event_link_mismatch` |
| 14 | `finish` | nothing new | none |

Rules:

- Stages 1 to 3 do no parse, hash, copy or output. Measurement uses the capture's retained
  lengths and node counts and the prepared values' lengths, without building any buffer.
- Every refusal reason in the corpus link order happens after the reservation. A refusal at
  stage 2 happens before any payload.
- The consumer returns one static diagnostic, `original_trial_invalid`, for every trial
  refusal. The reasons above are a `cfg(test)` tap for the corpus oracle only.
- No partial output: the observation exists only after stage 14.
- Stage 5 is the `verify_chain` equivalent over every captured event and batch: sequence
  continuity, `event_id_for(payload_json)`, one parse of each payload, column agreement
  (`familyId`, `kind`, `effective`, `idempotencyKey`), `next_chain` from the genesis of the
  local registry ID, one parse of each `members_json`, `batch_id_for`, sorted member
  comparison and orphan references. Unrelated history is never filtered.
- Stage 13 compares each target payload field by field with expected values: the borrowed
  hashes, `sha256(canonical seeds)`, `sha256(canonical engine)`, the split hash and the family
  ID. It does not construct a second payload. Because stage 5 already proved
  `event_id = event_id_for(payload)` and stage 13 matches the attempt's `trial_event_id`, every
  payload byte is authenticated, `requestId` included.

## 3. Quantities

All quantities are exact integers over the whole capture and the whole target. Charge
repeated cells at each occurrence. JSON node counts include containers and exclude object
keys. Stored payloads and members are canonical compact text, so their compact length
equals their original length whatever `serde_json` map order is in effect.

| Symbol | Definition |
| --- | --- |
| `n_e`, `n_b` | every captured `trial_events` and `trial_batches` row |
| `m` | enumerated target candidates |
| `rid` | the local registry ID (32 lower-hex bytes) |
| `Tt` | UTF-8 bytes of `rid`, plus every non-NULL text cell the consumer reads: events' `event_id`, `chain`, `payload_json`, `family_id`, `kind`, `idempotency_key`, `batch_id`, `origin_registry_id`; batches' `batch_id`, `family_id`, `members_json`, `origin_registry_id` |
| `Jd_t`, `Nd_t` | compact bytes and nodes of every payload and every members document |
| `It` | every document the trial work canonicalizes: each batch identity `{familyId, members, version}`, the family key `{instrumentId, version}`, and per candidate the canonical seeds, the canonical engine fingerprint and the wrapped split identity `{identity, version}` |
| `Ji_t` | summed canonical compact bytes of `It` |
| `Ni_t` | constructed nodes: `3 + N(members)` per batch, `3` for the family key, `2 + N(split identity)` per candidate (seeds and engine are borrowed, not constructed) |
| `R(split)` | the reserved split identity: the widest document `trial_split_identity` can build for the declaration. Declared values stay exact (`contracts`, `totalBars`, `holdingAllowanceBars`, the walk-forward declaration and the plan's declared counts). Every number the embargo decides takes 20 bytes (the widest `i64`/`u64`): the embargo derivation, every split count and range, the plan's `embargoBars`, `outerTrain`, `availableTrainBars`, `requiredTrainBars` and every fold. Every optional part takes its present form, `reasons` lists both reasons, `status` is `NOT_ELIGIBLE` and `folds` has `foldCount` folds |

The reservation uses `R(split)` in place of each built split identity in `Ji_t` and `Ni_t` (and
so in `Wt`, `Ct`, `At` and `Qt`); the fixture freezes it as `reservedTrialWork`. Everything
else in the reservation is exact. The exact work, with the split identities as built, is
frozen as `trialWork`.
| `St` | sort work: per batch `2 * ceil(log2(k + 1)) * Σ(key bytes + event ID bytes)` over its `k` members |

## 4. Complete composed work

Trial preparation adds no expansion: `Et = 0`. The parsed documents add to joint P:

- `Pt bytes = Σ payload bytes + Σ members bytes`
- `Pt nodes = Nd_t`

Joint `P` and `P+E` become old + market + trial, under the unchanged 33554432 bytes and
262144 nodes. The old warmup check `Qw ≤ old prepared P+E nodes` stays.

The trial work:

- `Wt = (24 + |rid|) + Σ_e |payload_e| + Σ_e (64 + |event_id_e|) + Ji_t`
  (genesis preimage, every event ID, every chain step, and every canonicalized identity)
- `Ct = 4*(Tt + Jd_t + Ji_t) + 64*(Nd_t + Ni_t) + 256*(n_e + n_b + m + 4) + Ot`
- `At = 16*(Tt + Jd_t + Ji_t) + 64*(Nd_t + Ni_t) + 256*(n_e + n_b + m + 4) + St`
- `Qt = Nd_t + 2*Ni_t`
- `Ot = 128 + 72*m` (target batch and family hashes, and per candidate one i64 and one hash)

| Whole post-preparation stage | Inclusive ceiling |
| --- | --- |
| Ww+Wm+Wt | 33554432 hash bytes |
| Cw+Cm+Ct | 67108864 copy units |
| Aw+Am+At | 268435456 analysis units |
| Qw+Qm+Qt | 262144 clone/construction nodes |
| Ow+Om+Ot | 4194304 output units |

Checked arithmetic; any overflow or overage refuses at stage 2. No second allowance, no
per-row reset, no truncation.

**Why these coefficients and not the market's.** The market consumer charges 32/128 per
byte, 4096 per node and 8192 per row, sized for a handful of small documents. The trial pass
scales with the whole registry. Its operations were audited from `verify_chain`:

- copies per text byte: payload parse, members parse, the `json!` clone of members, the
  canonical write and the `(key, event_id)` pairs — at most 4;
- analysis per text byte: parse scan, UTF-8 and escape checks, column and member
  comparisons — at most 16, with sorting charged separately in `St`;
- constructions: each payload and members node is parsed once (`Nd_t`), each constructed
  identity node at most twice (`2*Ni_t`).

**Guard test (maintainer decision, 2026-12-12).** The coefficients are a claim about the code,
and the code will change. So the implementation must ship a guard test that measures the trial
path's actual work and fails when any measured quantity exceeds what was reserved:

- `cfg(test)` counters at every trial-path site, each counted where it happens, never derived
  from the formulas: bytes hashed (W); bytes copied into a new `String`, `Vec` or `Value`,
  including canonical writes and the `(key, event_id)` pairs (C); bytes scanned or compared,
  including sort comparisons (A); `Value` nodes parsed, cloned or constructed (Q); output
  bytes written (O);
- for every corpus positive, every coherent refusal (up to its refusal stage), every lever
  point and every boundary recipe: `measured ≤ reserved` for W, C, A, Q and O, asserted per
  quantity, and `measured == reserved` for W outside the split part, P and O, which have no
  slack. The split part of W is checked twice: the built identity stays within `R(split)`,
  and its hashed bytes equal the exact `trialWork` split part;
- a frozen snapshot of the measured counts per case, so any change in the actual work, up or
  down, fails until someone updates the snapshot on purpose and the `≤` checks still hold;
- a mutation control that repeats the payload copy site, the smallest number of extra times
  that passes the reservation on `crypto-v3-mixed`, and must make the guard fail, so the guard
  is shown to bite despite the coefficients' slack;
- it runs in the normal `cargo test --locked` that CI already runs, not behind a feature or
  an ignore flag.

A change that needs more work than reserved must raise the coefficients in this contract and
regenerate the fixture, never loosen the guard. With these coefficients a registry holds about
4652 events before the copy ceiling (4-event batches like the coupled positive). With the
market's coefficients it would hold about 296 (§5, `capacity`).

## 5. Independent fixture

[original-trial-consumer-v1.json](../../alpha-factor-forge/fixtures/research/original-trial-consumer-v1.json)
is written by the stdlib Python
[generator](../../alpha-factor-forge/scripts/generate-original-trial-consumer-v1.py) and checked
by the separately written Node
[verifier](../../alpha-factor-forge/scripts/verify-original-trial-consumer-v1.cjs). Neither runs
product code. Both read only the coupled corpus v2 and the trial projections v1, pinned by LF
SHA-256, plus seven source pins at the baseline.

Registry IDs are instantiated at their real width (32 hex). Every other dynamic original in
the corpus already has its real width, so the work does not depend on which actual IDs a
producer control substitutes.

Trial work of the four coupled positives, exact (`trialWork`) and reserved
(`reservedTrialWork`, which differs only through `R(split)`):

| Positive | Events | Pt bytes | Pt nodes | Wt | Ct | At | Qt | Ot |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| crypto-v3-mixed | 4 | 4869 | 93 | 13467 | 113744 | 359352 | 819 | 416 |
| reserved | | | | 17035 | 128528 | 416952 | 835 | |
| etf-v3-declared | 4 | 4833 | 93 | 13422 | 113324 | 357600 | 819 | 416 |
| reserved | | | | 16999 | 128144 | 415344 | 835 | |
| crypto-v3-with-unrelated-history | 16 | 17875 | 370 | 28244 | 265720 | 910920 | 1176 | 416 |
| reserved | | | | 31812 | 280504 | 968520 | 1192 | |
| crypto-v3-holding-7 | 4 | 4989 | 93 | 13588 | 115028 | 364728 | 819 | 416 |
| reserved | | | | 17155 | 129808 | 422312 | 835 | |

All twelve coherent refusals are measured whole with their base case's target and refuse only
after the reservation, at the stage in §2. `crypto-v3-with-unrelated-history` and
`unrelated-history-hidden` charge the unrelated batch in full. The start refusal
`etf-holding-7-not-eligible` writes nothing, so no capture couples and the consumer is never
reached.

The verifier recomputes every number, checks the stage order against the corpus link order,
and fails ten wrong models: filtering to the target batch, skipping chain hashing, counting
nodes without containers, example-width registry IDs, dropping split identities, dropping the
engine canonicalization, using the market coefficients, reserving the exact split before the
embargo is derived, dropping a candidate, and tampered members. It recomputes `R(split)` its
own way and checks it covers every built identity.

## 6. Boundaries

Lever: one appended complete native `Variant` batch in the target family, `k` events
(indexes `0..k-1`), `requestId` of `n` ASCII bytes. It is never a target member, so it is
real unrelated history. Each quantity is exactly linear in `n` for a fixed `k`; the fixture
freezes the intercept and slope for `k = 1..4` (for `k = 1`: `Wt` +1443 +3n, `Ct` +15268 +32n,
`At` +53848 +130n, `Qt` +38, `Pt` +1167 +3n bytes). `n` is at most 4043, the room left in the
4096-byte `idempotency_key` cell.

| Ceiling | Exact/+1 recipe |
| --- | --- |
| C, A | the coupled positive `crypto-v3-mixed` plus lever batches, inside the capture limits (fewer than 10000 records at long `n`). `Ct` is always a multiple of 4 and `At` moves in steps of 2 or more, so when the measured base leaves a remainder the levers cannot hit, the recipe instead starts from the existing market copy or analysis recipe, whose 1-unit lever takes the remainder. Exact MUST succeed as a whole observation on the coupled positive, or reach exact reservation then the existing refusal on a market recipe; +1 MUST refuse at stage 2 |
| W, P bytes, P nodes, Q, O | not reachable by trial levers before the copy ceiling. Reuse the existing market exact recipes. Each recipe's own campaign start already writes a genuine registry; capture it, measure its trial work with this contract, and shorten the recipe's existing lever by exactly that amount. Exact reservation then the recipe's existing refusal; +1 refuses at stage 2 |

The composed base (`Ww+Wm` and the rest) of each recipe is measured by the implementation
through the actual reservation, never assumed. The trial part of that base is compared with
this contract's independent measure. The literal lever settings are then frozen in the
implementation's own fixture by this generator's `measure`, before any exact/+1 run. No
scalar-only boundary evidence.

### 6.1 As implemented (amendment 2026-12-13)

Three premises above did not hold, so the runs are built as follows.

- The market exact recipes install their workspace rows directly; no campaign start runs, so
  they have no registry of their own. Each run opens the workspace's registry with the original
  registry writer at the application's own location and appends one one-event lever batch
  (6-byte `requestId`) through the original `register_batch`. Its trial work is 1185 prepared
  bytes and 24 prepared nodes, plus the candidates' part.
- On the coupled positive the measured base leaves a copy remainder of 3 (levers move copy in
  steps of 4) and an analysis remainder of 1 (steps of 2), so neither ceiling is reachable
  there. Instead the nearest totals under the ceiling (copy `C-3`, analysis `A-1`) observe the
  whole run, and the next reachable totals land exactly one over and refuse at stage 2. Exact
  copy and analysis use the market copy and analysis recipes, as the table above allows.
- Clone nodes have no existing exact recipe. The clone recipe is the market hash recipe, its
  lever shortened a further 1000000 bytes, plus one-event (38 nodes) and two-event (67 nodes)
  lever batches; the one-over run differs only in its lever batches.

| Ceiling | Recipe | Lever setting | Exact run ends at |
| --- | --- | --- | --- |
| W | market hash | stored entryCode shortened 15884 bytes (was 1931) | `warmup_market_verify` |
| C | market copy | DSL name 705659 bytes (was 706963), 4 `10` replacements (was 12) | `warmup_market_verify` |
| A | market analysis | DSL name 2084815 bytes (was 2085699), entrySig suffix 47 (was 99) | `warmup_market_verify` |
| O | market output | main base ID 3576 bytes (was 3648), other 340 (was 540) | `admission_batch` (the recipe's installed batch is not in the registry) |
| Q | market hash + levers | entryCode shortened 1015884; 100 one-event and 16 two-event levers (one over: 63 and 37) | `warmup_market_verify` |
| P bytes, P nodes, P+E bytes, P+E nodes | market preparation | shaped target lowered by 1185 bytes or 24 nodes | inside stage 2, told apart by parse and enumeration entries; P+E bytes reserves and ends at `admission_batch` |

Every one-over run refuses at stage 2 with no trial work counted and no market payload or
output. The settings are frozen in `market_trial_boundaries.rs` and a test re-derives them
through the actual reservation. Every frozen lever point (one to four events, 6 and 4043
request bytes) is checked against its measured delta on the coupled positive, and the guard
holds at every lever point, every near-ceiling run and every exact run.

## 7. Implementation gates

Unchanged from the scope note's obligations:

- one composed operation; complete membership by the admission's original `batch_id`; only a
  native-origin normal request `Variant` target; preservation of family, base, upgrade,
  receipt, origin and conflict originals;
- full global validation over every event and batch, never inside the capture;
- reserve everything (§4) before any verifier, payload, hash, copy or output.

The implementation adds:

- real migrated, file-backed workspaces and registries produced by the unchanged original
  producers for every corpus case (the coupled producer controls are the template);
- all four positives observed, all twelve coherent refusals refused at their §2 stage, and the
  start refusal still writing nothing;
- the §6 exact/+1 runs and the §4 guard test with its mutation control;
- actual-source mutants that must fail: omit trial P from the joint gate, omit any trial
  quantity from the whole reserve, filter unrelated history, skip chain or batch identity,
  select by anything but the admission `batch_id`, accept an imported origin or a non-Variant
  target, and allocate output before the reservation.

File, candle and availability (4b-3), supported action and cost originals, and the
actual-owner and registry final fence (4d) stay mandatory before any `RegisteredSource`. No
`numericCostsHash`, `sourceEvidenceHash` or `RegisteredSource` follows from this design.

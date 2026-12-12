# Handoff: scope of the coupled corpus and whole trial consumer contract (P13c-4b-2c-5b-design-2)

Date: 2026-12-10
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Board item: P13c-4b-2c-5b-design-2 (queued behind AGENT-API-1..7 per Q1; AGENT-API is
delivered except AGENT-API-3b, which is blocked on maintainer input)
Status: scope only (AGENTS.md Mode A). No contract, formula, corpus or code is frozen here.

## Why a scope note first

Design-2 has two parts (board text): refining the coupled original market+trial corpus
with genuine ledger links, then the whole trial consumer's joint
preparation/P/P+E/W/C/A/Q/O work contract. Each neighbouring consumer (lineage,
warmup, market) froze its work model only after its inputs and producers were verified
in source. Its contract carried exact ceilings, an independent Python generator and
Node verifier, exact reproduction and invalid-artifact controls. A wrong formula frozen
here would be inherited by every later slice. This note fixes what is already
established, proposes the split, and lists what must be answered from sources before
anything is frozen.

## Inputs verified in source (main @ `f0815f9`)

1. **The registry capture (#247).** `TrialLedger::capture_original_trial_rows()`
   returns an immutable `OriginalTrialRegistryRowsCapture`: the 12 main-schema trial
   tables and 56 columns, as stored, in one pinned DEFERRED snapshot. Its limits:

   | Limit | Value |
   | --- | --- |
   | Records | `MAX_RECORDS` = 10000 |
   | Text bytes per cell | 4096 |
   | JSON bytes per document | 4 MiB |
   | Retained bytes | 32 MiB |
   | Aggregate JSON nodes | 262144 |
   | Kinds | the six original kinds, a closed vocabulary |
   | Migrations | the seven known migrations |

   Success is shape and bytes only: no chain, binding, count or source authority
   (capture contract §5).
2. **The sealed workspace graph.** `source_rows.rs` and `graph/rows.rs` capture the
   pieces the trial consumer needs to select its target:
   - the campaign's `research_campaigns` row;
   - the run's `campaign_run_admissions` row, which includes `batch_id`, `status`,
     `report_json` and the REAL `fee_pct`/`slip_pct`;
   - `discovery_runs.config_json`;
   - every attempt's `trial_event_id`.

   So the batch can be selected "only by the admission's original batch_id", as
   capture §5 requires, with no new input.
3. **The existing one-preparation pipeline.**
   - `prepare_original_lineage` does the joint original-lineage parse P and config
     expansion E under 33554432 bytes and 262144 nodes.
   - The warmup and market observers reserve W/C/A/Q/O before the first
     post-preparation hash.
   - The whole-stage inclusive ceilings, in `original_lineage/market.rs` 167–171, are:

     | Stage | Ceiling |
     | --- | --- |
     | hash bytes (W) | 33554432 |
     | copy units (C) | 67108864 |
     | analysis units (A) | 268435456 |
     | clone/construction nodes (Q) | 262144 |
     | output units (O) | 4194304 |

   - The old warmup check `Qw ≤ prepared P+E nodes` stays independently required.

## Obligations already frozen (must be carried, not re-decided)

From capture contract §5 and trial projections contract §5:

- **One composed operation.** The trial consumer is the sole semantic entry. It
  consumes the sealed capture together with the sealed workspace graph, and reuses the
  single prepared enumeration. Do not stack the old observers, and do not call
  `candidate_split_hashes` for a second enumeration.
- **Complete membership.** Select the batch by the admission's original `batch_id`.
  Require every enumerated candidate and attempt ID, and every complete member,
  including failed or null split members. Allow no extra batch events. Unrelated history
  is never filtered to lower accounting.
- **First target support.** Only a native-origin normal request `Variant` target is
  supported. Unsupported target kinds or import origins are refused as a whole; they
  are never filtered or exempted.
- **Preservation.** Preserve family, base, upgrade, receipt, origin and conflict
  originals. Protocol is absent from event and batch identities, and receipt counts are
  audit-only.
- **Full global validation is mandatory.** Old `verify_chain` reads every event and
  batch and clones, canonicalizes, hashes and sorts members. It is neither a shape gate
  nor complete kind/protocol/FK validation, and it must not run inside the capture.
- **Reserve before any work.** Before any later verifier, payload, hash, copy or
  output, freeze and reserve the combined work: old P/P+E, market/warmup W/C/A/Q/O, all
  global trial parse/clone/sort/hash work, and target reconstruction.
- **No source authority.** The graph's `candle_count` stays declared historical input.
  File, candle and availability (4b-3), supported action/cost originals, and the
  actual-owner/registry final fence (4d) remain mandatory before any `RegisteredSource`.
  No `numericCostsHash`, `sourceEvidenceHash` or `RegisteredSource` follows from design
  work.

## Proposed split (one PR each, in order)

### design-2a: coupled original corpus (docs, unconsumed data and finite scripts)

Recipes run through unchanged original producers. A campaign-bound runner start uses
`register_lineage_with` with the declared snapshot, and the admission row carries the
`batch_id`. The output is a fresh owned workspace plus a sibling registry, whose links
are genuine rather than constructed:

- `attempt.trial_event_id` ∈ the registry's events;
- `admission.batch_id` names the registry batch;
- the event `snapshotId` and `familyId` agree with the frozen market corpus.

Cases:

- **Positive:** one supported native Variant batch per known family, including a
  failed or null split member.
- **Negative, coherent:** a missing member, an extra batch event, a wrong batch ID, an
  unsupported kind, an imported origin, a receipt conflict, origin divergence, and
  unrelated history that a subset filter would hide.

The fixture comes from an independent stdlib Python generator, verified by a separately
written Node built-ins verifier. Both recompute event and batch identities from the
original framing and pin the historical sources.

### design-2b: the whole trial consumer's joint work contract (docs and data)

The trial additions:

- **Pt/Et.** The captured registry documents to add to joint P, then the P+E check
  under the unchanged ceilings. Old components stay named, with no refund or reset.
- **Wt/Ct/At/Qt/Ot.** The verify_chain-equivalent global work over every event and
  batch, plus target reconstruction (rebuilding each candidate's expected event payload
  from the lineage hashes and comparing it with the captured payload). These compose
  with Ww+Wm, Cw+Cm, Aw+Am, Qw+Qm and Ow+Om under the same whole-stage ceilings.

The contract must also fix:

- the fixed private reserve/verify/finish stage order;
- refusal before any payload, with no partial output;
- the exact/+1 boundary recipes for each new quantity;
- an audit of actual clone and construction sites against Qt.

### Then implementation

A bounded trial consumer and its controls, following the market consumer's pattern
(design, then captured inputs, then the complete consumer). The parent 5b-design and all
source and live parents stay open throughout.

## Open questions to answer from sources before freezing 2a/2b

1. **Admission batch ID.** Is the admission's `batch_id` always the registry batch that
   holds exactly the run's lineage events? This affects re-registration and replay
   (`register_batch` returns a replayed batch), and pre-ledger or backfilled runs. Read
   `register_lineage_with`, `start_discovery_run_for_campaign` and the backfill in
   `trial_ledger_workspace::adopt`.
2. **Global validation work.** Which exact documents does the old `verify_chain`
   parse, clone, canonicalize and hash per event and per batch? That sets the
   global-validation work model. Read `trial_ledger.rs` `verify_chain` and the
   `canonical_text`/`event_id_for` framing.
3. **Target reconstruction.** The event payload carries `hypothesisHash`,
   `strategyHash`, `datasetHash`, `snapshotId`, `splitHash`, `seedsHash` and
   `engineFingerprintHash`. How does each map onto the already prepared lineage values,
   so that reconstruction adds no second enumeration or parse? The 5a split-identity
   corpus (#244) is the oracle.
4. **Family derivation.** `family_id_for(instrument_id)` derives the family: is it fully
   recomputable from the graph's frozen binding? What does the consumer do with
   `snapshotId` for a non-unique snapshot?
5. **Corpus reuse.** Which existing frozen corpora (trial projections at 793019 bytes,
   capture at 107230 bytes, the market consumer corpus) can 2a reference by SHA rather
   than duplicate, and which pins must 2a add?

## Verification of this note

This note cites only code and contracts on `main` @ `f0815f9`:

- the capture constants in `trial_ledger_capture.rs` 28–53;
- the admission, campaign and run SQL in `source_rows.rs` 21–68;
- the `trial_event_id` column in `graph/rows.rs` 77–143;
- the stage ceilings in `original_lineage/market.rs` 167–171 and their constants in
  `warmup.rs`/`semantics.rs`;
- the obligations in `research-original-trial-registry-capture-v1.md` §5 and
  `research-original-trial-projections-v1.md` §5.

No runtime, schema, fixture or script changes.

## Next

Answer questions 1–5 from sources, then freeze design-2a: the contract, the generator,
the independent verifier and the fixture.

## Source answers to Q1–Q5 (2026-12-12, main @ `662d852`; still no freeze)

1. **Q1, admission batch.**
   - `BoundCampaign::evaluate` (`discovery_runner/mod.rs` 303–319) passes
     `registered.batch_id` from `register_lineage_with`. That one `register_batch` call
     registers exactly one `Variant` event per enumerated candidate (origin
     `Request{request_id, candidate_index}`), so the admission's `batch_id` names the
     batch holding exactly the run's lineage events.
   - A replay of the same keys returns the existing batch. A changed payload under an
     existing key is `idempotency_conflict`; a subset or superset is `batch_conflict`
     (`trial_ledger.rs` 1362–1400).
   - `bind_campaign` refuses without a trial ledger, so no campaign run exists without a
     registration. Backfilled `Legacy` origins belong to non-campaign runs and are an
     unsupported target kind, refused whole.
2. **Q2, global validation.** Old `verify_chain` (`trial_ledger.rs` 1096–) works per
   event in `seq` order:
   - sequence continuity;
   - `event_id_for(payload_json)`, a SHA-256 over the stored payload text;
   - one `serde_json` parse of the payload;
   - agreement of the `familyId`, `kind`, `effective` and `idempotencyKey` columns with
     the payload;
   - `next_chain(previous, event_id)`;
   - grouping the `(key, event_id)` member under its batch.

   Per batch, it parses `members_json`, recomputes `batch_id_for(family, members)`, and
   compares the sorted stored members with the listed ones. Design-2b's global charges
   must cover exactly these hashes, parses, clones and sorts over every event and batch
   the capture retains.
3. **Q3, target reconstruction.** `register_lineage_with` (`mod.rs` 2070–2125) builds
   each event from values the prepared lineage already holds:

   | Event field | Source |
   | --- | --- |
   | `hypothesisHash` | the hypothesis content hash |
   | `strategyHash` | the attempt input fingerprint |
   | `datasetHash` | the dataset content hash |
   | `snapshotId` | the campaign's declared, resolved snapshot (`mod.rs` 684), not `unique_snapshot` |
   | `seedsHash` | `sha256(canonical_json(fingerprint.seeds))` |
   | `engineFingerprintHash` | `sha256(canonical_json(engine_fingerprint))` |
   | `splitHash` | `split_hash_for(trial_split_identity(config, candidate, candle_count))` per candidate of the single prepared plan, never a second `candidate_split_hashes` enumeration |

   `candle_count` stays the graph's declared historical input.

   `requestId` and `idempotencyKey` (`{workspace}:request:{request_id}:candidate:{index}`)
   are not recomputable from the graph, which captures no `request_outcomes` row.
   **They need no new input**, because the workspace already binds them. Each attempt's
   stored `trial_event_id` equals `event_id_for(payload)`, a hash over the whole
   payload, `requestId` included. So recomputing the captured event's id and matching it
   to the workspace link authenticates every payload field. What remains is consistency:
   - one `requestId` across the batch;
   - `workspaceId` equal to the graph's actual workspace ID;
   - `candidateIndex` equal to the attempt's index.

   Proposal for 2b: no graph extension. Capturing `request_outcomes` would only
   authenticate the request-to-run label, which plays no part in accounting.
4. **Q4, family.** `family_id_for(instrument_id)` is a pure function:
   `trial-family-v1:` + SHA-256 of `canonical_text({version, instrumentId})`, after a
   canonical-form check. It is recomputable from the graph's frozen campaign binding.
   A campaign registration passes the declared snapshot, so a non-unique snapshot never
   arises on the campaign path.
5. **Q5, reuse.** These frozen corpora can be pinned by LF SHA-256 instead of copied:

   | Corpus | Bytes |
   | --- | --- |
   | `original-trial-projections-v1.json` | 793019 |
   | `original-trial-registry-capture-v1.json` | 107230 |
   | `original-market-consumer-v2.json` (seed-corrected) | 1029883 |
   | `original-warmup-consumer-v1.json` | 98725 |
   | `source-row-graph-v1.json` | 15483 |
   | `original-lineage-preparation-v1.json` | 11841 |

   Design-2a adds only the coupled cases and their genuine links.

**Consequence for the plan:** no new graph input is required. Design-2a can proceed to a
frozen corpus (contract, independent Python generator, Node verifier and fixture). The
`requestId` binding above becomes one of its positive and negative cases: a tampered
`requestId` must fail the attempt-to-event link.

## Resolution (added when acted on)

<pending>

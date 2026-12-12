# P13c-4b-2c-5b-design-2a coupled original market+trial corpus v1

Date: 2026-12-12 (UTC+8). Baseline: #258 merge `31b366e`.
Documentation/unconsumed data only. No runtime, schema or consumer change.

The [scope note](../../handoffs/2026-12-10-p13c4b2c5b-design2-scope-v1.md) (Q1–Q5 answers),
[trial projections](research-original-trial-projections-v1.md) §2–§5 and the
[registry capture](research-original-trial-registry-capture-v1.md) §5 remain binding.
The new [fixture](../../alpha-factor-forge/fixtures/research/original-coupled-trial-corpus-v1.json)
freezes the links a whole trial consumer must find between a sealed workspace graph and a
captured registry. It does not freeze the joint work model (design-2b), a consumer API,
an admission count, a receipt, a current binding or any source authority.

## 1. What is coupled

One campaign-bound runner start (`BoundCampaign` → `register_lineage_with` with the declared
snapshot → `start_discovery_run_for_campaign`) writes both sides:

| Side | Row | Link |
| --- | --- | --- |
| Workspace | `campaign_run_admissions` | `batch_id` names the registry batch (Q1) |
| Workspace | `research_attempts` | each `trial_event_id` is the event ID of the same candidate index |
| Registry | `trial_events` / `trial_batches` / `trial_families` | one batch, one request-origin `Variant` event per enumerated candidate |
| Market | frozen market binding | event `familyId`/`snapshotId`/`datasetHash` and admission `instrument_id` |

`requestId` and `idempotencyKey` are not in the graph. They need no new input: the attempt's
`trial_event_id` is the SHA-256 of the whole payload, so recomputing the captured event ID and
matching it by candidate index authenticates every payload field (scope Q3).

## 2. Finding: the frozen market families cannot start a campaign run unchanged

The market consumer v2 families declare `walkForward` `{minimumTrainBars 20, foldValidationBars 8,
foldCount 3}`; their campaign declarations set `samplePolicy` `{1, 1, 2}`. In `bind_campaign`,
any candidate whose `candidate_walk_forward_report` is `Ok` must have a plan equal to the policy
(`campaign_admission.rs` `validate_candidates`). Candidates 1 and 3 (lookback 10 and 4) get an
`Ok` report under `{20, 8, 3}`, so the start would be refused **before any registration**. There
would be no genuine batch to couple.

Each coupled config therefore changes only `walkForward` to the campaign policy. Under `{1, 1, 2}`
every candidate's lookback exceeds `minimumTrainBars`, so every candidate takes the binding's
error path (`candidate_lookback`), which `validate_candidates` accepts. Hypothesis, strategy,
seeds and engine hashes do not read `walkForward` and are taken unchanged from the pinned
projection case. `splitHash` is recomputed at the verified count. The market corpora themselves
are not rewritten.

## 3. Verified counts, not declared ones

The runner registers with `VerifiedDataset.candle_count`, and `bind_campaign` requires it to equal
the resolved snapshot's `bar_count`. The corpus uses the campaign binding span
(`(toMs − fromMs) / interval + 1`): 4 bars for `crypto:binance:BTCUSDT` (1h) and 2 bars for
`us-etf:nyse-arca:SPY` (1d). Both give null outer splits and `insufficient_outer_history` identity
reports, so every positive batch holds null-split members. The projections' counterfactual
600-bar ETF count is never used here.

## 4. Cases

Positive (`linked`):

| Case | Family | Candidates | Notes |
| --- | --- | ---: | --- |
| `crypto-v3-mixed` | BTCUSDT | 4 | from market `new-revision-mixed` and projection `v3-mixed-insufficient-outer` |
| `etf-v3-declared` | SPY | 4 | from market `etf-declared-references`; split recomputed at 2 bars |
| `crypto-v3-with-unrelated-history` | BTCUSDT | 4 + 12 | a complete unrelated mixed variant/diagnostic batch is retained, not filtered |

Coherent refusals. Each is a recipe through unchanged original producers (`register_batch`,
export/import, conflict recording). Every row stays internally consistent, and exactly one link
breaks:

| Case | Expected | Meaning |
| --- | --- | --- |
| `missing-member` | `missing_member` | batch omits candidate 3 |
| `extra-batch-event` | `extra_batch_event` | batch adds index 4 |
| `wrong-batch-id` | `admission_batch_missing` | admission names a batch absent from this registry |
| `unsupported-kind` | `unsupported_target_kind` | same candidates as `diagnostic`; refused whole |
| `imported-origin` | `unsupported_target_origin` | identical IDs arrived by import |
| `receipt-conflict` | `conflict_recorded` | family quarantined by an import conflict |
| `origin-divergence` | `conflict_recorded` | registry divergence recorded |
| `unrelated-history-hidden` | `global_validation_broken` | only an unrelated batch is broken; a target-only filter would pass |
| `tampered-request-id` | `attempt_event_link_mismatch` | coherent batch under another `requestId` |
| `swapped-attempt-links` | `attempt_event_link_mismatch` | links matched by index, never zipped |
| `snapshot-divergence` | `market_link_mismatch` | event snapshot differs from the market binding |
| `foreign-workspace` | `target_identity_mismatch` | event `workspaceId` is not the graph's |

The check order in `linkCheckOrder` is a finite reference oracle for these cases, not a consumer
API: full global validation (the `verify_chain` equivalent over every event and batch), then
conflicts, then target selection by the admission's `batch_id` only, origin, kind, identity,
market links, membership by candidate index, and finally each attempt link. Design-2b may fix a
different internal stage order, but it must refuse every case here, and it must not accept a
subset, filter unrelated history or exempt an unsupported target.

## 5. Dynamic originals

Workspace ID (`app_settings.workspace_id`, 32 hex), registry IDs, chain values, timestamps,
receipt counts, admission `status`/`report_json` and conflict details are dynamic. The fixture
carries labelled example values (`exampleInstantiation`). Producer controls substitute the actual
IDs and recompute every payload, event ID, member list, batch ID and chain value with the same
framing. Any other difference is a failure. Receipt counts are audit-only and are not authored.

## 6. Required producer controls (next, before design-2b is frozen)

A later cfg(test) control PR must run each recipe through the unchanged original producers in
migrated file-backed owned workspaces with sibling registries. It must:

- reach the coupled configs through the original campaign start;
- confirm that the admission row exists for these NOT_ELIGIBLE runs;
- assert the substituted rows exactly;
- leave all prior rows unchanged.

If an original producer refuses a recipe step, report it. Do not construct the rows instead.
These controls also run no protected worker, benchmark attestation or Test-seed activity.

## 7. Artifact and verification

From the repository root:

```sh
python3 alpha-factor-forge/scripts/generate-original-coupled-trial-corpus-v1.py
node alpha-factor-forge/scripts/verify-original-coupled-trial-corpus-v1.cjs
```

The stdlib Python author and the separately written Node built-ins verifier import no product
code. Node recomputes the config change, verified counts, split identities, family, payloads,
event/member/batch/chain values, workspace rows and every refusal from its recipe. It also checks
the 12 source pins at `31b366e` and the 6 immutable packages. Nine invalid-artifact controls must
be caught:

1. wrong split hash;
2. an attempt link moved to another batch's event;
3. the positive filtered down to the target only;
4. members reordered;
5. a refusal code relabelled;
6. a refusal dropped;
7. the market `walkForward` kept unchanged;
8. a counterfactual bar count;
9. an invented receipt count.

Frozen artifact: 244344 LF bytes, SHA-256
`523650baecadd4484224fb7a61f9006c35b45bf472f1083134cf2b699a81ff64`.

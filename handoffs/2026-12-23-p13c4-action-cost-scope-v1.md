# Handoff: what remains after input pinning, and the action/cost scope note

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/p13c-action-cost-scope
Board item: P13c-4b-4 action/cost originals scope note
Status: Mode A, docs only; waiting for the maintainer's choice. Not to be merged by the agent.

## Summary

After 4b-3 (#267, #268, #269, #276) the next P13c slice is not 4d. The final-admission order
puts 4c before 4d, and parent 4b still lacks supported action and cost originals. The
[scope note](../docs/plans/research-original-action-cost-scope-v1.md) records what exists
today (cost and corporate-action "versions" are free-text labels that name no numbers; the
run's own frozen fee and slippage are never cross-checked) and offers three options.

## Decision needed

- **A** code-frozen catalog (no migration), **B** stored originals (migration), **C** the
  narrowest first slice of A (spot crypto, one frozen cost profile).
- Recommendation: A, delivered as C first.
- Also: what numbers `cost-profile-v1` stood for; if unknown, existing snapshots stay refused.

## Receipts recorded here

- #276 (4b-3c) merged at Yoyo's word on 2026-12-23 ("276可以合併"): synced with `main`
  `735123b`, head `abbc13d`, workflow 51323447391 ran thirteen exact-head checks, all
  successful; merge `6f8698d`; Codex had no findings at `7f8f4d5`.
- #287 (accept `strategy-dsl-v2` as a `strategyDsl` pin) merged at Yoyo's decision on
  2026-12-22: head `5077ce2`, workflow 50962848816, seven checks successful; merge `8504b72`.

## Next

Wait for the choice. While waiting, only work that does not depend on it.

## Resolution (added when acted on)

Yoyo chose on 2026-12-23 ("選 A 先做 C"): a code-frozen catalog, delivered first as the
spot-crypto slice. The numbers behind `cost-profile-v1` were not given, so existing snapshots
stay refused. Next: the action/cost contract for slice C (Mode A), then its implementation.

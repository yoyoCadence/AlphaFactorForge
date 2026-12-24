# Handoff: orders, stops and checkpoints of the execution kernel (P18 S2)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `cb4acd8`
Status: delivered by #335

## Why

Second slice of the [design](../docs/plans/execution-kernel-v1.md). A paper account has to survive interruptions and
repeated messages without inventing or losing a trade.

## What changed

- `execution_kernel/{event,state}.rs`: an account takes numbered events and returns a new account and what happened.
- `affordable_quantity`: the size of an order from the last completed close.
- The [contract](../docs/execution-kernel-v1.md) has the rules under "Events".

Nothing uses the module. No run, record, command or screen changes.

## Decisions made here

- **A completed bar is an event**, instead of the design's `mark`. The kernel decides itself whether a stop was hit;
  otherwise every caller would need its own copy of that rule.
- **An order cannot be cancelled once its price is known.** After the target time it can only fill or expire. This keeps
  a program from dropping bad fills in hindsight.
- **A bar beyond the waiting order's target time is refused**, so a stop can never use a price from before the purchase.
- **The next purchase replaces stop and target of the whole position**, also with nothing.
- **A stop that cannot sell** (below the venue's minimum) is reported, and the position stays. A real venue would refuse
  that sale too.
- The number of an order is the number of its event, so callers invent no names.

## Verification

- 791 events in 29 streams, 12 of them random, match an independent Python script. The hash of the whole stored state is
  compared after each event.
- Storing and restoring after every event gives the same bytes as running through.
- Cash and equity match after every event, and every order ends exactly once.
- 19 deliberate faults are all caught.
- 330 library tests pass; the headless service builds without warnings.

## Risks

- `expired` depends on the caller being honest: the kernel cannot know that a price exists. The event is in the chain, so
  a later check can find it.
- Only one order can wait at a time.

## Next

S3: dividends and splits, compared with P08's cases.

## Resolution

Delivered by [#335](https://github.com/yoyoCadence/AlphaFactorForge/pull/335): head `0596b2cc7a08b382f14a0cb7a361fb773cf60054`, merge `7c8e3bd8e78634c1fb86d5c7eb8fa9e510cc2378`, workflow 51522878109.
All jobs passed on that head; Codex did not review it: over its usage limit.

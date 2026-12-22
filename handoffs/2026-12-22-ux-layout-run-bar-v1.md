# Handoff: Run stays in view (UX-LAYOUT-001, part 1)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `76ede35`
Status: implemented and verified locally; delivery pending

## What changed

- A bar at the bottom of the window holds 「執行回測」, the data and strategy it will use, and the net return,
  maximum drawdown and trade count of the last run. 「看結果」 goes to the full results.
- When Run is off, the bar says why. When the settings changed since the last run, it says so and shows no
  numbers.
- The button left the strategy form. In a 1440×900 window it was 1,563 px down, so the chart and the button
  were never in view together.

## Where things are

- `src/components/RunBar.tsx` and `.run-bar` in `src/styles.css`.
- `BacktestPanel.tsx`: `runBlocked` gives the reason. It uses the same checks as the run itself.

## Decisions

- One Run button, not two.
- The three numbers are return, risk, and how many trades they rest on. A return alone would invite
  chasing it.
- Keyboard focus never ends up under the bar, and focus in the bar does not scroll the page.

## Remaining

- UX-LAYOUT-001 stays open for the wheel over the chart, which is a decision for the maintainer, and for
  tabs. Tabs may not be needed any more.

## Verification

- 1,681 unit and 157 E2E tests pass, 4 of the latter for the bar. The test for the focused control found ten
  covered controls in a 420 px wide window, where the bar has two lines. That is fixed.
- 10 deliberate faults, each caught; the test of 「看結果」 was extended for one of them.

## Resolution (added when acted on)

<pending>

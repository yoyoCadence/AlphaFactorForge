# Handoff: the wheel scrolls the page over the chart (UX-LAYOUT-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `f1492da`
Status: delivered by #322

## Why

The chart is as wide as the page, and it took every turn of the wheel to zoom. Scrolling down stopped there. The
maintainer chose the usual way of embedded charts and maps ([decision 6](2026-12-22-open-decisions-v1.md)).

## What changed

- The wheel alone scrolls the page. With Ctrl, or Cmd on a Mac, it zooms the chart. A pinch on a touchpad arrives as
  a wheel with Ctrl, so it zooms too.
- In the separate chart window the wheel alone still zooms, because that window has nothing to scroll
  (`plainWheelZooms` of `CandleChart`).
- The chart's title row says 「Ctrl＋滾輪縮放」, and the help text explains it. The keyboard's + and − work as before.
- `window-sync.spec.ts` checked that the view had moved by comparing with bar 0, which it never started from. It now
  compares with where it started.

This closes UX-LAYOUT-001. There are no tabs: Run stays in view since #315.

## Verification

1,682 unit tests, 160 browser tests and the type check pass. Two deliberate faults were tried: ignoring Cmd was caught,
and ignoring the separate window was caught after the repair of its test.

## Risks

- Not tried with a real touchpad or in the packaged app. A pinch sends many small steps, and each one zooms by 20%, as
  scrolling on a touchpad did before.

## Resolution

Delivered by [#322](https://github.com/yoyoCadence/AlphaFactorForge/pull/322): head `c6ec3316f3e0409737d135899990a5db4d88871d`, merge `2e7245f570b11b870bb345dafdda4cf54723b5f2`, workflow 51253984346.
All jobs passed on that head; the Codex review had no findings.

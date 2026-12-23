# Handoff: keyboard access and names for assistive technology (A11Y-SEMANTICS-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `5bdcf82` (#295)
Status: delivered

## What changed

- **History rows.** The `#id` in each row of the validation records, backtest summaries and research
  attempts is now a button. Clicking anywhere in the row still works.
- **Sweep heatmap.** A grid with one stop in the tab order. Arrow keys, Home and End move; Enter or
  Space applies the combination.
- **Candle chart.** It takes focus. ← / → move one bar (ten with Shift), Home / End go to the first
  and last bar, `+` / `-` zoom. The time and prices of the bar are its spoken value. A new `?` beside
  圖表 lists these keys and the mouse gestures.
- **Names.** Every control has one, and no two buttons on the page share one: 展開 / 收合 name their
  section, and so do 重新整理, 放大 and 新視窗. The page and both native windows have a main heading.
- **Errors** inside the sweep, discovery, campaign, history and strategy sections and in both native
  windows are announced.

## Where things are

- `src/components/RowPick.tsx`: the row button. It has no handler; its click bubbles to the row.
- `src/components/SectionToggle.tsx`: the 展開 / 收合 button, shared by five sections.
- `src/services/gridKeys.ts`: where a key moves in a grid.
- `handleKey` in `src/charts/CandleChart.tsx`.

## Decisions

- During replay the keyboard stops at the replay cursor, like the mouse.
- Leaving the chart clears the keyboard cursor, so the readout returns to the latest bar.
- Code-mode expression errors are linked to their field but not announced: they change with every
  keystroke.
- The wheel still zooms the chart instead of scrolling the page (UX-LAYOUT-001 has that decision).

## Verification

- `e2e/keyboard.spec.ts` (6 tests). The naming test fails for any new control without a name and for
  any two buttons with the same one.
- axe-core run by hand, not added to the project, over the main window with every section open, the
  three strategy modes, the pop-out panel and both native window pages: no findings left. Its colour
  contrast rule was off; `skins.spec.ts` and the paint tests cover contrast.
- 15 deliberate faults: 12 were caught at first. Two gaps in the tests were closed, one of them the
  readout below the chart showing a bar past the replay cursor. The last fault changes nothing,
  because the next line clamps the same value.
- Focus rings checked by eye in all ten skins.
- Not tested with a real screen reader.

## Resolution (added when acted on)

Delivered by [#296](https://github.com/yoyoCadence/AlphaFactorForge/pull/296) (head `8c58107`/merge `0e73b23`, workflow 50998124099, seven exact-head jobs all successful; no Codex review, its usage limit was reached).

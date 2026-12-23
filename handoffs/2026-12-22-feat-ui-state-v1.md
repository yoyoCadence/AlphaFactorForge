# Handoff: the workspace opens as it was left (FEAT-UI-STATE-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `2b2fb08`
Status: delivered by #305

## What changed

- After a restart the desktop shows the same dataset, strategy draft (with its name and the saved
  strategy it came from), Holdout, chart overlays and open sections.
- The strategy library lists 「預設策略」. Restarting used to be the way back to it.
- Open sections also stay open when the dataset changes.
- The crash screen of the main window offers 「從預設狀態開始」, because a remembered draft that breaks
  the page would otherwise break every start.

## Where things are

- `src/services/workspaceState.ts` (pure): what is remembered, and reading it back. A damaged or
  missing part falls back to its default and leaves the others.
- `src/components/RememberedState.tsx`: loads once before the panel is shown, saves 0.4 s after a
  change. `useRemembered(key)` works like `useState`. To remember something new, add it to
  `WorkspaceState` and use the hook.
- `src-tauri/src/db/ui_state.rs`: the commands `get_ui_state` and `save_ui_state`.

## Decisions

- One `app_settings` row, `ui.workspace`. The commands take no key, so the page cannot reach the
  workspace id or the trial registry binding, which are in the same table.
- The text is stored as given. Rust checks that it is a JSON object of at most 256 KiB but never
  rewrites it, because that could change the digits of a draft.
- Results are not remembered. Running again gives the same result.
- If the state cannot be read, the session starts from the defaults and saves nothing, so a state
  that is only temporarily unreadable is not replaced.
- A run is refused while the draft's source strategy is not loaded. Its result would be saved
  without a parent.
- The skin stays in localStorage: it is read before the first paint, and other windows follow it
  through the storage event.

## Remaining

- Not remembered: sweep ranges, discovery settings, replay, and pop-out windows.

## Verification

- 9 new unit tests, 5 new E2E tests, 2 new Rust tests. Deliberate faults: 16 in total, 13 caught at
  first. One gap got a test, one was dead code and is gone, and one makes no difference.
- `sweep-context.spec.ts` no longer reopens the sweep after a dataset switch; `strategy-library.spec.ts`
  counts one more option.
- The native smoke (CI, Windows) reloads the page and checks the dataset, the draft and an open
  section through SQLite. `native-campaign-smoke.mjs` expects its sections to be open after a restart.
  It is not part of CI and was only checked for syntax.
- `get_ui_state` is now the first command at startup, so `native-console-observations.mjs` lists it.
  Tauri's first call is always refused by the content security policy and then sent another way; the
  first CI run failed because the list did not know the command.

## Resolution (added when acted on)

Delivered by [#305](https://github.com/yoyoCadence/AlphaFactorForge/pull/305): head `e3004aa356ca654129a9b4a5bd9b97c66377d51c`, merge `b49055d56fd6750c2780fbd375fb9c08d0f2e49e`, workflow 51071040607.
All jobs passed on that head; the Codex review had no findings.

# Handoff: top-level error boundary (UX-002)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `51503eb` (#289)
Spec: [`docs/improvement-backlog.md`](../docs/improvement-backlog.md) UX-002
Status: delivered by [#290](https://github.com/yoyoCadence/AlphaFactorForge/pull/290)

## What changed

- `src/components/AppErrorBoundary.tsx` (new). When a render throws, the window shows the error
  text, which can be selected and copied, and a reload button. Before, it went blank.
- `src/main.tsx` wraps the whole tree once, outside `ThemeProvider`, so the main window, both
  pop-outs and the provider itself are covered.

The fallback uses the current skin through CSS variables with plain defaults. It never calls theme
code, because that may be what failed.

## Limits

React boundaries catch render errors only. Errors in event handlers and rejected promises do not
blank the window and keep their existing messages. There is no error reporting and no boundary per
section (both non-goals in the spec).

## Verification

- `e2e/error-boundary.spec.ts` serves a failing module in place of a real one, so the app has no
  test-only fault switch. It covers a failure on first render with recovery by reload, a failure
  in a later render under a dark skin, and a failing provider in a pop-out window. All three fail
  without the boundary.
- Four unit tests cover the fallback text, including WebKit, whose stack omits the message.
- Checked by eye in a light and a dark skin. Not run in the packaged desktop app.

## Resolution (added when acted on)

- 2026-12-22: merged as [#290](https://github.com/yoyoCadence/AlphaFactorForge/pull/290) (head `3d641be`, merge `96f4d25`, workflow
  50959962046, seven exact-head jobs all successful). Codex reviewed `3d641be` without findings.

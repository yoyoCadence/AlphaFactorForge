# Handoff: GUI-free headless service build (AGENT-API-1)

Date: 2026-12-08
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Plan: [`docs/plans/agent-api-plan-v1.md`](../docs/plans/agent-api-plan-v1.md) §1.3, §4 (AGENT-API-1)
Status: resolved: delivered by #248 (merge `e37fa15`) on 2026-12-08

## Summary

This is the first implementation slice of the agent API plan. The maintainer has no
long-running service, so agents must build and run the research service inside their own
environment, which is usually a clean Linux container without WebView/GTK packages. Until
now the package depended on `tauri` unconditionally, and that dependency cannot build
there (plan finding F6). This slice moves every Tauri dependency behind a default
`desktop` feature, so the headless service builds without it. The desktop path is
unchanged.

## What changed

- **`src-tauri/Cargo.toml`.**
  - `tauri`, `tauri-build` and `tauri-plugin-single-instance` are `optional`.
  - New features: `default = ["desktop"]` and
    `desktop = ["dep:tauri", "dep:tauri-build", "dep:tauri-plugin-single-instance"]`.
    `custom-protocol` now also enables `desktop`.
  - The desktop binary is declared explicitly with `required-features = ["desktop"]`, so
    `--no-default-features` skips it instead of failing.
- **`src-tauri/build.rs`.** `tauri_build::build()` runs only under `cfg(feature = "desktop")`.
- **`.github/workflows/ci.yml`.** A new `headless-service` job runs on `ubuntu-latest`. It
  first proves `libwebkit2gtk-4.1-dev` and `libgtk-3-dev` are not installed, then builds
  `alpha-factor-forge-service` with `--locked --no-default-features` and runs the
  real-binary `service_smoke` integration test the same way.
- **`AGENTS.md`.** The verification commands gain the GUI-free build line.

Not changed: `Cargo.lock`, any Rust source, the desktop/Tauri CLI commands, the existing
CI jobs and the frontend.

## Why this shape

- The default feature keeps every existing command identical: `cargo check/test/build`,
  `cargo tauri dev`, `npm run tauri -- build`, and the Windows `cargo-check` and
  native-smoke lanes.
- Nothing in the shared orchestration modules names `tauri` outside comments
  (`runtime::boundary_tests` already guards the service), and no code uses Tauri-emitted
  cfgs. So the gate needs no source change.
- A Cargo workspace split (core crate, desktop crate, CLI crate) was rejected for this
  slice. It would move about 100k lines across crates for the same result.

## Behaviour to know

- `cargo test --no-default-features` runs only the integration tests, because the
  shared-module unit tests live in the desktop target (unchanged since P04a). The complete
  suite still requires the default feature, which means webkit2gtk on Linux.
- `cargo run --no-default-features` fails by design: `default-run` is the desktop, which
  requires `desktop`.

## Verification (local, Linux container, rustc 1.97.0)

- **Headless build.** `cargo build --locked --no-default-features --bin alpha-factor-forge-service`
  succeeds in 48.6 s with **0** Tauri/WRY/WebKit/GTK crates compiled. An earlier spike on
  this container, before any webkit package was installed, also built and ran
  `run`/`status`/`stop` (plan §1.3). CI repeats the build on a runner that is proven to
  have no GUI packages.
- **Headless smoke.** `cargo test --locked --no-default-features --test service_smoke`:
  2 passed.
- **Default features.** `cargo test --locked`: 1183 passed, 1 ignored (297 lib, 884 bin,
  2 service smoke). This is identical to the run before this slice.
- **Clippy.** `cargo clippy --locked --all-targets`: the same five pre-existing warnings
  only.
- **Lockfile.** `Cargo.lock` is unchanged, and `--locked` passes in both modes.
- **CI file.** The workflow YAML parses, and the job list is typecheck, test, build,
  cargo-check, headless-service, native-smoke and e2e.

## Next

AGENT-API-2 builds on this: the in-process `commands`/`call` subcommands, the command
catalog with JSON Schemas for the 10 existing commands plus `system.info`/`commands.list`,
foreground waiting for long-running commands, a generated `docs/agent-api.md` with a drift
test, and a real-binary smoke.

## Resolution (added when acted on)

Delivered by [#248](https://github.com/yoyoCadence/AlphaFactorForge/pull/248):

- head `9b317d4`, base `d92f0e5`, normal merge `e37fa15` on 2026-12-08, at the expected
  head SHA;
- workflow 48065261948 ran all seven exact-head jobs successfully: the six existing ones
  and the new `headless-service`. The Windows `native-smoke` built and ran the desktop
  through the Tauri CLI with the default `desktop` feature;
- the automated Codex review reported no findings.

The board receipt was recorded by AGENT-API-2.

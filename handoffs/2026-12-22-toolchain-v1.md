# Handoff: one Rust version in CI, and a proven minimum (TOOLCHAIN-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `b439da5`
Status: delivered by #310

## What changed

- Every CI job uses the Rust version in `RUST_VERSION` at the top of `.github/workflows/ci.yml`. It is
  1.100.1, the version CI was already getting from `stable`.
- A new job, `minimum-rust`, builds the desktop and the service with the `rust-version` from `Cargo.toml`.
  It reads the number from there, so the promise and the check cannot differ.

## Why

`stable` moves every six weeks. A new release could break a PR that did not touch Rust, or change a result
without a commit to point at. The minimum of 1.89 was a promise that nothing checked.

## Decisions

There is no `rust-toolchain.toml`. It would pin local builds too, but it makes every developer's and agent's
computer download that exact version. Any Rust from 1.89 on works locally.

## Verification

- Both programs build with Rust 1.89.0 on Linux, with the current lockfile.
- The job reads the version from a file with Windows line endings too.
- The jobs themselves run for the first time on this PR.

## To raise the version

Change `RUST_VERSION` in a PR of its own and let CI run. Raise `rust-version` only when the code or a crate
needs it. Tauri's crates set a floor of their own, which `minimum-rust` covers because it builds the desktop.

## Resolution

Delivered by [#310](https://github.com/yoyoCadence/AlphaFactorForge/pull/310): head `09fe88c17964cd32896cf9ac48c55928135c1382`, merge `208bc56841e637b747ed3b52ecb3bc09bff75368`, workflow 51112010375.
All jobs passed on that head; the Codex review had no findings.

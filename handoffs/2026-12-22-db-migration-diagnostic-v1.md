# Handoff: an unreadable database is not an empty one (DB-MIGRATION-DIAGNOSTIC-001)

Date: 2026-12-22
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `dedffc6`
Status: delivered by #307

## What changed

Opening the workspace database asks which migrations are recorded. If that question itself failed, for
example because another process held the file, the answer was taken as "none":

- a connecting desktop reported that the database still needs every migration;
- the owner would have tried to apply a migration a second time.

Both now report the real SQLite error.

## Where things are

`applied_versions` in `src-tauri/src/db/mod.rs`, used by `open_migrated` and `apply_migrations`. The
latter no longer asks again for each migration. Migrations, their order and their transaction are the
same.

## Verification

- One new test holds the file with a second connection and expects the error. With the old
  handling it fails.
- The full Rust suite passes. The headless service builds.

## Resolution (added when acted on)

Delivered by [#307](https://github.com/yoyoCadence/AlphaFactorForge/pull/307): head `b57c1bdab1c78a5693389a9ae943f3133099fc06`, merge `c5bb8b2442a12807d2aaf4d2f4878f831542f266`, workflow 51103754352.
All jobs passed on that head; the Codex review had no findings.

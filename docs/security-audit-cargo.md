# SEC-RUST-001: Rust dependency audit

Date: 2026-12-22. First scan of `alpha-factor-forge/src-tauri/Cargo.lock`, with `cargo-audit` 0.23.0 and the
RustSec database at `e333f65`. Unlike most npm packages, these crates are part of what users run.

## Result

14 known vulnerabilities in 8 crates. 13 are fixed by compatible updates in the lockfile, one is open.

| Crate | Update | Used by | Does it matter here? |
| --- | --- | --- | --- |
| `serde_json` | 1.0.150 → 1.0.157 | everything that reads JSON | Yes. A crafted document could end the process. Agent payloads and market responses reach this parser, and the affected `raw_value` feature is on. |
| `rustls`, `rustls-webpki`, `webpki-roots` | 0.23.46, 0.103.16, 1.0.10 | market downloads over HTTPS | Yes. Certificates signed by leaked emSign keys could be accepted. The checksum of an archive file comes from the same server, so it does not help here. |
| `url`, `cookie` | 2.5.9, 0.18.3 | Tauri | Unlikely. The window loads only its own pages, and nothing forks or stores private cookies. |
| `quick-xml` (through `plist` 1.10.5) | 0.39.4 → 0.42.0 | Tauri, for macOS property lists | Unlikely. It reads only our own files. |
| `libsqlite3-sys` | open | `rusqlite`, the workspace database | A little. See below. |

`rustix`, `tokio`, `pin-project-lite` and `async-executor` were updated too: two had soundness warnings, two
were withdrawn releases. No crate was added, and both programs
still build with Rust 1.89.0, the declared minimum.

`serde_json` decides which bits a decimal becomes, and stored identities depend on them. So both versions read
the same 8 million numbers (random doubles, prices with up to 24 decimals, and the edge cases): every result
was equal bit for bit, with the same text when written and the same error when refused.

## Open: the bundled SQLite (RUSTSEC-2026-0459)

SQLite before 3.54.0 can return stale process memory when it opens a crafted database together with a crafted
`-wal` file. Someone must place both files on the computer and have them opened, so the risk is low for a local
workspace. Do not open a workspace folder from someone you do not trust.

The fix is in `libsqlite3-sys` 0.39, which needs a major `rusqlite` upgrade from 0.31. That changes the database
engine under every stored result, so it is a task of its own: SEC-RUST-SQLITE-001. Until then the finding is
listed in `src-tauri/.cargo/audit.toml`.

## Warnings that stay

- `chrono` is unmaintained. It is a direct dependency. No known defect; replace it when it next gets in the way.
- `glib` 0.18 (unsound iterator), `proc-macro-error`, `unic-*`, `zbus_names`, `zvariant` and `zvariant_derive`
  come with Tauri's Linux build or its build tools. They change only when Tauri changes them.

Warnings do not fail the scan.

## In CI

The `cargo-audit` job runs a pinned `cargo-audit` on every pull request, with the current database. A new
vulnerability fails it, as `npm audit --omit=dev` does for npm. When that happens:

1. Try `cargo update -p <crate> --precise <first patched version>`, then run the Rust tests. A change of
   `serde_json` can change how numbers are read, and the parity fixtures show it.
2. If there is no compatible fix, add the ID to `audit.toml` with a reason, and a board item.
3. Do not run a bare `cargo update`: it changes every crate at once.

To run it locally, in `src-tauri`:

```bash
cargo install cargo-audit --version 0.23.0 --locked
cargo audit
```

//! P02 boundary guard (docs/research-runtime-contract.md §0).
//!
//! The host-agnostic modules — the runtime, the runner orchestration, and the
//! database layer — must compile without the desktop: that is what lets a
//! headless service (P04) reuse them unchanged. One Cargo package cannot
//! express "these modules may not use `tauri`", so this test reads the
//! sources and asserts it, the same way `exprInterpreter.test.ts` scans its
//! own file for dynamic code. Line comments and doc comments are stripped
//! first, so the word may still appear in prose (this file included).

/// Every source file that must stay free of the desktop framework.
const HOST_AGNOSTIC_SOURCES: &[(&str, &str)] = &[
    ("runtime/mod.rs", include_str!("mod.rs")),
    ("runtime/lease.rs", include_str!("lease.rs")),
    ("runtime/backup.rs", include_str!("backup.rs")),
    ("runtime/commands.rs", include_str!("commands.rs")),
    ("runtime/connect.rs", include_str!("connect.rs")),
    ("runtime/host.rs", include_str!("host.rs")),
    ("runtime/control_api.rs", include_str!("control_api.rs")),
    (
        "runtime/control_client.rs",
        include_str!("control_client.rs"),
    ),
    ("runtime/service.rs", include_str!("service.rs")),
    ("service_main.rs", include_str!("../service_main.rs")),
    (
        "db/runtime_ledger.rs",
        include_str!("../db/runtime_ledger.rs"),
    ),
    ("db/mod.rs", include_str!("../db/mod.rs")),
    ("db/ownership.rs", include_str!("../db/ownership.rs")),
    ("db/repositories.rs", include_str!("../db/repositories.rs")),
    ("db/discovery.rs", include_str!("../db/discovery.rs")),
    (
        "db/validation_record.rs",
        include_str!("../db/validation_record.rs"),
    ),
    (
        "discovery_runner/mod.rs",
        include_str!("../discovery_runner/mod.rs"),
    ),
    (
        "discovery_runner/execution.rs",
        include_str!("../discovery_runner/execution.rs"),
    ),
    (
        "discovery_runner/numeric_admission.rs",
        include_str!("../discovery_runner/numeric_admission.rs"),
    ),
    ("identity.rs", include_str!("../identity.rs")),
    ("research/mod.rs", include_str!("../research/mod.rs")),
    (
        "research/history.rs",
        include_str!("../research/history.rs"),
    ),
    (
        "research/artifacts.rs",
        include_str!("../research/artifacts.rs"),
    ),
    (
        "research/trial_ledger.rs",
        include_str!("../research/trial_ledger.rs"),
    ),
    ("market/mod.rs", include_str!("../market/mod.rs")),
    ("market/registry.rs", include_str!("../market/registry.rs")),
    (
        "market/provenance.rs",
        include_str!("../market/provenance.rs"),
    ),
    ("market/snapshot.rs", include_str!("../market/snapshot.rs")),
    ("error.rs", include_str!("../error.rs")),
];

/// Code only: `//` line comments (including `///` and `//!`) removed.
fn without_line_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| match line.find("//") {
            Some(index) => &line[..index],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn host_agnostic_modules_never_name_the_desktop_framework() {
    let mut offenders = Vec::new();
    for (name, source) in HOST_AGNOSTIC_SOURCES {
        let code = without_line_comments(source);
        for (line_number, line) in code.lines().enumerate() {
            if line.contains("tauri") {
                offenders.push(format!("{name}:{}: {}", line_number + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "host-agnostic modules reference tauri:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_desktop_adapter_is_where_tauri_events_live() {
    // The inverse: the adapter exists and is the one place that emits through
    // the framework, so a reviewer looking for the sink finds exactly one.
    let adapter = without_line_comments(include_str!("../desktop/discovery_events.rs"));
    assert!(
        adapter.contains("use tauri::"),
        "the desktop adapter imports tauri"
    );
    assert!(adapter.contains("impl DiscoveryEventSink for TauriDiscoveryEventSink"));
}

/// P04a: the service binary must open the workspace the desktop owns, and
/// the desktop's directory is `<data dir>/<bundle identifier>` from its
/// config. The service cannot read that config (it must not name the
/// framework), so the identifier is a constant pinned here to the config.
#[test]
fn the_service_identifier_is_the_desktop_bundle_identifier() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    assert_eq!(config["identifier"], super::service::APP_IDENTIFIER);
}

#[test]
fn the_comment_stripper_keeps_code_and_drops_doc_prose() {
    let stripped =
        without_line_comments("let a = 1; // tauri in a comment\n/// tauri doc\nlet b = 2;");
    assert_eq!(stripped, "let a = 1; \n\nlet b = 2;");
}

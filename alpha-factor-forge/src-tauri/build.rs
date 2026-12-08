// Tauri build script. The Tauri build step (icons, config, capabilities) runs
// only with the default `desktop` feature; the headless service built with
// `--no-default-features` (AGENT-API-1) needs none of it.
fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build()
}

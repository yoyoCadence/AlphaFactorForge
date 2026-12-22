//! A directory for one test, empty at the start and gone at the end.
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::research::trial_ledger_workspace::registry_dir;

/// In a fixture struct this is the LAST field: fields drop in order, and
/// Windows cannot remove a database that is still open.
pub(crate) struct TestDir(PathBuf);

impl TestDir {
    pub(crate) fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            Self::at(std::env::temp_dir().join(format!("aff-{label}-{}-{n}", std::process::id())));
        std::fs::create_dir_all(&dir.0).unwrap();
        dir
    }

    /// Takes over `path` without creating it. Process ids are used again, so an
    /// interrupted run may have left files there.
    pub(crate) fn at(path: PathBuf) -> Self {
        clear(&path).unwrap();
        Self(path)
    }
}

/// Removes the directory and the trial registry that belongs to it, which lies
/// outside it.
fn clear(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?; // the registry's name needs an existing directory
    let registry = registry_dir(path).unwrap();
    if registry.exists() {
        std::fs::remove_dir_all(registry)?;
    }
    std::fs::remove_dir_all(path)
}

impl Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        if let Err(error) = clear(&self.0) {
            let message = format!("test directory {} not removed: {error}", self.0.display());
            // A second panic would abort the whole test binary.
            assert!(std::thread::panicking(), "{message}");
            eprintln!("{message}");
        }
    }
}

#[test]
fn leftovers_and_the_registry_are_gone_before_and_after() {
    let path = std::env::temp_dir().join(format!("aff-test-dir-{}", std::process::id()));
    let fill = || {
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("workspace.sqlite3"), "old").unwrap();
        let registry = registry_dir(&path).unwrap();
        std::fs::create_dir_all(&registry).unwrap();
        std::fs::write(registry.join("trial-ledger.sqlite3"), "old").unwrap();
        registry
    };
    let registry = fill();
    let dir = TestDir::at(path.clone());
    assert!(!path.exists() && !registry.exists());
    fill();
    drop(dir);
    assert!(!path.exists() && !registry.exists());
}

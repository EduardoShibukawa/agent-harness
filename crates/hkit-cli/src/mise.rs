//! `hkit mise sync [--repo <path>]`: idempotently inject hkit-managed tasks
//! into a repo's `mise.toml` without touching user-owned sections.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use hkit_core::sync_mise_tasks;
use std::fs;
use std::path::Path;

/// Run `mise sync`. Returns 0 on success, 1 on a filesystem error.
pub(crate) fn run_mise_sync(repo: &Path) -> u8 {
    let path = repo.join("mise.toml");
    if !path.is_file() {
        eprintln!("no mise.toml in {} (nothing to sync)", repo.display());
        return 1;
    }
    let before = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("failed to read {}: {e}", path.display());
            return 1;
        }
    };
    let after = sync_mise_tasks(&before);
    if after == before {
        println!("mise.toml: hkit tasks already up to date");
        return 0;
    }
    if let Err(e) = fs::write(&path, &after) {
        eprintln!("failed to write {}: {e}", path.display());
        return 1;
    }
    println!("mise.toml: synced 4 hkit tasks");
    0
}

#[cfg(test)]
mod tests {
    use super::run_mise_sync;
    use std::fs;
    use std::path::PathBuf;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-mise-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn sync_injects_tasks_and_is_idempotent() {
        let dir = temp_repo("sync");
        let path = dir.join("mise.toml");
        let _ = fs::write(&path, "[tools]\nbun = \"1.4.4\"\n");
        assert_eq!(run_mise_sync(&dir), 0);
        let once = fs::read_to_string(&path).unwrap_or_default();
        assert!(once.contains("[tasks.\"hkit:doctor\"]"));
        assert!(once.contains("hkit verify --diff --ratchet --layer all --repo ."));
        assert_eq!(run_mise_sync(&dir), 0);
        let twice = fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(once, twice);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_missing_mise_toml_fails() {
        let dir = temp_repo("missing");
        assert_eq!(run_mise_sync(&dir), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}

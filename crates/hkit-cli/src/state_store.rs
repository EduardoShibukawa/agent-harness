//! Sharded, file-locked JSON state store (`SPEC-H05` T04).
//!
//! Every mutation is serialized via an exclusive advisory lock on a sidecar
//! `<path>.lock`, applied to a read-modify-write transaction, and committed with
//! a `tmp.<pid>` + atomic `rename`. A corrupt JSON file fails closed instead of
//! being silently reset, so races and torn writes cannot lose updates.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use blake3::Hasher;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const SESSIONS_ROOT: &str = ".storage/state/sessions";
pub(crate) const DEFAULT_MAX_AGE_SECS: u64 = 7 * 24 * 3600;

/// Root directory holding all session shards.
pub(crate) fn sessions_root(repo: &Path) -> PathBuf {
    repo.join(SESSIONS_ROOT)
}

/// Directory for a session's shards. `session_id` is blake3-hashed to 16 hex
/// chars, which sanitizes hostile ids (e.g. `../../etc`) and prevents traversal.
pub(crate) fn session_dir(repo: &Path, session_id: &str) -> PathBuf {
    let digest = Hasher::new().update(session_id.as_bytes()).finalize();
    let shard = &digest.to_hex()[..16];
    sessions_root(repo).join(shard)
}

fn acquire_lock(path: &Path) -> Result<File, String> {
    let lock_path = PathBuf::from(format!("{}.lock", path.display()));
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create lock dir: {e}"))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("open lock '{}': {e}", lock_path.display()))?;
    file.lock()
        .map_err(|e| format!("lock '{}': {e}", lock_path.display()))?;
    Ok(file)
}

/// Read `path` as `T` (or `T::default()` when absent), apply `f`, then commit the
/// result atomically. The lock is held across the whole read-modify-write.
pub(crate) fn with_locked_json<T, R>(path: &Path, f: impl FnOnce(&mut T) -> R) -> Result<R, String>
where
    T: Serialize + DeserializeOwned + Default,
{
    let _guard = acquire_lock(path)?;
    let mut state: T = if path.exists() {
        let raw =
            fs::read_to_string(path).map_err(|e| format!("read '{}': {e}", path.display()))?;
        serde_json::from_str(&raw).map_err(|e| format!("corrupt '{}': {e}", path.display()))?
    } else {
        T::default()
    };
    let out = f(&mut state);
    let serialized =
        serde_json::to_string_pretty(&state).map_err(|e| format!("serialize state: {e}"))?;
    write_all_atomic(path, serialized.as_bytes()).map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// Advisory variant for best-effort stores (loop guard, hints): a corrupt file
/// is reset to `T::default()` rather than blocking the hook.
pub(crate) fn with_locked_json_or_default<T, R>(
    path: &Path,
    f: &mut impl FnMut(&mut T) -> R,
) -> Result<R, String>
where
    T: Serialize + DeserializeOwned + Default,
{
    let _guard = acquire_lock(path)?;
    let mut state: T = if path.exists() {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    } else {
        T::default()
    };
    let out = f(&mut state);
    if let Ok(serialized) = serde_json::to_string_pretty(&state) {
        let _ = write_all_atomic(path, serialized.as_bytes());
    }
    Ok(out)
}

/// Remove session shard directories whose newest file is older than
/// `max_age_secs`. Intended for stop/doctor invocation; best-effort.
pub(crate) fn gc(repo: &Path, max_age_secs: u64) {
    let root = repo.join(SESSIONS_ROOT);
    let now = now_secs();
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|k| k.is_dir()) {
            continue;
        }
        let mut newest = newest_mtime(&entry.path()).unwrap_or(0);
        if newest == 0 {
            // Empty shard dir: age it by its own mtime so it is not kept forever.
            newest = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
        }
        if newest > 0 && now.saturating_sub(newest) > max_age_secs {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn newest_mtime(dir: &Path) -> Option<u64> {
    let mut newest = 0;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        if let Ok(meta) = entry.metadata() {
            if let Ok(modified) = meta.modified() {
                if let Ok(secs) = modified.duration_since(UNIX_EPOCH) {
                    newest = newest.max(secs.as_secs());
                }
            }
        }
    }
    Some(newest)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// One-time migration: split legacy `.storage/loop_guard.json` sessions into
/// per-session shards, then rename the legacy file to `.migrated`.
pub(crate) fn migrate_legacy_loop_guard(repo: &Path) {
    let legacy = repo.join(".storage/loop_guard.json");
    let migrated = PathBuf::from(format!("{}.migrated", legacy.display()));
    if !legacy.exists() || migrated.exists() {
        return;
    }
    // Serialize concurrent first runs; re-check once the lock is held.
    let Ok(_guard) = acquire_lock(&legacy) else {
        return;
    };
    if !legacy.exists() || migrated.exists() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&legacy) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    let Some(sessions) = value.get("sessions").and_then(|s| s.as_object()) else {
        let _ = fs::rename(&legacy, &migrated);
        return;
    };
    for (id, session) in sessions {
        let path = session_dir(repo, id).join("loop_guard.json");
        if path.exists() {
            continue; // a live hook already wrote newer state for this session
        }
        let doc = serde_json::json!({ "sessions": { id: session } });
        if let Ok(json) = serde_json::to_string_pretty(&doc) {
            let _ = write_all_atomic(&path, json.as_bytes());
        }
    }
    let _ = fs::rename(&legacy, &migrated);
}

fn write_all_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = PathBuf::from(format!("{}.tmp.{}", path.display(), std::process::id()));
    {
        let mut handle = File::create(&tmp)?;
        handle.write_all(bytes)?;
        handle.sync_all()?;
    }
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::sync::{Arc, Barrier};
    use std::thread;

    #[derive(Default, Serialize, Deserialize)]
    struct Counter {
        value: u64,
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-state-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn session_dir_sanitizes_hostile_ids() {
        let dir = Path::new("/repo");
        let safe = session_dir(dir, "normal-id");
        let hostile = session_dir(dir, "../../etc/passwd");
        assert!(safe.starts_with(dir.join(SESSIONS_ROOT)));
        assert!(hostile.starts_with(dir.join(SESSIONS_ROOT)));
        assert_ne!(safe, hostile);
        assert_eq!(safe.file_name().unwrap_or_default().len(), 16);
    }

    #[test]
    fn locked_json_fails_closed_on_corrupt_file() {
        let dir = temp_dir("corrupt");
        let path = dir.join("state.json");
        let _ = fs::write(&path, "not json");
        assert!(with_locked_json::<Counter, _>(&path, |_| ()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_writes_lose_no_updates_and_never_corrupt_json() {
        let dir = temp_dir("parallel");
        let path = dir.join("counter.json");
        let (threads, increments) = (8_u64, 100_u64);
        let barrier = Arc::new(Barrier::new(threads as usize));
        let mut handles = Vec::new();
        for _ in 0..threads {
            let path = path.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                for _ in 0..increments {
                    let _ = with_locked_json::<Counter, _>(&path, |c| c.value += 1);
                }
            }));
        }
        for handle in handles {
            let _ = handle.join();
        }
        let raw = fs::read_to_string(&path).unwrap_or_default();
        let counter: Counter = serde_json::from_str(&raw).unwrap_or_default();
        assert_eq!(counter.value, threads * increments);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn advisory_helper_resets_corrupt_file() {
        let dir = temp_dir("advisory");
        let path = dir.join("state.json");
        let _ = fs::write(&path, "not json");
        let out = with_locked_json_or_default::<Counter, _>(&path, &mut |c| {
            c.value = 5;
            c.value
        });
        assert_eq!(out.ok(), Some(5));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_migration_splits_and_renames() {
        let dir = temp_dir("migrate");
        let _ = fs::create_dir_all(dir.join(".storage"));
        let raw = serde_json::json!({"sessions": {"s1": {"day": "2026-11-25"}}});
        let legacy = dir.join(".storage/loop_guard.json");
        let _ = fs::write(&legacy, raw.to_string());
        migrate_legacy_loop_guard(&dir);
        assert!(!legacy.exists());
        assert!(dir.join(".storage/loop_guard.json.migrated").exists());
        assert!(session_dir(&dir, "s1").join("loop_guard.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

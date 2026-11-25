//! Persistence helpers for the loop guard: load/save `.storage/loop_guard.json`
//! keyed by `session_id` and translate hook payloads into `ReadSignature`s.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{hook_state, rel};
use hkit_core::loop_guard::{LoopGuardStore, ReadSignature};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn state_path(repo: &Path) -> PathBuf {
    repo.join(".storage/loop_guard.json")
}

pub(crate) fn load(repo: &Path) -> LoopGuardStore {
    let path = state_path(repo);
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn save(repo: &Path, store: &LoopGuardStore) {
    let path = state_path(repo);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(store) {
        let _ = fs::write(path, serialized);
    }
}

pub(crate) fn session_key(payload: Option<&Value>) -> String {
    payload
        .and_then(|v| v.get("session_id").or_else(|| v.get("sessionId")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string()
}

fn value_as_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).or_else(|| {
        value
            .and_then(Value::as_i64)
            .and_then(|n| u64::try_from(n).ok())
    })
}

/// Build a normalized read signature from a hook payload. Returns `None` for
/// tools that do not participate in loop detection or when no path is present.
pub(crate) fn from_payload(repo: &Path, payload: Option<&Value>) -> Option<ReadSignature> {
    let val = payload?;
    let tool = hook_state::extract_tool_name(Some(val))?;
    if !hkit_core::loop_guard::is_read_only_tool(&tool) {
        return None;
    }
    let args = val
        .get("toolCall")
        .and_then(|c| c.get("args"))
        .or_else(|| val.get("tool_input"))
        .or_else(|| val.get("input"))
        .unwrap_or(val);
    let raw_path = hook_state::TOUCHED_PATH_KEYS
        .iter()
        .find_map(|key| args.get(*key).and_then(Value::as_str))
        .unwrap_or_default();
    if raw_path.is_empty() {
        return None;
    }
    let path = rel(repo, Path::new(raw_path.trim_start_matches("./")));
    let offset = value_as_u64(
        args.get("offset")
            .or_else(|| args.get("StartLine"))
            .or_else(|| args.get("start_line")),
    );
    let limit = value_as_u64(
        args.get("limit")
            .or_else(|| args.get("EndLine"))
            .or_else(|| args.get("end_line")),
    );
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    Some(ReadSignature::new(tool, path, offset, limit, pattern))
}

/// Whether the post payload represents a context compaction.
pub(crate) fn is_compaction(payload: Option<&Value>) -> bool {
    payload
        .and_then(|v| v.get("compaction"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || payload
            .and_then(|v| v.get("event"))
            .and_then(Value::as_str)
            .is_some_and(|s| s == "session.compacted")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn repo(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hkit-loop-guard-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn read_payload(path: &str, offset: Option<u64>, session: Option<&str>) -> Value {
        let mut args = json!({"filePath": path});
        if let Some(off) = offset {
            args["offset"] = json!(off);
        }
        let mut body = json!({"tool_name": "read", "tool_input": args});
        if let Some(sid) = session {
            body["session_id"] = json!(sid);
        }
        body
    }

    #[test]
    fn from_payload_normalizes_read_signature_and_skips_non_reads() {
        let root = Path::new("/repo");
        let parsed = from_payload(root, Some(&read_payload("/repo/src/a.rs", Some(20), None)));
        assert!(parsed.is_some());
        if let Some(sig) = parsed {
            assert_eq!(sig.tool, "read");
            assert_eq!(sig.path, "src/a.rs");
            assert_eq!(sig.offset, Some(20));
        }
        let edit = json!({"tool_name": "edit", "tool_input": {"filePath": "src/a.rs"}});
        assert!(from_payload(root, Some(&edit)).is_none());
        assert!(from_payload(root, None).is_none());
        let agy = json!({"tool_name": "read_file", "tool_input": {"Path": "src/a.rs", "StartLine": 10, "EndLine": 40}});
        if let Some(sig) = from_payload(root, Some(&agy)) {
            assert_eq!(sig.offset, Some(10));
            assert_eq!(sig.limit, Some(40));
        }
    }

    #[test]
    fn from_payload_uses_relative_and_pattern_fields() {
        let root = Path::new("/repo");
        let payload = json!({"tool_name": "grep_search", "tool_input": {
            "path": "./src/lib.rs", "pattern": "fn alpha", "limit": 50
        }});
        let parsed = from_payload(root, Some(&payload));
        assert!(parsed.is_some());
        if let Some(sig) = parsed {
            assert_eq!(sig.tool, "grep_search");
            assert_eq!(sig.path, "src/lib.rs");
            assert_eq!(sig.pattern.as_deref(), Some("fn alpha"));
            assert_eq!(sig.limit, Some(50));
        }
    }

    #[test]
    fn persistence_round_trip_records_third_read_denial_and_session_isolation() {
        let dir = repo("persist");
        let parsed = from_payload(&dir, Some(&read_payload("src/a.rs", None, Some("s1"))));
        assert!(parsed.is_some());
        let Some(sig) = parsed else { return };
        for _ in 0..2 {
            let mut store = load(&dir);
            let s = store.session_mut("s1");
            hkit_core::loop_guard::ensure_day(s, "2026-11-25");
            let _ = hkit_core::loop_guard::record_read(s, &sig);
            save(&dir, &store);
        }
        let mut loaded = load(&dir);
        assert!(hkit_core::loop_guard::should_deny(
            loaded.session_mut("s1"),
            &sig
        ));
        assert!(!hkit_core::loop_guard::should_deny(
            loaded.session_mut("s2"),
            &sig
        ));
        assert_eq!(loaded.session_mut("s1").file_read_counts["src/a.rs"], 2);

        hkit_core::loop_guard::reset_path(loaded.session_mut("s1"), "src/a.rs");
        save(&dir, &loaded);
        let mut reloaded = load(&dir);
        assert!(!hkit_core::loop_guard::should_deny(
            reloaded.session_mut("s1"),
            &sig
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compaction_payload_and_session_key_detection() {
        assert!(is_compaction(Some(&json!({"compaction": true}))));
        assert!(is_compaction(Some(&json!({"event": "session.compacted"}))));
        assert!(!is_compaction(Some(&json!({"tool_name": "read"}))));
        assert_eq!(session_key(Some(&json!({"session_id": "ses_1"}))), "ses_1");
        assert_eq!(session_key(None), "default");
    }
}

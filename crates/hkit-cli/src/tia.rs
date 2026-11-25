//! Test Impact Analysis: map changed files + Gold co-change pairs to a bounded
//! set of likely test files and verification commands. Co-change data comes from
//! the compact `co_change_top.json` projection in the Gold directory.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{collect_repo_source_files, rel, util::read_gold_json};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// Gold query cap. Deliberately 10 (vs. the 8 used for JIT hotspot warnings).
pub(crate) const CO_CHANGE_LIMIT: usize = 10;
const MAX_TEST_FILES: usize = 20;

/// Read `co_change_top.json` and return normalized `[{"file","partner","count"}]`
/// pairs restricted to `changed`, sorted by count desc and capped at `limit`.
/// Callers keep their own JSON fallback when this returns an empty vector.
pub(crate) fn load_co_change_parquet(
    repo: &Path,
    changed: &BTreeSet<String>,
    limit: usize,
) -> Vec<Value> {
    if changed.is_empty() {
        return Vec::new();
    }
    let Some(doc) = read_gold_json(repo, "co_change_top.json") else {
        return Vec::new();
    };
    let Some(rows) = doc.get("rows").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in rows {
        let Some(file) = row.get("file").and_then(Value::as_str) else {
            continue;
        };
        let Some(pairs) = row.get("top_pairs").and_then(Value::as_array) else {
            continue;
        };
        for pair in pairs {
            let Some(other) = pair.get("other").and_then(Value::as_str) else {
                continue;
            };
            if file.is_empty() || other.is_empty() {
                continue;
            }
            if !changed.contains(file) && !changed.contains(other) {
                continue;
            }
            out.push(json!({
                "file": file,
                "partner": other,
                "count": pair.get("co_change_count").and_then(Value::as_u64).unwrap_or(0),
            }));
        }
    }
    out.sort_by(|a, b| {
        let ca = a.get("count").and_then(Value::as_u64).unwrap_or(0);
        let cb = b.get("count").and_then(Value::as_u64).unwrap_or(0);
        cb.cmp(&ca)
    });
    out.truncate(limit);
    out
}

fn is_test_path(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    lower.contains("/test")
        || lower.contains("_test.")
        || lower.contains(".test.")
        || lower.contains("spec")
        || lower.starts_with("test")
}

fn path_related(candidate: &str, target: &str) -> bool {
    candidate == target || candidate.ends_with(target) || target.ends_with(candidate) || {
        let stem = |p: &str| {
            Path::new(p)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(p)
                .to_ascii_lowercase()
        };
        // Strip common test affixes so `tests/test_lib.rs` relates to
        // `src/lib.rs` (both normalize to "lib").
        let norm = |s: &str| {
            s.strip_prefix("test_")
                .or_else(|| s.strip_suffix("_test"))
                .or_else(|| s.strip_suffix(".test"))
                .unwrap_or(s)
                .to_string()
        };
        let (cs, ts) = (norm(&stem(candidate)), norm(&stem(target)));
        cs == ts || cs.starts_with(&ts) || ts.starts_with(&cs)
    }
}

/// Select likely-affected tests for `changed` files. Reads the Gold co-change
/// projection (capped at `CO_CHANGE_LIMIT`) and finds test files whose path
/// relates to a changed file or co-change partner. Deterministic, offline, fail-soft.
pub(crate) fn select_tests(repo: &Path, changed: &[String]) -> Value {
    let changed_set: BTreeSet<String> = changed.iter().cloned().collect();
    let pairs = load_co_change_parquet(repo, &changed_set, CO_CHANGE_LIMIT);

    let mut candidates: BTreeSet<String> = changed.iter().cloned().collect();
    for pair in &pairs {
        for key in ["file", "partner"] {
            if let Some(path) = pair.get(key).and_then(Value::as_str) {
                if !path.is_empty() {
                    candidates.insert(path.to_string());
                }
            }
        }
    }

    let mut test_files = Vec::new();
    for path in collect_repo_source_files(repo) {
        let r = rel(repo, &path);
        if !is_test_path(&r) {
            continue;
        }
        if candidates.iter().any(|c| path_related(&r, c)) {
            test_files.push(r);
        }
    }
    test_files.sort();
    test_files.dedup();
    test_files.truncate(MAX_TEST_FILES);

    let commands = select_commands(&test_files);
    json!({
        "changed": changed,
        "co_change": pairs,
        "test_files": test_files,
        "commands": commands,
        "selected": !test_files.is_empty(),
    })
}

fn select_commands(test_files: &[String]) -> Vec<String> {
    let mut rust = false;
    let mut python = false;
    let mut ts = false;
    for file in test_files {
        match Path::new(file).extension().and_then(|e| e.to_str()) {
            Some("rs") => rust = true,
            Some("py") => python = true,
            Some("ts" | "tsx" | "js" | "jsx") => ts = true,
            _ => {}
        }
    }
    let mut commands = Vec::new();
    if rust {
        commands.push("cargo test".to_string());
    }
    if python {
        commands.push("uv run pytest -q".to_string());
    }
    if ts {
        commands.push("npx vitest run".to_string());
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn is_test_path_recognizes_common_layouts() {
        assert!(is_test_path("crates/hkit-cli/tests/foo.rs"));
        assert!(is_test_path("src/foo_test.rs"));
        assert!(is_test_path("tests/test_impact.py"));
        assert!(is_test_path("module.spec.ts"));
        assert!(!is_test_path("src/main.rs"));
    }

    #[test]
    fn select_tests_falls_back_without_projection_and_bounds_output() {
        let dir = std::env::temp_dir().join(format!("hkit-tia-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::create_dir_all(dir.join("tests"));
        let _ = fs::write(dir.join("src/lib.rs"), "pub fn alpha() {}\n");
        let _ = fs::write(dir.join("tests/test_lib.rs"), "// test\n");
        let changed = vec!["src/lib.rs".to_string()];
        let value = select_tests(&dir, &changed);
        assert_eq!(value["changed"][0], "src/lib.rs");
        assert!(value["co_change"].as_array().is_some_and(|a| a.is_empty()));
        let tests = value["test_files"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        assert!(tests
            .iter()
            .any(|t| t.as_str() == Some("tests/test_lib.rs")));
        assert_eq!(value["commands"][0], "cargo test");
        assert_eq!(value["selected"], true);
        let rendered = serde_json::to_string(&value).unwrap_or_default();
        assert!(rendered.len() <= hkit_core::MAX_FAIL_OUTPUT_BYTES);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn co_change_projection_filters_scope_and_bounds() {
        let dir = std::env::temp_dir().join(format!("hkit-tia-gold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let gold = dir.join(".storage/medallion/gold");
        let _ = fs::create_dir_all(&gold);
        let _ = fs::write(
            gold.join("co_change_top.json"),
            r#"{"schema_version":"gold-projections/1","kind":"co_change_top","rows":[{"file":"src/lib.rs","top_pairs":[{"other":"tests/test_lib.rs","co_change_count":12},{"other":"src/other.rs","co_change_count":4}]},{"file":"src/unrelated.rs","top_pairs":[{"other":"tests/test_unrelated.rs","co_change_count":6}]}]}"#,
        );
        // Gold JSON only: no uv/python subprocess is spawned on this path.
        let file_scope = BTreeSet::from(["src/lib.rs".to_string()]);
        let pairs = load_co_change_parquet(&dir, &file_scope, 1);
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0]["file"].as_str().is_some_and(|f| f == "src/lib.rs"));
        assert_eq!(pairs[0]["count"].as_u64(), Some(12));
        let partner_scope = BTreeSet::from(["src/other.rs".to_string()]);
        let pairs = load_co_change_parquet(&dir, &partner_scope, CO_CHANGE_LIMIT);
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0]["partner"]
            .as_str()
            .is_some_and(|p| p == "src/other.rs"));

        let _ = fs::remove_dir_all(&dir);
    }
}

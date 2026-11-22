//! Test Impact Analysis: map changed files + Gold co-change pairs to a bounded
//! set of likely test files and verification commands. The duckdb parquet
//! reader here is shared with `codeintel` so the Gold table is read in one place.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{collect_repo_source_files, rel, run_cmd_in, util::gold_dir};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// Gold query cap. Deliberately 10 (vs. the 8 used for JIT hotspot warnings).
pub(crate) const CO_CHANGE_LIMIT: usize = 10;
const MAX_TEST_FILES: usize = 20;

/// Read `co_change_pairs.parquet` from the project Gold directory via a bounded
/// `uv run python -c` duckdb query, restricted to rows relevant to `changed`.
/// Returns normalized `[{"file","partner","count"}]`, sorted by count desc.
/// Callers keep their own JSON fallback when this returns an empty vector.
pub(crate) fn load_co_change_parquet(
    repo: &Path,
    changed: &BTreeSet<String>,
    limit: usize,
) -> Vec<Value> {
    if changed.is_empty() {
        return Vec::new();
    }
    let parquet = gold_dir(repo).join("co_change_pairs.parquet");
    if !parquet.is_file() {
        return Vec::new();
    }
    let work_dir = if repo.join("data-ml/pyproject.toml").is_file() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    };
    let literal = parquet
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let files = serde_json::to_string(&changed.iter().collect::<Vec<_>>())
        .unwrap_or_else(|_| "[]".to_string());
    let script = format!(
        "import json, duckdb; ch=json.loads(r'''{files}'''); lit=','.join(\"'\"+f.replace(\"'\",\"''\")+\"'\" for f in ch); c=duckdb.connect(); rows=c.execute(\"SELECT file_a, file_b, co_change_count FROM read_parquet('{literal}') WHERE file_a IN (\"+lit+\") OR file_b IN (\"+lit+\") ORDER BY co_change_count DESC, file_a ASC, file_b ASC LIMIT {limit}\").fetchall(); print(json.dumps([[str(a), str(b), int(n)] for a, b, n in rows]))"
    );
    let (ok, out) = run_cmd_in(&work_dir, "uv", &["run", "python", "-c", &script]);
    if !ok {
        return Vec::new();
    }
    let Some(Value::Array(rows)) = out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let file = row.get(0)?.as_str()?;
            let partner = row.get(1)?.as_str()?;
            if file.is_empty() || partner.is_empty() {
                return None;
            }
            Some(json!({
                "file": file,
                "partner": partner,
                "count": row.get(2).and_then(Value::as_u64).unwrap_or(0),
            }))
        })
        .collect()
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

/// Select likely-affected tests for `changed` files. Reads Gold co-change pairs
/// (LIMIT 10) and finds test files in the repo whose path relates to any changed
/// file or co-change partner. Deterministic, offline, bounded, fail-soft.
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
    fn select_tests_falls_back_without_parquet_and_bounds_output() {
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
}

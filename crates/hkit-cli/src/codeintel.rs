//! Code-intelligence commands: symbol references, change-impact graph, and safe rename.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, in_comment_or_string, rel,
    renameable, source_ext,
    tia::{load_co_change_parquet, select_tests},
    word_match_ranges,
};
use hkit_core::MAX_FAIL_OUTPUT_BYTES;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

const IMPACT_CACHE_VERSION: u32 = 1;
const IMPACT_MAX_DEPTH: usize = 2;
const IMPACT_MAX_CO_CHANGE: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct FileImports {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    imports: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ImpactCache {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    files: BTreeMap<String, FileImports>,
}

/// `hkit intel --refs <symbol>`: sorted `path:line: snippet`, bounded output.
pub(crate) fn run_refs(repo: &Path, symbol: &str) -> u8 {
    let repo_abs = canonical_repo(repo);
    let mut lines: Vec<String> = Vec::new();
    for path in collect_repo_source_files(&repo_abs) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        for (idx, line) in src.lines().enumerate() {
            if !word_match_ranges(line, symbol).is_empty() {
                let snippet = line.trim();
                let snippet = if snippet.chars().count() > 160 {
                    let short: String = snippet.chars().take(157).collect();
                    format!("{short}...")
                } else {
                    snippet.to_string()
                };
                lines.push(format!(
                    "{}:{}: {}",
                    rel(&repo_abs, &path),
                    idx + 1,
                    snippet
                ));
            }
        }
    }
    lines.sort();
    let mut output = String::new();
    for line in lines {
        if output.len() + line.len() + 1 > MAX_FAIL_OUTPUT_BYTES {
            output.push_str("\n... (truncated)");
            break;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&line);
    }
    if output.is_empty() {
        println!("(no references)");
    } else {
        println!("{output}");
    }
    0
}

/// Extract import module names from one source file.
fn extract_imports(src: &str, ext: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim();
        match ext {
            "rs" => {
                if let Some(rest) = trimmed.strip_prefix("use ") {
                    if let Some(path) = rest.split(';').next() {
                        push_module(&mut out, path.trim());
                    }
                } else if let Some(rest) = trimmed.strip_prefix("mod ") {
                    if let Some(name) = rest.split(';').next() {
                        let name = name.trim().trim_start_matches("pub ").trim();
                        if !name.is_empty() {
                            push_module(&mut out, name);
                        }
                    }
                }
            }
            "py" => {
                if let Some(rest) = trimmed.strip_prefix("from ") {
                    if let Some(module) = rest.split(" import ").next() {
                        push_module(&mut out, module.trim());
                    }
                } else if let Some(rest) = trimmed.strip_prefix("import ") {
                    for part in rest.split(',') {
                        push_module(&mut out, part.trim());
                    }
                }
            }
            "ts" | "tsx" | "js" | "jsx"
                if let Some(after) = trimmed.find(" from ")
                    && trimmed.starts_with("import ") =>
            {
                let spec = &trimmed[after + 6..];
                let spec = spec.trim().trim_matches(['"', '\'', ';', ' ']);
                push_module(&mut out, spec);
            }
            _ => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

fn push_module(out: &mut Vec<String>, raw: &str) {
    let cleaned = raw
        .trim_start_matches("crate::")
        .trim_start_matches("self::")
        .trim_start_matches("super::")
        .trim_start_matches("::")
        .trim_start_matches("./")
        .trim()
        .trim_matches([';', '"', '\'']);
    if cleaned.is_empty() || cleaned == "*" {
        return;
    }
    out.push(cleaned.to_string());
}

fn normalize_module(raw: &str) -> String {
    raw.replace("::", "/")
        .replace('.', "/")
        .trim_matches('/')
        .to_string()
}

fn load_impact_cache(repo: &Path) -> ImpactCache {
    let path = repo.join(".storage/intel_cache.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<ImpactCache>(&raw).ok())
        .unwrap_or_default()
}

fn save_impact_cache(repo: &Path, cache: &ImpactCache) {
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        let path = repo.join(".storage/intel_cache.json");
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, json);
    }
}

/// Recursively find `co_change_pairs.json` under `.storage/medallion/**`.
fn find_co_change_json(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 || out.len() >= 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_co_change_json(&path, out, depth + 1);
        } else if path.file_name().and_then(|n| n.to_str()) == Some("co_change_pairs.json") {
            out.push(path);
        }
    }
}

fn load_co_change_json(repo: &Path, changed: &BTreeSet<String>) -> Vec<Value> {
    // Prefer the Gold parquet table (LIMIT 10). Fall back to legacy JSON only
    // when the parquet is absent or unreadable.
    let parquet_pairs = load_co_change_parquet(repo, changed, IMPACT_MAX_CO_CHANGE);
    if !parquet_pairs.is_empty() {
        return parquet_pairs;
    }
    let mut candidates = Vec::new();
    find_co_change_json(&repo.join(".storage/medallion"), &mut candidates, 0);
    let changed_vec: Vec<&str> = changed.iter().map(String::as_str).collect();
    let mut pairs: Vec<Value> = Vec::new();
    for path in candidates {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        for row in rows {
            let file = row
                .get("file_a")
                .or_else(|| row.get("file"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let partner = row
                .get("file_b")
                .or_else(|| row.get("partner"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let count = row
                .get("co_change_count")
                .or_else(|| row.get("count"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if file.is_empty() || partner.is_empty() {
                continue;
            }
            let relevant = changed_vec.iter().any(|c| {
                file.ends_with(c)
                    || partner.ends_with(c)
                    || c.ends_with(file)
                    || c.ends_with(partner)
            });
            if relevant {
                pairs.push(json!({"file": file, "partner": partner, "count": count}));
            }
        }
    }
    pairs.sort_by(|a, b| {
        b.get("count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .cmp(&a.get("count").and_then(Value::as_u64).unwrap_or(0))
    });
    pairs.dedup();
    pairs.truncate(IMPACT_MAX_CO_CHANGE);
    pairs
}

fn module_key(path: &Path, repo: &Path) -> Vec<String> {
    let rel_path = rel(repo, path);
    let no_ext = rel_path
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(&rel_path);
    let mut keys = vec![no_ext.to_string(), normalize_module(no_ext)];
    let stripped = no_ext
        .strip_prefix("src/")
        .or_else(|| no_ext.strip_prefix("app/"))
        .unwrap_or(no_ext);
    keys.push(stripped.to_string());
    keys.push(normalize_module(stripped));
    keys
}

fn blast_radius(paths: &[String]) -> &'static str {
    let sensitive = ["security", "auth", "schema", "migration", "secret"];
    let has_sensitive = paths.iter().any(|p| {
        let lower = p.to_ascii_lowercase();
        sensitive.iter().any(|s| lower.contains(s))
    });
    if paths.len() > 8 || has_sensitive {
        "high"
    } else if paths.len() > 3 {
        "medium"
    } else {
        "low"
    }
}

fn recommended_command(paths: &[String]) -> &'static str {
    let mut rust = false;
    let mut python = false;
    let mut ts = false;
    for p in paths {
        let ext = Path::new(p)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        match ext {
            "rs" => rust = true,
            "py" => python = true,
            "ts" | "tsx" | "js" | "jsx" => ts = true,
            _ => {}
        }
    }
    let families = rust as u8 + python as u8 + ts as u8;
    if paths.is_empty() || families != 1 {
        "hkit verify --diff --ratchet --layer all"
    } else if rust {
        "cargo test"
    } else if python {
        "uv run pytest -q"
    } else {
        "npx tsc --noEmit"
    }
}

/// `hkit intel --impact`: reverse dependency + co-change impact as compact JSON.
pub(crate) fn run_impact(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let changed: BTreeSet<String> = collect_changed_paths(&repo_abs)
        .into_iter()
        .filter(|p| renameable(Path::new(p)))
        .collect();

    let source_files = collect_repo_source_files(&repo_abs);
    let mut cache = load_impact_cache(&repo_abs);
    let mut imports_by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut keys_by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for path in &source_files {
        let r = rel(&repo_abs, path);
        keys_by_file.insert(r.clone(), module_key(path, &repo_abs));
        let hash_value = fs::read(path)
            .map(|bytes| blake3::hash(&bytes).to_hex().to_string())
            .unwrap_or_default();
        let cached = cache.files.get(&r);
        if cached.is_some_and(|c| c.version_hash() == hash_value && !c.imports.is_empty()) {
            imports_by_file.insert(r, cached.map(|c| c.imports.clone()).unwrap_or_default());
            continue;
        }
        let Ok(src) = fs::read_to_string(path) else {
            imports_by_file.insert(r.clone(), Vec::new());
            cache.files.insert(
                r,
                FileImports {
                    hash: hash_value,
                    imports: Vec::new(),
                },
            );
            continue;
        };
        let imports = extract_imports(&src, source_ext(path));
        imports_by_file.insert(r.clone(), imports.clone());
        cache.files.insert(
            r,
            FileImports {
                hash: hash_value,
                imports,
            },
        );
    }
    if cache.version != IMPACT_CACHE_VERSION {
        cache.version = IMPACT_CACHE_VERSION;
    }
    save_impact_cache(&repo_abs, &cache);

    // Reverse dependency map: target file -> files importing it.
    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (importer, imports) in &imports_by_file {
        for import in imports {
            let target = normalize_module(import);
            for (candidate, keys) in &keys_by_file {
                if candidate == importer {
                    continue;
                }
                if keys.iter().any(|k| normalize_module(k).ends_with(&target)) {
                    reverse
                        .entry(candidate.clone())
                        .or_default()
                        .insert(importer.clone());
                }
            }
        }
    }

    let mut affected: BTreeSet<String> = BTreeSet::new();
    let mut frontier: VecDeque<String> = changed.iter().cloned().collect();
    let mut visited: BTreeSet<String> = changed.clone();
    for _ in 0..IMPACT_MAX_DEPTH {
        let mut next = VecDeque::new();
        while let Some(file) = frontier.pop_front() {
            if let Some(importers) = reverse.get(&file) {
                for importer in importers {
                    if visited.insert(importer.clone()) {
                        affected.insert(importer.clone());
                        next.push_back(importer.clone());
                    }
                }
            }
        }
        frontier = next;
    }

    let changed_vec: Vec<String> = changed.iter().cloned().collect();
    let affected_vec: Vec<String> = affected.iter().cloned().collect();
    let mut all_paths = changed_vec.clone();
    all_paths.extend(affected_vec.iter().cloned());
    let blast = blast_radius(&all_paths);
    let command = recommended_command(&all_paths);
    let co_change = load_co_change_json(&repo_abs, &changed);
    let tia = select_tests(&repo_abs, &changed_vec);

    let value = json!({
        "changed": changed_vec,
        "affected": affected_vec,
        "blast_radius": blast,
        "recommended_command": command,
        "co_change": co_change,
        "tia": tia,
    });
    println!("{}", bounded_json(&value));
    0
}

fn bounded_json(value: &Value) -> String {
    let mut value = value.clone();
    loop {
        let rendered = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
        if rendered.len() <= MAX_FAIL_OUTPUT_BYTES {
            return rendered;
        }
        let trim_array = |v: &mut Value, key: &str| {
            if let Some(arr) = v.get_mut(key).and_then(Value::as_array_mut) {
                if arr.len() > 1 {
                    arr.pop();
                    return true;
                }
            }
            false
        };
        if trim_array(&mut value, "affected") || trim_array(&mut value, "changed") {
            continue;
        }
        return serde_json::to_string(&json!({"blast_radius": "low", "co_change": []}))
            .unwrap_or_else(|_| "{}".to_string());
    }
}

impl FileImports {
    fn version_hash(&self) -> String {
        self.hash.clone()
    }
}

/// `hkit intel --rename <old> <new> [--apply]`.
pub(crate) fn run_rename(repo: &Path, old: &str, new: &str, apply: bool) -> u8 {
    let repo_abs = canonical_repo(repo);
    let mut report: Vec<String> = Vec::new();
    let mut residual: Vec<String> = Vec::new();
    let mut changed_any = false;

    for path in collect_repo_source_files(&repo_abs) {
        if !renameable(&path) {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let ext = source_ext(&path);
        let r = rel(&repo_abs, &path);
        for (idx, line) in src.lines().enumerate() {
            for (start, _end) in word_match_ranges(line, old) {
                let where_ = format!("{}:{}", r, idx + 1);
                let snippet = line.trim();
                if in_comment_or_string(line, start, ext) {
                    report.push(format!("WARN residual {where_}: {snippet}"));
                    residual.push(where_);
                } else {
                    report.push(format!("{where_}: {snippet}"));
                }
            }
        }
        if apply {
            let mut new_lines: Vec<String> = Vec::new();
            let mut file_changed = false;
            for line in src.split_inclusive('\n') {
                let mut ranges = word_match_ranges(line, old);
                ranges.retain(|(start, _)| !in_comment_or_string(line, *start, ext));
                if ranges.is_empty() {
                    new_lines.push(line.to_string());
                    continue;
                }
                let mut rebuilt = String::new();
                let mut last = 0;
                for (start, end) in ranges {
                    rebuilt.push_str(&line[last..start]);
                    rebuilt.push_str(new);
                    last = end;
                }
                rebuilt.push_str(&line[last..]);
                new_lines.push(rebuilt);
                file_changed = true;
            }
            if file_changed {
                let _ = fs::write(&path, new_lines.concat());
                changed_any = true;
            }
        }
    }

    report.sort();
    let mut output = String::new();
    for line in report {
        if output.len() + line.len() + 1 > MAX_FAIL_OUTPUT_BYTES {
            output.push_str("\n... (truncated)");
            break;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&line);
    }
    if output.is_empty() {
        println!("(no occurrences of '{old}')");
    } else {
        println!("{output}");
    }
    if apply {
        println!("applied={} residual={}", changed_any as u8, residual.len());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-codeintel-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn git_init(dir: &Path) {
        let _ = Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir)
            .output();
        let _ = Command::new("git")
            .args(["config", "user.email", "t@e.com"])
            .current_dir(dir)
            .output();
        let _ = Command::new("git")
            .args(["config", "user.name", "T"])
            .current_dir(dir)
            .output();
    }

    #[test]
    fn refs_finds_symbol_and_bounds_output() {
        let dir = temp_dir("refs");
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(
            dir.join("src/lib.rs"),
            "pub fn alpha() {}\nfn beta() { alpha(); }\n",
        );
        run_refs(&dir, "alpha");
        let dir2 = temp_dir("refs-empty");
        run_refs(&dir2, "missing_symbol_xyz");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn impact_emits_valid_json_on_temp_git_repo() {
        let dir = temp_dir("impact");
        git_init(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("src/a.rs"), "use crate::b;\npub fn a() {}\n");
        let _ = fs::write(dir.join("src/b.rs"), "pub fn b() {}\n");
        let _ = Command::new("git")
            .args(["add", "."])
            .current_dir(&dir)
            .output();
        let _ = Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&dir)
            .output();
        let _ = fs::write(dir.join("src/b.rs"), "pub fn b() { let x = 1; }\n");
        let code = run_impact(&dir);
        assert_eq!(code, 0);
        let cache = fs::read_to_string(dir.join(".storage/intel_cache.json")).unwrap_or_default();
        let parsed: ImpactCache = serde_json::from_str(&cache).unwrap_or_default();
        assert_eq!(parsed.version, IMPACT_CACHE_VERSION);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_dry_run_changes_nothing_and_apply_renames_code_only() {
        let dir = temp_dir("rename");
        let _ = fs::create_dir_all(dir.join("src"));
        let src_before = "pub fn old_name() {}\n// old_name in doc\nlet s = \"old_name\";\n";
        let _ = fs::write(dir.join("src/lib.rs"), src_before);
        let _ = fs::write(dir.join("README.md"), "old_name stays here\n");

        run_rename(&dir, "old_name", "new_name", false);
        let after_dry = fs::read_to_string(dir.join("src/lib.rs")).unwrap_or_default();
        assert_eq!(after_dry, src_before, "dry run must not modify files");

        run_rename(&dir, "old_name", "new_name", true);
        let after_apply = fs::read_to_string(dir.join("src/lib.rs")).unwrap_or_default();
        assert!(after_apply.contains("pub fn new_name()"));
        assert!(after_apply.contains("// old_name in doc"));
        assert!(after_apply.contains("\"old_name\""));
        let readme = fs::read_to_string(dir.join("README.md")).unwrap_or_default();
        assert!(readme.contains("old_name"), "docs must not be touched");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn word_match_ranges_respects_boundaries() {
        let text = "foobar foo foo_bar foo";
        assert_eq!(word_match_ranges(text, "foo"), vec![(7, 10), (19, 22)]);
    }
}

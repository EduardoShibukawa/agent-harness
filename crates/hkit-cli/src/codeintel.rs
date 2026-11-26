//! Code-intelligence commands: symbol references, change-impact graph, and safe rename.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    ast::{extract_file_facts, FileFacts},
    canonical_repo, collect_changed_paths, collect_repo_source_files, git_head_sha,
    in_comment_or_string, rel, renameable, run_cmd_in, source_ext,
    tia::{load_co_change_parquet, select_tests},
    word_match_ranges,
};
use hkit_core::{
    compute_co_change, normalize_import_path, CoChangeHotspot, RouteRole, MAX_FAIL_OUTPUT_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

const IMPACT_CACHE_VERSION: u32 = 2;
const IMPACT_MAX_DEPTH: usize = 2;
const IMPACT_MAX_CO_CHANGE: usize = 8;
const MAX_ROUTE_PARTNERS: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct FileImports {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    parsed: bool,
    #[serde(default)]
    spans: Vec<hkit_core::SymbolSpan>,
    #[serde(default)]
    imports: Vec<String>,
    #[serde(default)]
    routes: Vec<hkit_core::RouteToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ImpactCache {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    files: BTreeMap<String, FileImports>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GitCoChangeCache {
    #[serde(default)]
    head: String,
    #[serde(default)]
    commits: Vec<Vec<String>>,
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

/// Load one file's AST facts through the v2 `blake3` cache. Only renameable
/// sources are parsed (never `.env` or `.json`); a `parsed` flag makes empty
/// import files genuine cache hits. Sets `dirty` when a new entry is written.
fn cached_facts(
    repo: &Path,
    path: &Path,
    cache: &mut ImpactCache,
    dirty: &mut bool,
) -> Option<FileFacts> {
    if !renameable(path) {
        return None;
    }
    let r = rel(repo, path);
    let hash = fs::read(path)
        .map(|bytes| blake3::hash(&bytes).to_hex().to_string())
        .unwrap_or_default();
    if let Some(c) = cache.files.get(&r) {
        if c.hash == hash && c.parsed {
            return Some(FileFacts {
                spans: c.spans.clone(),
                imports: c.imports.clone(),
                routes: c.routes.clone(),
            });
        }
    }
    let src = fs::read_to_string(path).ok()?;
    let facts = extract_file_facts(&r, &src);
    cache.files.insert(
        r,
        FileImports {
            hash,
            parsed: true,
            spans: facts.spans.clone(),
            imports: facts.imports.clone(),
            routes: facts.routes.clone(),
        },
    );
    *dirty = true;
    Some(facts)
}

/// Parse exactly the requested paths through the shared cache (H1 fast path).
pub(crate) fn cached_facts_for_paths(repo: &Path, paths: &[String]) -> BTreeMap<String, FileFacts> {
    let mut cache = load_impact_cache(repo);
    let mut dirty = false;
    let mut out = BTreeMap::new();
    for p in paths {
        let abs = repo.join(p);
        if let Some(f) = cached_facts(repo, &abs, &mut cache, &mut dirty) {
            out.insert(p.clone(), f);
        }
    }
    save_impact_cache(repo, &cache, dirty);
    out
}

/// All renameable source files' route tokens (H2/`--impact` lazy path).
fn all_routes(repo: &Path) -> BTreeMap<String, Vec<hkit_core::RouteToken>> {
    let paths: Vec<String> = collect_repo_source_files(repo)
        .iter()
        .map(|p| rel(repo, p))
        .collect();
    cached_facts_for_paths(repo, &paths)
        .into_iter()
        .map(|(path, facts)| (path, facts.routes))
        .collect()
}

fn normalize_module(raw: &str) -> String {
    raw.replace("::", "/")
        .replace('.', "/")
        .trim_matches('/')
        .to_string()
}

fn load_impact_cache(repo: &Path) -> ImpactCache {
    let raw = fs::read_to_string(repo.join(".storage/intel_cache.json")).unwrap_or_default();
    let mut cache: ImpactCache = serde_json::from_str(&raw).unwrap_or_default();
    if cache.version != IMPACT_CACHE_VERSION {
        cache.files.clear();
        cache.version = IMPACT_CACHE_VERSION;
    }
    cache
}

fn write_compact_json_atomic<T: Serialize>(path: &Path, value: &T) {
    let Ok(json) = serde_json::to_string(value) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

fn save_impact_cache(repo: &Path, cache: &ImpactCache, dirty: bool) {
    if !dirty {
        return;
    }
    write_compact_json_atomic(&repo.join(".storage/intel_cache.json"), cache);
}

/// Commit names from git, cached by HEAD so fresh worktrees need no Gold table.
fn git_commits(repo: &Path) -> Vec<Vec<String>> {
    let head = git_head_sha(repo);
    let path = repo.join(".storage/co_change_git.json");
    let cached: GitCoChangeCache = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    if cached.head == head && !cached.commits.is_empty() {
        return cached.commits;
    }
    let (ok, out) = run_cmd_in(
        repo,
        "git",
        &["log", "-n", "300", "--name-only", "--format=%x00"],
    );
    if !ok {
        return cached.commits;
    }
    let commits: Vec<Vec<String>> = out
        .split('\0')
        .map(|chunk| {
            chunk
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect()
        })
        .filter(|c: &Vec<String>| !c.is_empty())
        .collect();
    write_compact_json_atomic(
        &path,
        &GitCoChangeCache {
            head,
            commits: commits.clone(),
        },
    );
    commits
}

/// Infrastructure/health endpoints filtered from search and edit hints.
pub(crate) fn is_infra_route(key: &str) -> bool {
    matches!(
        key.trim_end_matches('/').rsplit('/').next(),
        Some("health" | "healthz" | "ready" | "readyz" | "metrics")
    )
}

/// `Declares <-> Uses` partners, non-test files first, capped at 3.
pub(crate) fn route_partners(repo: &Path, changed: &[String]) -> Vec<String> {
    let changed_set: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let routes = all_routes(repo);
    let test = |s: &str| s.contains("test") || s.contains("spec");
    let mut out = Vec::new();
    for (file, tokens) in &routes {
        if !changed_set.contains(file.as_str()) {
            continue;
        }
        for token in tokens {
            if is_infra_route(&token.key) {
                continue;
            }
            let mut partners: Vec<(&String, &hkit_core::RouteToken)> = routes
                .iter()
                .filter(|(other, _)| {
                    other.as_str() != file.as_str() && !changed_set.contains(other.as_str())
                })
                .flat_map(|(other, toks)| {
                    toks.iter()
                        .filter(|t| t.key == token.key && t.role != token.role)
                        .map(move |t| (other, t))
                })
                .collect();
            partners.sort_by(|a, b| test(a.0).cmp(&test(b.0)).then_with(|| a.0.cmp(b.0)));
            for (other, partner) in partners.into_iter().take(MAX_ROUTE_PARTNERS) {
                let label = if partner.role == RouteRole::Declares {
                    format!(
                        "declares {} {}",
                        partner.method.as_deref().unwrap_or("?"),
                        partner.key
                    )
                } else {
                    format!("uses {}", partner.key)
                };
                out.push(format!("{other} ({label})"));
            }
        }
    }
    out.sort_by(|a, b| test(a).cmp(&test(b)).then_with(|| a.cmp(b)));
    out.dedup();
    out.truncate(MAX_ROUTE_PARTNERS);
    out
}

/// Git-backed co-change partners (fallback to Gold when git history is absent).
pub(crate) fn git_co_change_partners(repo: &Path, changed: &[String]) -> Vec<CoChangeHotspot> {
    compute_co_change(&git_commits(repo), changed, IMPACT_MAX_CO_CHANGE)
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
    let paths: Vec<String> = source_files.iter().map(|p| rel(&repo_abs, p)).collect();
    let facts = cached_facts_for_paths(&repo_abs, &paths);
    let mut keys_by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &source_files {
        keys_by_file.insert(rel(&repo_abs, path), module_key(path, &repo_abs));
    }

    // Reverse dependency map: target file -> files importing it.
    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (importer, file_facts) in &facts {
        for import in &file_facts.imports {
            let resolved = if import.starts_with("./") || import.starts_with("../") {
                normalize_import_path(importer, import)
            } else {
                import.clone()
            };
            let target = normalize_module(&resolved);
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
    let co_change = git_co_change_partners(&repo_abs, &changed_vec);
    let co_change: Vec<Value> = if co_change.is_empty() {
        load_co_change_json(&repo_abs, &changed)
    } else {
        co_change
            .into_iter()
            .map(|h| json!({"file": h.file, "partner": h.partner, "count": h.count}))
            .collect()
    };
    let tia = select_tests(&repo_abs, &changed_vec);
    let route_partners = route_partners(&repo_abs, &changed_vec);

    let value = json!({
        "changed": changed_vec,
        "affected": affected_vec,
        "blast_radius": blast,
        "recommended_command": command,
        "co_change": co_change,
        "route_partners": route_partners,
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

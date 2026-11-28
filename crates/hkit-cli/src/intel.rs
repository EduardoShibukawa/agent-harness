//! `hkit intel`: static symbols, fast ruff diagnostics, co-change hotspots, JIT delta.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo,
    codeintel::{run_impact, run_refs, run_rename},
    collect_changed_paths, collect_repo_source_files, run_cmd_in,
    util::read_gold_json,
};
use hkit_core::{
    build_symbol_map, extract_public_symbols, format_jit_context, CoChangeHotspot,
    JitContextBundle, LspDiagnostic, SymbolSignature, MAX_FAIL_OUTPUT_BYTES,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "capsule.rs"]
pub(crate) mod capsule;

const MAX_CO_CHANGE: usize = 8;
const MAX_DIAGNOSTICS: usize = 12;
const MAX_RUFF_FILES: usize = 20;
const MAX_MAP_READ_BYTES: usize = 2 * 1024 * 1024;
const MAP_SOURCE_EXTS: [&str; 6] = ["rs", "py", "ts", "tsx", "js", "jsx"];

pub(crate) fn rel_path(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(ext)
}

/// Resolve the file scope: explicit `--file`, git diff (`--diff`), or whole repo.
fn target_paths(repo: &Path, diff_only: bool, single_file: Option<&Path>) -> Option<Vec<PathBuf>> {
    if let Some(rel) = single_file {
        let joined = if rel.is_absolute() {
            rel.to_path_buf()
        } else {
            repo.join(rel)
        };
        if !joined.exists() {
            eprintln!("file not found: {}", joined.display());
            return None;
        }
        return Some(vec![joined]);
    }
    if diff_only {
        let mut changed = collect_changed_paths(repo);
        if changed.is_empty() {
            let (_, last) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD~1..HEAD"]);
            changed.extend(
                last.lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            );
        }
        return Some(
            changed
                .into_iter()
                .map(|rel| repo.join(rel))
                .filter(|p| p.exists() && p.is_file())
                .collect(),
        );
    }
    Some(collect_repo_source_files(repo))
}

fn static_symbols(repo: &Path, targets: &[PathBuf]) -> Vec<SymbolSignature> {
    let mut out = Vec::new();
    for path in targets {
        let Ok(src) = fs::read_to_string(path) else {
            continue;
        };
        out.extend(extract_public_symbols(&rel_path(repo, path), &src));
    }
    out
}

fn push_line(output: &mut String, line: String) {
    if output.len() + line.len() + 1 > MAX_FAIL_OUTPUT_BYTES {
        return;
    }
    if !output.is_empty() {
        output.push('\n');
    }
    output.push_str(&line);
}

fn persist_bundle(repo: &Path, bundle: &JitContextBundle) {
    let path = repo.join(".storage/jit_context.json");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(bundle) else {
        return;
    };
    // Atomic sibling rename: a concurrent reader never observes a half-written
    // JIT bundle, even when a post hook is killed mid-write.
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub(crate) fn load_previous_bundle(repo: &Path) -> Option<JitContextBundle> {
    let raw = fs::read_to_string(repo.join(".storage/jit_context.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Run `hkit intel`. Returns the process exit code (1 on missing `--file` target).
pub(crate) fn run_intel(diff_only: bool, repo: &Path, single_file: Option<&Path>, jit: bool) -> u8 {
    let repo_abs = canonical_repo(repo);
    let Some(targets) = target_paths(&repo_abs, diff_only, single_file) else {
        return 1;
    };
    let changed_files: Vec<String> = targets.iter().map(|p| rel_path(&repo_abs, p)).collect();
    let py_files: Vec<PathBuf> = targets
        .iter()
        .filter(|p| has_ext(p, "py"))
        .cloned()
        .collect();
    let symbols = static_symbols(&repo_abs, &targets);
    let (diagnostics, lsp_backend) = if jit && !py_files.is_empty() {
        (
            python_diagnostics(&repo_abs, &py_files),
            "fallback:ruff".to_string(),
        )
    } else {
        (Vec::new(), "fallback:static".to_string())
    };
    let co_change_hotspots = load_co_change_hotspots(&repo_abs, &changed_files);
    let bundle = JitContextBundle {
        changed_files,
        symbols,
        diagnostics,
        co_change_hotspots,
        lsp_backend,
    };
    if jit {
        persist_bundle(&repo_abs, &bundle);
        println!("{}", format_jit_context(&bundle, MAX_FAIL_OUTPUT_BYTES));
        return 0;
    }
    let mut output = String::new();
    for sym in &bundle.symbols {
        push_line(
            &mut output,
            format!("{}:{} [{}] {}", sym.path, sym.line, sym.kind, sym.signature),
        );
    }
    if output.is_empty() {
        println!("(no public symbols in target scope)");
    } else {
        println!("{output}");
    }
    0
}

pub(crate) fn map_rel_allowed(repo: &Path, path: &Path) -> bool {
    let rel = format!("/{}", rel_path(repo, path).replace('\\', "/"));
    ![
        "/.git/",
        "/.storage/",
        "/node_modules/",
        "/vendor/",
        "/target/",
        "/dist/",
        "/generated/",
        "/.venv/",
        "/__pycache__/",
        "/.mypy_cache/",
        "/.pytest_cache/",
        "/.ruff_cache/",
        "/.cache/",
    ]
    .iter()
    .any(|skip| rel.contains(skip))
}

pub(crate) fn collect_candidates_with_exts(
    repo: &Path,
    dir: &Path,
    exts: &[&str],
    out: &mut Vec<(u64, String, PathBuf)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if !map_rel_allowed(repo, &path) {
            continue;
        }
        if ft.is_dir() {
            collect_candidates_with_exts(repo, &path, exts, out);
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !exts.contains(&ext) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        out.push((meta.len(), rel_path(repo, &path), path));
    }
}

pub(crate) fn read_map_source(path: &Path, len: u64) -> Option<String> {
    if len <= MAX_MAP_READ_BYTES as u64 {
        return fs::read_to_string(path).ok();
    }
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(MAX_MAP_READ_BYTES);
    file.take(MAX_MAP_READ_BYTES as u64)
        .read_to_end(&mut buf)
        .ok()?;
    String::from_utf8(buf).ok()
}

/// Generate a deterministic symbol map for the largest eligible source files.
/// Returns the process exit code: 0 on success, 1 when `out` is unwritable.
pub(crate) fn run_symbol_map(repo: &Path, out: &Path, max_files: usize, max_chars: usize) -> u8 {
    let repo_abs = canonical_repo(repo);
    let mut candidates = Vec::new();
    collect_candidates_with_exts(&repo_abs, &repo_abs, &MAP_SOURCE_EXTS, &mut candidates);
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.truncate(max_files);

    let mut files: Vec<(String, String)> = Vec::new();
    for (len, rel, path) in candidates {
        let Some(src) = read_map_source(&path, len) else {
            continue;
        };
        files.push((rel, src));
        // Once the full map no longer fits, the final `build_symbol_map` call
        // truncates this file's symbol list on a line boundary at `max_chars`.
        if build_symbol_map(&files, usize::MAX).len() > max_chars {
            break;
        }
    }
    let map = build_symbol_map(&files, max_chars);
    let n_files = files.len();

    if let Some(parent) = out.parent() {
        if fs::create_dir_all(parent).is_err() {
            eprintln!("failed to create {}", parent.display());
            return 1;
        }
    }
    let mut tmp_name = out.as_os_str().to_os_string();
    tmp_name.push(format!(".tmp-{}", std::process::id()).as_str());
    let tmp = PathBuf::from(tmp_name);
    if fs::write(&tmp, map.as_bytes()).is_err() {
        let _ = fs::remove_file(&tmp);
        eprintln!("failed to write {}", tmp.display());
        return 1;
    }
    if fs::rename(&tmp, out).is_err() {
        let _ = fs::remove_file(&tmp);
        eprintln!("failed to replace {}", out.display());
        return 1;
    }
    println!("{} {} chars {} files", out.display(), map.len(), n_files);
    0
}

fn normalize_touched_path(repo_abs: &Path, touched: &str) -> Option<String> {
    let raw = Path::new(touched.trim());
    if touched.trim().is_empty() {
        return None;
    }
    let resolved = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        repo_abs.join(raw)
    };
    if !resolved.is_file() {
        return None;
    }
    let canon = fs::canonicalize(&resolved).unwrap_or(resolved);
    Some(rel_path(repo_abs, &canon))
}

const MAX_JIT_FILES: usize = 12;

/// Refresh `.storage/jit_context.json` from normalized changed paths, static
/// symbols, fast ruff diagnostics for changed Python files, and co-change
/// hotspots. No persistent daemon is spawned.
pub(crate) fn refresh_jit_delta(repo: &Path, touched_path: Option<&str>) {
    let repo_abs = canonical_repo(repo);
    let previous = load_previous_bundle(&repo_abs);
    let normalized_touch = touched_path.and_then(|p| normalize_touched_path(&repo_abs, p));
    let mut seen = std::collections::BTreeSet::new();
    let mut changed_files = Vec::new();
    // Put the most recently touched file first (fast JIT target), then preserve
    // uncommitted git diff files and prior JIT files so a read never erases edits.
    if let Some(ref rel) = normalized_touch {
        if seen.insert(rel.clone()) {
            changed_files.push(rel.clone());
        }
    }
    for rel in collect_changed_paths(&repo_abs) {
        if changed_files.len() >= MAX_JIT_FILES {
            break;
        }
        if seen.insert(rel.clone()) {
            changed_files.push(rel);
        }
    }
    if let Some(prev) = previous.as_ref() {
        for rel in &prev.changed_files {
            if changed_files.len() >= MAX_JIT_FILES {
                break;
            }
            if seen.insert(rel.clone()) {
                changed_files.push(rel.clone());
            }
        }
    }
    let targets: Vec<PathBuf> = changed_files
        .iter()
        .map(|rel| {
            let candidate = Path::new(rel);
            if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                repo_abs.join(candidate)
            }
        })
        .filter(|p| p.is_file())
        .collect();
    let py_files: Vec<PathBuf> = targets
        .iter()
        .filter(|p| has_ext(p, "py"))
        .cloned()
        .collect();
    let (diagnostics, lsp_backend) = if py_files.is_empty() {
        (Vec::new(), "fallback:static".to_string())
    } else {
        (
            python_diagnostics(&repo_abs, &py_files),
            "fallback:ruff".to_string(),
        )
    };
    let co_change_hotspots = {
        let hits = load_co_change_hotspots(&repo_abs, &changed_files);
        if hits.is_empty() {
            previous.map(|b| b.co_change_hotspots).unwrap_or_default()
        } else {
            hits
        }
    };
    let bundle = JitContextBundle {
        changed_files,
        symbols: static_symbols(&repo_abs, &targets),
        diagnostics,
        co_change_hotspots,
        lsp_backend,
    };
    persist_bundle(&repo_abs, &bundle);
}

/// Best-effort fast `ruff check --output-format json` diagnostics; never fails
/// intel. Resolves the subproject's own virtualenv, then `uv run --no-sync`,
/// then bare `ruff` on PATH. No persistent language server is involved.
fn python_diagnostics(repo: &Path, py_files: &[PathBuf]) -> Vec<LspDiagnostic> {
    let work_dir = crate::layers::find_manifest_dir(repo, "pyproject.toml")
        .unwrap_or_else(|| repo.to_path_buf());
    let mut args: Vec<String> = ["check", "--output-format", "json", "--no-cache"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    args.extend(
        py_files
            .iter()
            .take(MAX_RUFF_FILES)
            .map(|p| rel_path(&work_dir, p)),
    );
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let venv_ruff = work_dir.join(".venv/bin/ruff");
    let parsed = if venv_ruff.is_file() {
        let bin = venv_ruff.to_string_lossy().to_string();
        parse_ruff_json(repo, &run_cmd_in(&work_dir, &bin, &refs).1)
    } else {
        let mut uv_args: Vec<&str> = vec!["run", "--no-sync", "ruff"];
        uv_args.extend(refs.iter().copied());
        parse_ruff_json(repo, &run_cmd_in(&work_dir, "uv", &uv_args).1)
            .or_else(|| parse_ruff_json(repo, &run_cmd_in(&work_dir, "ruff", &refs).1))
    };
    parsed.unwrap_or_default()
}

/// Parse ruff's JSON array output. `None` means no usable JSON (missing binary,
/// config error, empty stdout), which lets the caller try the next fallback.
fn parse_ruff_json(repo: &Path, out: &str) -> Option<Vec<LspDiagnostic>> {
    let doc = out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())?;
    let entries = doc.as_array()?;
    Some(
        entries
            .iter()
            .take(MAX_DIAGNOSTICS)
            .filter_map(|entry| {
                let filename = entry.get("filename").and_then(Value::as_str)?;
                let line = entry
                    .get("location")
                    .and_then(|l| l.get("row"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let code = entry.get("code").and_then(Value::as_str).unwrap_or("ruff");
                let message = entry
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("ruff finding");
                Some(LspDiagnostic {
                    path: rel_path(repo, Path::new(filename)),
                    line: u32::try_from(line).unwrap_or(u32::MAX).max(1),
                    severity: "warning".to_string(),
                    message: format!("{code}: {message}"),
                    source: "ruff".to_string(),
                })
            })
            .collect(),
    )
}

/// Read `co_change_top.json` and emit hotspots whose file or partner is in scope.
fn load_co_change_hotspots(repo: &Path, changed_files: &[String]) -> Vec<CoChangeHotspot> {
    if changed_files.is_empty() {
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
            if !changed_files.iter().any(|c| c == file || c == other) {
                continue;
            }
            out.push(CoChangeHotspot {
                file: file.to_string(),
                partner: other.to_string(),
                count: pair
                    .get("co_change_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            });
        }
    }
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.partner.cmp(&b.partner))
    });
    out.truncate(MAX_CO_CHANGE);
    out
}

/// Dispatch `hkit intel` sub-modes. The new code-intel modes take precedence
/// over the legacy diff/LSP/JIT behavior so old invocations remain unchanged.
pub(crate) struct IntelArgs<'a> {
    pub(crate) diff_only: bool,
    pub(crate) repo: &'a Path,
    pub(crate) single_file: Option<&'a Path>,
    pub(crate) jit: bool,
    pub(crate) refs: Option<&'a str>,
    pub(crate) impact: bool,
    pub(crate) rename: Option<&'a [String]>,
    pub(crate) apply: bool,
}

pub(crate) fn run_intel_dispatch(args: IntelArgs<'_>) -> u8 {
    if let Some(symbol) = args.refs {
        return run_refs(args.repo, symbol);
    }
    if args.impact {
        return run_impact(args.repo);
    }
    if let Some(pair) = args.rename {
        if pair.len() == 2 {
            return run_rename(args.repo, &pair[0], &pair[1], args.apply);
        }
        return 1;
    }
    run_intel(args.diff_only, args.repo, args.single_file, args.jit)
}

#[cfg(test)]
#[path = "intel_tests.rs"]
mod extra_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_intel_jit_writes_bundle_and_bounds_output() {
        let dir = std::env::temp_dir().join(format!("hkit-intel-jit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(
            dir.join("src/lib.rs"),
            "pub fn run(a: u32) -> bool {\n    true\n}\n",
        );

        let code = run_intel(true, &dir, Some(Path::new("src/lib.rs")), true);
        assert_eq!(code, 0, "jit run on a temp repo must succeed");
        let raw = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
        let bundle: JitContextBundle = serde_json::from_str(&raw).unwrap_or_default();
        assert_eq!(bundle.lsp_backend, "fallback:static");
        assert!(bundle
            .changed_files
            .iter()
            .any(|f| f.ends_with("src/lib.rs")));
        assert!(bundle
            .symbols
            .iter()
            .any(|s| s.signature.contains("pub fn run")));
        let rendered = format_jit_context(&bundle, MAX_FAIL_OUTPUT_BYTES);
        assert!(rendered.len() <= MAX_FAIL_OUTPUT_BYTES);

        refresh_jit_delta(&dir, Some("src/lib.rs"));
        let refreshed =
            fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
        assert!(refreshed.contains("pub fn run"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn co_change_hotspots_read_gold_json_without_uv() {
        let dir = std::env::temp_dir().join(format!("hkit-intel-gold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let gold = dir.join(".storage/medallion/gold");
        let _ = fs::create_dir_all(&gold);
        let _ = fs::write(
            gold.join("co_change_top.json"),
            r#"{"schema_version":"gold-projections/1","kind":"co_change_top","rows":[{"file":"src/a.rs","top_pairs":[{"other":"tests/test_a.rs","co_change_count":9},{"other":"src/b.rs","co_change_count":3}]},{"file":"src/c.rs","top_pairs":[{"other":"src/d.rs","co_change_count":7}]}]}"#,
        );
        // Gold JSON only: no uv/python subprocess is spawned on this path.
        let hits = load_co_change_hotspots(&dir, &["src/a.rs".to_string()]);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].file, "src/a.rs");
        assert_eq!(hits[0].partner, "tests/test_a.rs");
        assert_eq!(hits[0].count, 9);
        assert_eq!(hits[1].count, 3);
        let partner_only = load_co_change_hotspots(&dir, &["src/d.rs".to_string()]);
        assert_eq!(partner_only.len(), 1);
        assert_eq!(partner_only[0].file, "src/c.rs");
        assert!(load_co_change_hotspots(&dir, &[]).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_jit_delta_accumulates_files_normalizes_paths_and_loads_hotspots() {
        let dir = std::env::temp_dir().join(format!("hkit-intel-accum-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::create_dir_all(dir.join("web"));
        let _ = fs::create_dir_all(dir.join(".storage/medallion/gold"));
        let _ = fs::write(
            dir.join("src/api.py"),
            "def get_summary(cid: str) -> dict:\n    return {}\n",
        );
        let _ = fs::write(
            dir.join("web/view.test.tsx"),
            "describe('overview', () => {});\n",
        );
        let _ = fs::write(
            dir.join(".storage/medallion/gold/co_change_top.json"),
            r#"{"schema_version":"gold-projections/1","kind":"co_change_top","rows":[{"file":"src/api.py","top_pairs":[{"other":"web/view.tsx","co_change_count":5}]}]}"#,
        );

        let abs_py = dir.join("src/api.py").to_string_lossy().to_string();
        refresh_jit_delta(&dir, Some(&abs_py));
        refresh_jit_delta(&dir, Some("web/view.test.tsx"));

        let raw = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
        let bundle: JitContextBundle = serde_json::from_str(&raw).unwrap_or_default();
        assert_eq!(
            bundle.changed_files,
            vec!["web/view.test.tsx".to_string(), "src/api.py".to_string()]
        );
        assert!(bundle
            .symbols
            .iter()
            .any(|s| s.signature.contains("def get_summary")));
        assert_eq!(bundle.co_change_hotspots.len(), 1);
        assert_eq!(bundle.co_change_hotspots[0].partner, "web/view.tsx");
        assert_eq!(bundle.lsp_backend, "fallback:ruff");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_diagnostics_prefers_subproject_venv_ruff_and_parses_json() {
        let dir = std::env::temp_dir().join(format!("hkit-intel-ruff-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::create_dir_all(dir.join(".venv/bin"));
        let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='sub'\n");
        let _ = fs::write(dir.join("src/api.py"), "def broken(:\n");
        let fake = dir.join(".venv/bin/ruff");
        let payload = r#"[{"filename":"src/api.py","location":{"row":7},"code":"E999","message":"bad syntax"}]"#;
        let _ = fs::write(&fake, format!("#!/bin/sh\nprintf '%s\\n' '{payload}'\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&fake, fs::Permissions::from_mode(0o755));
        }

        let diags = python_diagnostics(&dir, &[dir.join("src/api.py")]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].path, "src/api.py");
        assert_eq!(diags[0].line, 7);
        assert_eq!(diags[0].message, "E999: bad syntax");

        let _ = fs::remove_dir_all(&dir);
    }
}

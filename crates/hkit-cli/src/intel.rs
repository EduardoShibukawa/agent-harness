//! `hkit intel`: on-demand LSP probe, static symbols, co-change hotspots, JIT delta.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo,
    codeintel::{run_impact, run_refs, run_rename},
    collect_changed_paths, collect_repo_source_files, enhanced_path, run_cmd_in,
    util::{pump_stdout, read_gold_json},
};
use hkit_core::{
    build_lsp_did_open_notification, build_lsp_document_symbol_request,
    build_lsp_initialize_request, decode_lsp_frames, encode_lsp_frame, extract_public_symbols,
    format_jit_context, parse_lsp_document_symbols, CoChangeHotspot, JitContextBundle,
    LspDiagnostic, SymbolSignature, MAX_FAIL_OUTPUT_BYTES,
};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LSP_TIMEOUT_MS: u64 = 2500;
const MAX_LSP_FILES: usize = 3;
const MAX_CO_CHANGE: usize = 8;
const MAX_DIAGNOSTICS: usize = 12;
const MAX_RUFF_FILES: usize = 20;

fn rel_path(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(ext)
}

fn uri_for(path: &Path) -> String {
    format!("file://{}", path.display())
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

fn load_previous_bundle(repo: &Path) -> Option<JitContextBundle> {
    let raw = fs::read_to_string(repo.join(".storage/jit_context.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

fn active_improvement_line(repo: &Path) -> Option<String> {
    let raw = fs::read_to_string(repo.join(".storage/harness/improvements/active_candidate.json"))
        .ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let changes = val.get("changes")?.as_object()?;
    let guidance = changes
        .get("system_prompt_additions")
        .or_else(|| changes.get("tool_instructions"))
        .and_then(Value::as_str)?
        .trim();
    if guidance.is_empty() {
        return None;
    }
    let clipped: String = guidance
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect();
    Some(format!("active_improvement: {clipped}"))
}

/// Run `hkit intel`. Returns the process exit code (1 on missing `--file` target).
pub(crate) fn run_intel(
    diff_only: bool,
    repo: &Path,
    single_file: Option<&Path>,
    use_lsp: bool,
    jit: bool,
) -> u8 {
    let repo_abs = canonical_repo(repo);
    let Some(targets) = target_paths(&repo_abs, diff_only, single_file) else {
        return 1;
    };
    let changed_files: Vec<String> = targets.iter().map(|p| rel_path(&repo_abs, p)).collect();
    let rust_files: Vec<PathBuf> = targets
        .iter()
        .filter(|p| has_ext(p, "rs"))
        .cloned()
        .collect();
    let py_files: Vec<PathBuf> = targets
        .iter()
        .filter(|p| has_ext(p, "py"))
        .cloned()
        .collect();
    let probed = if use_lsp && !rust_files.is_empty() {
        probe_rust_analyzer(&repo_abs, &rust_files)
    } else {
        None
    };
    let (symbols, lsp_backend) = match probed.filter(|s| !s.is_empty()) {
        Some(lsp_symbols) => (lsp_symbols, "rust-analyzer".to_string()),
        None => (
            static_symbols(&repo_abs, &targets),
            "fallback:static".to_string(),
        ),
    };
    let diagnostics = if (use_lsp || jit) && !py_files.is_empty() {
        python_diagnostics(&repo_abs, &py_files)
    } else {
        Vec::new()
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
        if let Some(tip) = active_improvement_line(&repo_abs) {
            println!("{tip}");
        }
        return 0;
    }
    let mut output = String::new();
    for sym in &bundle.symbols {
        push_line(
            &mut output,
            format!("{}:{} [{}] {}", sym.path, sym.line, sym.kind, sym.signature),
        );
    }
    if use_lsp {
        for diag in &bundle.diagnostics {
            push_line(
                &mut output,
                format!(
                    "{}:{} [{}] {}",
                    diag.path, diag.line, diag.severity, diag.message
                ),
            );
        }
    }
    if output.is_empty() {
        println!("(no public symbols in target scope)");
    } else {
        println!("{output}");
    }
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

/// Best-effort on-demand `rust-analyzer` probe with a hard bounded timeout.
/// Runs a minimal initialize -> didOpen -> documentSymbol -> shutdown handshake.
fn probe_rust_analyzer(repo: &Path, rust_files: &[PathBuf]) -> Option<Vec<SymbolSignature>> {
    let mut child = Command::new("rust-analyzer")
        .current_dir(repo)
        .env("PATH", enhanced_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || pump_stdout(stdout, tx));
    let deadline = Instant::now() + Duration::from_millis(LSP_TIMEOUT_MS);
    let mut buffer = Vec::new();
    let initialized = encode_lsp_frame(&build_lsp_initialize_request(1, &uri_for(repo)));
    let mut session = Vec::new();
    let mut targets: Vec<(u64, String)> = Vec::new();
    for (idx, path) in rust_files.iter().take(MAX_LSP_FILES).enumerate() {
        let text = fs::read_to_string(path).unwrap_or_default();
        let uri = uri_for(path);
        let id = 100 + idx as u64;
        session.extend(encode_lsp_frame(&build_lsp_did_open_notification(
            &uri, "rust", &text,
        )));
        session.extend(encode_lsp_frame(&build_lsp_document_symbol_request(
            id, &uri,
        )));
        targets.push((id, rel_path(repo, path)));
    }
    let ids: Vec<u64> = targets.iter().map(|(id, _)| *id).collect();
    let ready_ok = stdin
        .write_all(&initialized)
        .and_then(|_| stdin.flush())
        .is_ok()
        && collect_frames(&rx, &mut buffer, deadline, |frames| has_id(frames, 1))
            .iter()
            .any(|frame| frame.get("id").and_then(Value::as_u64) == Some(1));
    let mut symbols = Vec::new();
    if ready_ok {
        let mut payload =
            encode_lsp_frame(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
        payload.extend_from_slice(&session);
        if stdin
            .write_all(&payload)
            .and_then(|_| stdin.flush())
            .is_ok()
        {
            let frames = collect_frames(&rx, &mut buffer, deadline, |frames| {
                ids.iter().all(|id| has_id(frames, *id))
            });
            for frame in frames {
                let Some(id) = frame.get("id").and_then(Value::as_u64) else {
                    continue;
                };
                if let Some((_, rel)) = targets.iter().find(|(target_id, _)| *target_id == id) {
                    symbols.extend(parse_lsp_document_symbols(rel, &frame));
                }
            }
        }
    }
    let mut shutdown =
        encode_lsp_frame(&json!({"jsonrpc": "2.0", "id": 999, "method": "shutdown"}));
    shutdown.extend(encode_lsp_frame(
        &json!({"jsonrpc": "2.0", "method": "exit"}),
    ));
    let _ = stdin.write_all(&shutdown);
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    symbols.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.line.cmp(&b.line)));
    Some(symbols)
}

fn has_id(frames: &[Value], id: u64) -> bool {
    frames
        .iter()
        .any(|frame| frame.get("id").and_then(Value::as_u64) == Some(id))
}

fn collect_frames(
    rx: &mpsc::Receiver<Vec<u8>>,
    buffer: &mut Vec<u8>,
    deadline: Instant,
    done: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    loop {
        let frames = decode_lsp_frames(buffer);
        if done(&frames) {
            return frames;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return frames;
        }
        match rx.recv_timeout(remaining) {
            Ok(chunk) => buffer.extend_from_slice(&chunk),
            Err(_) => return decode_lsp_frames(buffer),
        }
    }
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
    pub(crate) use_lsp: bool,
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
    run_intel(
        args.diff_only,
        args.repo,
        args.single_file,
        args.use_lsp,
        args.jit,
    )
}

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

        let code = run_intel(true, &dir, Some(Path::new("src/lib.rs")), false, true);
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

        let imp_dir = dir.join(".storage/harness/improvements");
        let _ = fs::create_dir_all(&imp_dir);
        let _ = fs::write(
            imp_dir.join("active_candidate.json"),
            r#"{"changes":{"system_prompt_additions":"Use absolute workspace paths"}}"#,
        );
        assert_eq!(
            active_improvement_line(&dir).as_deref(),
            Some("active_improvement: Use absolute workspace paths")
        );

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

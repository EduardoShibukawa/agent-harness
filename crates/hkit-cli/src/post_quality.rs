//! PostToolUse quality hints: file-budget and code-quality checks.
//! Called from hook_state.rs. Sans-IO logic lives in hkit-core (complexity.rs).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::config::load_harness_config;
use crate::hints::HintDelivery;
use crate::verify::is_slop_scan_path;
use hkit_core::{
    analyze_source_complexity, features::Mode, has_intra_file_duplicate_block, is_test_path,
    normalize_hook_payload, HookDecision, SlopBudget,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Run a command with a timeout, capturing stdout+stderr.
fn run_cmd_timeout(dir: &Path, cmd: &str, timeout: Duration) -> (bool, String) {
    let tmp = std::env::temp_dir().join(format!("hkit-pc-{}.log", std::process::id()));
    let Ok(out_file) = fs::File::create(&tmp) else {
        return (true, String::new());
    };
    let Ok(err_file) = out_file.try_clone() else {
        let _ = fs::remove_file(&tmp);
        return (true, String::new());
    };
    let Ok(mut child) = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(dir)
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
        .spawn()
    else {
        let _ = fs::remove_file(&tmp);
        return (false, format!("failed to spawn post-check: {cmd}"));
    };
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break None,
        }
    };
    let raw = fs::read_to_string(&tmp).unwrap_or_default();
    let _ = fs::remove_file(&tmp);
    match status {
        Some(st) if st.success() => (true, raw),
        Some(_) => (false, raw),
        None => (
            false,
            format!("timed out after {}s\n{raw}", timeout.as_secs()),
        ),
    }
}

fn format_post_check_failure(cmd: &str, raw: &str) -> String {
    let mut lines: Vec<&str> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(8)
        .collect();
    if lines.is_empty() {
        lines.push("exited non-zero");
    }
    let body = format!("[hkit post-check] '{cmd}' failed:\n{}", lines.join("\n"));
    body.chars().take(600).collect()
}

/// Return (rel_path, abs_path) for a mutated repository file from the hook payload.
fn touched_repo_file(repo: &Path, payload: Option<&Value>) -> Option<(String, PathBuf)> {
    let norm = normalize_hook_payload(payload?);
    if norm.tool_name.is_empty() || !hkit_core::is_mutating_tool(&norm.tool_name) {
        return None;
    }
    let raw_path = norm
        .target_path
        .or_else(|| crate::hook_state::extract_touched_path(payload))?;
    let abs = if Path::new(&raw_path).is_absolute() {
        Path::new(&raw_path).to_path_buf()
    } else {
        repo.join(&raw_path)
    };
    let rel_path = crate::rel(repo, &abs);
    if rel_path.starts_with("..") {
        return None;
    }
    Some((rel_path, abs))
}

/// Debounce on per-file blake3 hash. Returns true if the file changed since last check.
fn debounce_file_hash(cache_path: &Path, rel_path: &str, bytes: &[u8]) -> bool {
    let file_hash = format!("blake3:{}", blake3::hash(bytes).to_hex());
    let mut cache: HashMap<String, String> = fs::read_to_string(cache_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cache.get(rel_path).is_some_and(|h| h == &file_hash) {
        return false;
    }
    cache.insert(rel_path.to_string(), file_hash);
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&cache) {
        let _ = fs::write(cache_path, json);
    }
    true
}

/// Single literal for the allow marker to avoid self-counting.
const ALLOW_MARKER: &str = "#[allow(";

/// Count suppressions in source according to SPEC-H56 rules.
/// - Lines with `# noqa`, `# type: ignore`, `@ts-expect-error` always count.
/// - `#[allow(` lines count only when NOT in a test-only attribute run.
/// - An attribute run = consecutive lines whose trimmed text starts with `#[`.
/// - A run is test-only iff a line (after removing trailing `//` comment and trimming)
///   equals exactly `#[cfg(test)]`.
pub(crate) fn count_suppressions(src: &str) -> u32 {
    let mut count = 0u32;
    let mut in_run = false;
    let mut run_has_cfg_test = false;
    let mut run_allow_count = 0u32;

    for line in src.lines() {
        let trimmed = line.trim();
        let is_attr = trimmed.starts_with("#[");

        if is_attr {
            // Check for test-only marker (exact match after stripping trailing // comment)
            let without_comment = trimmed
                .split_once("//")
                .map(|(a, _)| a)
                .unwrap_or(trimmed)
                .trim();
            if without_comment == "#[cfg(test)]" {
                run_has_cfg_test = true;
            }
            if trimmed.contains(ALLOW_MARKER) {
                run_allow_count += 1;
            }
            in_run = true;
        } else {
            // Flush the current run
            if in_run {
                if !run_has_cfg_test {
                    count += run_allow_count;
                }
                in_run = false;
                run_has_cfg_test = false;
                run_allow_count = 0;
            }
            // Always-count markers on non-attribute lines
            if trimmed.contains("# noqa")
                || trimmed.contains("# type: ignore")
                || trimmed.contains("@ts-expect-error")
            {
                count += 1;
            }
        }
    }

    // Flush at EOF
    if in_run && !run_has_cfg_test {
        count += run_allow_count;
    }

    count
}

/// Return (rule_id, issue) pairs for regressions vs a base (or absolute if base is None).
/// With `None` base: today's absolute checks.
/// With `Some(base)`: each limit rises to the base's own value:
///   - function lines: cur.max_function_lines > max(45, base.max_function_lines)
///   - nesting: cur.max_nesting_depth > max(4, base.max_nesting_depth)
///   - suppressions: count_suppressions(cur) > max(budget.max_suppressions, count_suppressions(base))
///   - duplicate blocks: cur has one && base had none
///
/// Same rule ids and issue texts as the absolute check.
pub(crate) fn quality_regressions(
    rel_path: &str,
    src: &str,
    base_src: Option<&str>,
    budget: &SlopBudget,
) -> Vec<(&'static str, String)> {
    let cur = analyze_source_complexity(rel_path, src);
    let cur_suppressions = count_suppressions(src);
    let cur_has_dup = has_intra_file_duplicate_block(src, 5);

    let (base_fn_limit, base_nest_limit, base_supp_limit, base_has_dup) = match base_src {
        Some(base) => {
            let base_complexity = analyze_source_complexity(rel_path, base);
            let base_suppressions = count_suppressions(base);
            let base_dup = has_intra_file_duplicate_block(base, 5);
            (
                base_complexity.max_function_lines.max(45),
                base_complexity.max_nesting_depth.max(4),
                base_suppressions.max(budget.max_suppressions),
                base_dup,
            )
        }
        None => (45, 4, budget.max_suppressions, false),
    };

    let mut out: Vec<(&'static str, String)> = Vec::new();

    if cur.max_function_lines > base_fn_limit {
        out.push((
            "HG-RATCHET-FUNCTION-LINES",
            format!(
                "function {} lines (target <= {})",
                cur.max_function_lines, base_fn_limit
            ),
        ));
    }
    if cur.max_nesting_depth > base_nest_limit {
        out.push((
            "HG-RATCHET-NESTING",
            format!(
                "nesting depth {} (target <= {})",
                cur.max_nesting_depth, base_nest_limit
            ),
        ));
    }
    if cur_suppressions > base_supp_limit {
        out.push((
            "HG-RATCHET-SUPPRESSIONS",
            format!(
                "{} suppressions (budget <= {})",
                cur_suppressions, base_supp_limit
            ),
        ));
    }
    if cur_has_dup && !base_has_dup {
        out.push((
            "HG-RATCHET-DUPLICATE-BLOCKS",
            "duplicated 5+ line block".to_string(),
        ));
    }

    out
}

/// Pure: return (rule_id, issue) pairs for function lines, nesting, suppressions, duplicate blocks.
/// No I/O. Called by maybe_check_code_quality after reading the file.
/// Delegates to quality_regressions with no base (absolute check).
pub(crate) fn quality_findings(
    rel_path: &str,
    src: &str,
    budget: &SlopBudget,
) -> Vec<(&'static str, String)> {
    quality_regressions(rel_path, src, None, budget)
}

/// Fast debounced PostToolUse quality check on mutated source files (`code_quality` group).
/// I/O only: find file, debounce, read, load config, then call quality_findings.
pub(crate) fn maybe_check_code_quality(
    repo: &Path,
    payload: Option<&Value>,
) -> Option<(String, String, String)> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    let ext = Path::new(&rel_path).extension().and_then(|e| e.to_str())?;
    if !matches!(ext, "py" | "rs" | "ts" | "tsx" | "js" | "jsx") || is_test_path(&rel_path) {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    if !debounce_file_hash(
        &repo.join(".storage/cq_check_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    let src = String::from_utf8_lossy(&bytes);
    let budget = load_harness_config(repo)
        .ok()
        .flatten()
        .map(|c| c.slop_budget)
        .unwrap_or_default();
    let findings = quality_findings(&rel_path, &src, &budget);
    if findings.is_empty() {
        return None;
    }
    // Use the first finding's rule_id as the primary id for the hint.
    let primary = findings[0].0;
    let msg = format!(
        "[hkit code-quality] ({primary}) {rel_path}: {}. Refactor into smaller cohesive helpers or flatten nesting.",
        findings.iter().map(|(_, issue)| issue.as_str()).collect::<Vec<_>>().join("; ")
    )
    .chars()
    .take(600)
    .collect();
    Some((primary.to_string(), rel_path, msg))
}

/// Advisory PostToolUse path-scoped checks with per-file-hash debounce and bounded timeout.
pub(crate) fn maybe_run_post_checks(repo: &Path, payload: Option<&Value>) -> Option<String> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    let cfg = load_harness_config(repo).ok()??;
    if cfg.post_checks.is_empty() {
        return None;
    }
    let commands = crate::verify_rules::select_verify_rules(
        &cfg.post_checks,
        std::slice::from_ref(&rel_path),
        true,
    );
    if commands.is_empty() {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    if !debounce_file_hash(
        &repo.join(".storage/post_check_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    for cmd in commands {
        let (ok, out) = run_cmd_timeout(repo, cmd, Duration::from_secs(5));
        if !ok {
            return Some(format_post_check_failure(cmd, &out));
        }
    }
    None
}

/// Edit-time hard-cap hint: check if a mutated source file exceeds the per-file line budget.
/// Returns (rel_path, hint_message) when the file is in scan roots, not a test, content changed,
/// and lines > budget.max_file_lines. The message is capped at 600 chars.
pub(crate) fn maybe_check_file_budget(
    repo: &Path,
    payload: Option<&Value>,
) -> Option<(String, String)> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    // Only scan roots (per harness.yaml slop_budget.scan_roots or builtins).
    let cfg = load_harness_config(repo).ok()??;
    let budget = &cfg.slop_budget;
    if !is_slop_scan_path(repo, &abs, &budget.scan_roots) {
        return None;
    }
    // Skip test files.
    if is_test_path(&rel_path) {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    // Debounce on content hash (separate cache from post_checks and code_quality).
    if !debounce_file_hash(
        &repo.join(".storage/file_budget_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    let src = String::from_utf8_lossy(&bytes);
    let lines = src.lines().count() as u32;
    if lines <= budget.max_file_lines {
        return None;
    }
    let msg = format!(
        "[hkit] (HG-RATCHET-FILE-LINES) {}: {} lines (budget <= {}); split or trim before verify.",
        rel_path, lines, budget.max_file_lines
    )
    .chars()
    .take(600)
    .collect();
    Some((rel_path.to_string(), msg))
}

/// Dispatch the file-budget and code-quality hints according to the `code_quality` feature mode.
/// Returns a single merged HintDelivery for deny mode, None for shadow/off.
/// For shadow mode, pushes one shadow deny per finding with shadow_basis = None.
/// Off mode returns before any file I/O.
pub(crate) fn dispatch_quality_hints(
    repo: &Path,
    payload: Option<&Value>,
    cq_mode: Mode,
    shadows: &mut Vec<(HookDecision, Option<String>)>,
) -> Option<HintDelivery> {
    // Check mode FIRST - return immediately for Off before any file I/O.
    if cq_mode == Mode::Off {
        return None;
    }

    // Run file-budget check.
    let fb = maybe_check_file_budget(repo, payload);
    // Run code-quality check (function lines, nesting, suppressions, duplicate blocks).
    let cq = maybe_check_code_quality(repo, payload);

    match (fb, cq) {
        (Some((fb_path, fb_msg)), Some((cq_id, _cq_path, cq_msg))) => {
            // Both fired: merge into one hint with file-budget id/kind, join texts with \n.
            let merged_text = format!("{}\n{}", fb_msg, cq_msg);
            match cq_mode {
                Mode::Deny => Some(HintDelivery {
                    id: "HG-RATCHET-FILE-LINES".to_string(),
                    text: merged_text,
                    kind: "file_budget",
                    paths: vec![fb_path], // same path once
                }),
                Mode::Shadow => {
                    // Push one shadow deny per finding.
                    let fb_decision = HookDecision::deny(
                        "HG-RATCHET-FILE-LINES",
                        fb_msg,
                        "Split or trim the file.".to_string(),
                    );
                    // shadow_basis must be None per SPEC-H45 AC-3.
                    shadows.push((fb_decision, None));
                    let cq_decision = HookDecision::deny(
                        &cq_id,
                        cq_msg,
                        "Refactor to satisfy code_quality thresholds.".to_string(),
                    );
                    shadows.push((cq_decision, None));
                    None
                }
                Mode::Off => None,
            }
        }
        (Some((fb_path, fb_msg)), None) => {
            // Only file-budget fired.
            match cq_mode {
                Mode::Deny => Some(HintDelivery {
                    id: "HG-RATCHET-FILE-LINES".to_string(),
                    text: fb_msg,
                    kind: "file_budget",
                    paths: vec![fb_path],
                }),
                Mode::Shadow => {
                    let decision = HookDecision::deny(
                        "HG-RATCHET-FILE-LINES",
                        fb_msg,
                        "Split or trim the file.".to_string(),
                    );
                    // shadow_basis must be None per SPEC-H45 AC-3.
                    shadows.push((decision, None));
                    None
                }
                Mode::Off => None,
            }
        }
        (None, Some((cq_id, cq_path, cq_msg))) => {
            // Only code-quality fired.
            match cq_mode {
                Mode::Deny => Some(HintDelivery {
                    id: cq_id,
                    text: cq_msg,
                    kind: "code_quality",
                    paths: vec![cq_path],
                }),
                Mode::Shadow => {
                    let decision = HookDecision::deny(
                        &cq_id,
                        cq_msg,
                        "Refactor to satisfy code_quality thresholds.".to_string(),
                    );
                    // shadow_basis must be None per SPEC-H45 AC-3.
                    shadows.push((decision, None));
                    None
                }
                Mode::Off => None,
            }
        }
        (None, None) => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
#[path = "post_quality_tests.rs"]
mod tests;

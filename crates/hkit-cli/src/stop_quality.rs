//! Stop-time code quality check: runs quality_regressions on changed files + ruff on Python files.
//! Called from hook_state.rs (T02 wires it). Pure-ish module with I/O bounded to 20 files.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::config::load_harness_config;
use crate::post_quality::quality_regressions;
use crate::util::{enhanced_path, run_cmd_in};
use crate::verify::is_slop_scan_path;
use hkit_core::{features, features::Mode, HookDecision};
use std::fs;
use std::path::{Path, PathBuf};

/// Read the HEAD blob for a tracked file. Returns the file content if it exists
/// at HEAD, otherwise None (new/untracked file, tree/submodule, non-UTF-8 blob,
/// unborn HEAD, or git error).
fn read_base_file(repo: &Path, rel_path: &str) -> Option<String> {
    let output = std::process::Command::new("git")
        .args([
            "cat-file",
            "blob",
            "--end-of-options",
            &format!("HEAD:{rel_path}"),
        ])
        .current_dir(repo)
        .env("PATH", enhanced_path())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Find an executable on PATH. Returns the absolute path if found and executable.
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        fs::metadata(path)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false)
    }
}

/// Pure parser for `git status --porcelain -z --untracked-files=all` output.
/// Returns up to 20 relative paths of changed/added/untracked files (skips deleted).
/// In -z mode, renames/copies are TWO entries: `R  <new>\0<old>\0` (no " -> ").
/// A rename/copy is detected when EITHER status column is R or C.
fn parse_porcelain_z(out: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut iter = out.split('\0').peekable();
    while let Some(entry) = iter.next() {
        if entry.is_empty() {
            continue;
        }
        if entry.len() < 4 {
            continue;
        }
        let status = &entry[..2];
        let path_part = &entry[3..];
        // Skip deleted (D in first or second position)
        if status.chars().any(|c| c == 'D') {
            continue;
        }
        // In -z mode, rename/copy (R/C) emits the NEW path here, and the OLD path
        // as the NEXT entry (with no XY status). Consume and skip the old path.
        // Check EITHER column for R or C (e.g., "R " or " R" or "C " or " C").
        if status.contains('R') || status.contains('C') {
            let _ = iter.next(); // skip the old path entry
        }
        let rel_path = path_part.to_string();
        if rel_path.starts_with("..") {
            continue;
        }
        files.push(rel_path);
        if files.len() >= 20 {
            break;
        }
    }
    files
}

/// Run ruff on the given Python files and return findings.
/// Skips silently if ruff is not on PATH.
fn ruff_findings(repo: &Path, py_files: &[String]) -> Vec<String> {
    let mut findings = Vec::new();
    if let Some(ruff_path) = find_on_path("ruff") {
        let mut args = vec!["check", "--quiet", "--output-format", "concise"];
        args.extend(py_files.iter().map(String::as_str));
        let (_, out) = run_cmd_in(repo, &ruff_path.to_string_lossy(), &args);
        for line in out.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Skip ruff summary lines
            if trimmed.starts_with("Found ") && trimmed.contains(" error") {
                continue;
            }
            if trimmed.starts_with("[*]") && trimmed.contains("fixable") {
                continue;
            }
            findings.push(trimmed.to_string());
        }
    }
    // No ruff on PATH -> skip silently
    findings
}

/// Collect changed files from git status --porcelain -z.
fn collect_changed_files_z(repo: &Path) -> Vec<String> {
    let (ok, out) = run_cmd_in(
        repo,
        "git",
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    );
    if !ok {
        return Vec::new();
    }
    parse_porcelain_z(&out)
}

/// True when `raw` is a Deny whose rule group mode is Deny.
/// This is the condition under which `with_code_quality` lets a deny win without running checks.
fn deny_wins(modes: &features::FeatureModes, raw: &HookDecision) -> bool {
    raw.decision == hkit_core::Decision::Deny
        && features::mode(modes, features::group_for_rule(&raw.rule_id)) == Mode::Deny
}

/// Run the code-quality check on changed files.
/// Returns a deny with findings, or `base` unchanged if no findings or code_quality is Off.
fn run_code_quality(
    repo: &Path,
    modes: &features::FeatureModes,
    base: HookDecision,
) -> HookDecision {
    // code_quality off -> no check
    if features::mode(modes, features::Group::CodeQuality) == Mode::Off {
        return base;
    }

    // Load harness config for slop_budget (scan_roots)
    let budget = load_harness_config(repo)
        .ok()
        .flatten()
        .map(|c| c.slop_budget)
        .unwrap_or_default();
    let scan_roots = &budget.scan_roots;

    // Collect changed files
    let changed = collect_changed_files_z(repo);
    if changed.is_empty() {
        return base;
    }

    // Filter: exists, extension in set, not test, in slop scope
    let mut kept = Vec::new();
    for rel_path in changed {
        let abs = repo.join(&rel_path);
        if !abs.exists() {
            continue;
        }
        let ext = match abs.extension().and_then(|e| e.to_str()) {
            Some(e) => e,
            None => continue,
        };
        if !matches!(ext, "py" | "rs" | "ts" | "tsx" | "js" | "jsx") {
            continue;
        }
        if hkit_core::is_test_path(&rel_path) {
            continue;
        }
        if !is_slop_scan_path(repo, &abs, scan_roots) {
            continue;
        }
        kept.push((rel_path, abs));
    }

    if kept.is_empty() {
        return base;
    }
    // Run quality_regressions on each kept file
    let mut findings = Vec::new();
    let mut py_files = Vec::new();
    for (rel_path, abs) in kept {
        let src = match fs::read_to_string(&abs) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let base_src = read_base_file(repo, &rel_path);
        for (rule_id, issue) in quality_regressions(&rel_path, &src, base_src.as_deref(), &budget) {
            findings.push(format!("{rel_path}: {rule_id} {issue}"));
        }
        if abs.extension().and_then(|e| e.to_str()) == Some("py") {
            py_files.push(rel_path);
        }
    }

    // Run ruff on Python files if available
    if !py_files.is_empty() {
        findings.extend(ruff_findings(repo, &py_files));
    }

    if findings.is_empty() {
        return base;
    }

    let n = findings.len();
    let first5 = findings
        .iter()
        .take(5)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    HookDecision::deny(
        "HG-STOP-CODE-QUALITY",
        format!("{n} code-quality findings in changed files:\n{first5}"),
        "Fix these findings (split long functions, reduce nesting, fix ruff errors), then finish again.",
    )
}

/// Stop-time code quality gate. Returns a deny if any findings, otherwise returns `raw` unchanged.
pub(crate) fn with_code_quality(
    repo: &Path,
    modes: &features::FeatureModes,
    raw: HookDecision,
) -> HookDecision {
    if deny_wins(modes, &raw) {
        return raw;
    }
    run_code_quality(repo, modes, raw)
}

/// Run code-quality check after an end-gate auto-verify allow.
/// Returns `run_code_quality(repo, modes, resolved)` iff `resolved` is an Allow
/// AND the original `raw` was a deny that would have won (so the check was skipped).
/// Otherwise returns `resolved` unchanged.
pub(crate) fn after_verify(
    repo: &Path,
    modes: &features::FeatureModes,
    raw: &HookDecision,
    resolved: HookDecision,
) -> HookDecision {
    if resolved.decision == hkit_core::Decision::Allow && deny_wins(modes, raw) {
        run_code_quality(repo, modes, resolved)
    } else {
        resolved
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
#[path = "stop_quality_tests.rs"]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
#[path = "stop_quality_cap_tests.rs"]
mod cap_tests;

//! `hkit risk --diff` advisory CLI (SPEC-H65 T02).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{canonical_repo, config::load_harness_config, run_cmd_in};
use hkit_core::risk::{classify, ChangeStatus, FileChange};
use hkit_core::OutputMode;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct RiskOutput {
    schema_version: &'static str,
    policy_version: &'static str,
    class: String,
    reasons: Vec<RiskReasonOut>,
    files: Vec<FileChangeOut>,
    changed_lines: usize,
}

#[derive(Serialize)]
struct RiskReasonOut {
    path: Option<String>,
    rule: String,
    class: String,
}

#[derive(Serialize)]
struct FileChangeOut {
    path: String,
    status: String,
    added: usize,
    removed: usize,
}

pub(crate) struct RiskArgs {
    pub diff: bool,
    pub base: Option<String>,
    pub json: bool,
    pub repo: PathBuf,
}

pub(crate) fn run_risk(args: RiskArgs, mode: OutputMode) -> u8 {
    let repo = canonical_repo(&args.repo);
    if !repo.join(".git").exists() {
        emit_early_fail(
            mode,
            "HG-NOT-A-REPO",
            &format!("not a git repository: {}", repo.display()),
        );
        return 2;
    }

    let changes = match collect_diff_changes(&repo, args.base.as_deref(), args.diff) {
        Ok(c) => c,
        Err(e) => {
            emit_early_fail(mode, "HG-DIFF-FAILED", &e);
            return 2;
        }
    };

    let prot = load_protected_paths(&repo);
    let assessment = classify(&changes, &prot);

    let total_changed_lines: usize = changes.iter().map(|c| c.added + c.removed).sum();

    let out = RiskOutput {
        schema_version: "risk_assessment/1",
        policy_version: "risk_floor/1",
        class: assessment.class.as_str().to_string(),
        reasons: assessment
            .reasons
            .into_iter()
            .map(|r| RiskReasonOut {
                path: r.path,
                rule: r.rule,
                class: r.class.as_str().to_string(),
            })
            .collect(),
        files: changes
            .into_iter()
            .map(|c| FileChangeOut {
                path: c.path,
                status: format!("{:?}", c.status).to_lowercase(),
                added: c.added,
                removed: c.removed,
            })
            .collect(),
        changed_lines: total_changed_lines,
    };

    let json = match serde_json::to_string_pretty(&out) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("FAIL [HG-RISK-SERIALIZE] {e}");
            return 2;
        }
    };

    if args.json || mode == OutputMode::Json {
        println!("{json}");
    } else {
        // Compact human-readable summary
        println!(
            "class={} files={} changed_lines={}",
            out.class,
            out.files.len(),
            out.changed_lines
        );
        for r in &out.reasons {
            let path = r.path.as_deref().unwrap_or("(global)");
            println!("  [{}] {}: {}", r.class, path, r.rule);
        }
    }
    0 // Advisory: always exit 0 on success
}

fn collect_diff_changes(
    repo: &Path,
    base: Option<&str>,
    diff_only: bool,
) -> Result<Vec<FileChange>, String> {
    let mut changes = Vec::new();

    if diff_only {
        let base_ref = base.unwrap_or("HEAD");
        // git diff --numstat -M --name-status <base>...
        let (ok_numstat, numstat_out) = run_cmd_in(
            repo,
            "git",
            &["diff", "--numstat", "-M", &format!("{base_ref}...")],
        );
        if !ok_numstat {
            return Err(format!("git diff --numstat failed: {numstat_out}"));
        }
        let (ok_namestatus, namestatus_out) = run_cmd_in(
            repo,
            "git",
            &["diff", "--name-status", "-M", &format!("{base_ref}...")],
        );
        if !ok_namestatus {
            return Err(format!("git diff --name-status failed: {namestatus_out}"));
        }

        // Parse numstat: added\removed\tpath (or added\removed\told_path\tnew_path for renames)
        let mut numstat_map: std::collections::HashMap<String, (usize, usize)> =
            std::collections::HashMap::new();
        for line in numstat_out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 {
                let added = parts[0].parse().unwrap_or(0);
                let removed = parts[1].parse().unwrap_or(0);
                // For renames, the path is the new path (last column)
                let path = parts.last().unwrap_or(&"").to_string();
                numstat_map.insert(path, (added, removed));
            } else if parts.len() == 2 {
                let added = parts[0].parse().unwrap_or(0);
                let removed = parts[1].parse().unwrap_or(0);
                let path = parts[1].to_string();
                numstat_map.insert(path, (added, removed));
            }
        }

        // Parse name-status for status codes
        for line in namestatus_out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.is_empty() {
                continue;
            }
            let status_char = parts[0].chars().next().unwrap_or('M');
            let (status, path) = match status_char {
                'A' => (ChangeStatus::Added, parts.get(1).unwrap_or(&"").to_string()),
                'D' => (
                    ChangeStatus::Deleted,
                    parts.get(1).unwrap_or(&"").to_string(),
                ),
                'R' => {
                    // R100\told\tnew
                    if parts.len() >= 3 {
                        (ChangeStatus::Renamed, parts[2].to_string())
                    } else {
                        (
                            ChangeStatus::Modified,
                            parts.get(1).unwrap_or(&"").to_string(),
                        )
                    }
                }
                _ => (
                    ChangeStatus::Modified,
                    parts.get(1).unwrap_or(&"").to_string(),
                ),
            };
            let (added, removed) = numstat_map.get(&path).copied().unwrap_or((0, 0));
            if !path.is_empty() {
                changes.push(FileChange {
                    path,
                    status,
                    added,
                    removed,
                });
            }
        }
    } else {
        // Working tree changes (same as verify --diff collects)
        let (ok_status, status_out) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
        if ok_status {
            for line in status_out.lines() {
                if line.len() > 3 {
                    let status_char = line.chars().next().unwrap_or('M');
                    let path = line[3..].trim().to_string();
                    let status = match status_char {
                        '?' => ChangeStatus::Added, // untracked
                        'A' => ChangeStatus::Added,
                        'D' => ChangeStatus::Deleted,
                        'R' => ChangeStatus::Renamed,
                        _ => ChangeStatus::Modified,
                    };
                    let (added, removed) = estimate_line_changes(repo, &path, status);
                    changes.push(FileChange {
                        path,
                        status,
                        added,
                        removed,
                    });
                }
            }
        }
        let (ok_diff, diff_out) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD"]);
        if ok_diff {
            for line in diff_out.lines() {
                let path = line.trim().to_string();
                if !path.is_empty() && !changes.iter().any(|c| c.path == path) {
                    let (added, removed) =
                        estimate_line_changes(repo, &path, ChangeStatus::Modified);
                    changes.push(FileChange {
                        path,
                        status: ChangeStatus::Modified,
                        added,
                        removed,
                    });
                }
            }
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes.dedup_by(|a, b| a.path == b.path);
    }

    Ok(changes)
}

fn estimate_line_changes(repo: &Path, path: &str, status: ChangeStatus) -> (usize, usize) {
    let full = repo.join(path);
    match status {
        ChangeStatus::Added => {
            if full.exists() {
                if let Ok(content) = std::fs::read_to_string(&full) {
                    return (content.lines().count(), 0);
                }
            }
            (0, 0)
        }
        ChangeStatus::Deleted => {
            // Try to get from git show HEAD:path
            let (ok, out) = run_cmd_in(repo, "git", &["show", &format!("HEAD:{path}")]);
            if ok {
                return (0, out.lines().count());
            }
            (0, 0)
        }
        ChangeStatus::Renamed => {
            // Hard to estimate without more git plumbing; fall back to 0
            (0, 0)
        }
        ChangeStatus::Modified => {
            // git diff --numstat for this file
            let (ok, out) = run_cmd_in(repo, "git", &["diff", "--numstat", "--", path]);
            if ok {
                for line in out.lines() {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if parts.len() >= 2 {
                        let added = parts[0].parse().unwrap_or(0);
                        let removed = parts[1].parse().unwrap_or(0);
                        return (added, removed);
                    }
                }
            }
            (0, 0)
        }
    }
}

fn load_protected_paths(repo: &Path) -> Vec<String> {
    match load_harness_config(repo) {
        Ok(Some(cfg)) => cfg.protected_paths,
        _ => Vec::new(),
    }
}

fn emit_early_fail(mode: OutputMode, code: &str, msg: &str) {
    match mode {
        OutputMode::Json => {
            let err = serde_json::json!({"error": code, "message": msg});
            println!("{}", serde_json::to_string(&err).unwrap_or_default());
        }
        _ => {
            eprintln!("FAIL [{code}] {msg}");
        }
    }
}

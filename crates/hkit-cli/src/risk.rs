//! `hkit risk --diff` advisory CLI (SPEC-H65 T02).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{canonical_repo, config::load_harness_config, run_cmd_in, verify_rules::diff_base};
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
        return emit_fail(
            mode,
            "HG-NOT-A-REPO",
            &format!("not a git repository: {}", repo.display()),
        );
    }
    if !args.diff {
        return emit_fail(mode, "HG-DIFF-FAILED", "--diff is required");
    }

    let base_oid = match resolve_base_oid(&repo, args.base.as_deref()) {
        Ok(oid) => oid,
        Err(e) => return emit_fail(mode, "HG-DIFF-FAILED", &e),
    };
    let changes = match collect_diff_changes(&repo, &base_oid) {
        Ok(c) => c,
        Err(e) => return emit_fail(mode, "HG-DIFF-FAILED", &e),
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

    let json = serde_json::to_string_pretty(&out).unwrap_or_else(|e| {
        eprintln!("FAIL [HG-RISK-SERIALIZE] {e}");
        std::process::exit(2)
    });
    if args.json || mode == OutputMode::Json {
        println!("{json}");
    } else {
        println!(
            "class={} files={} changed_lines={}",
            out.class,
            out.files.len(),
            out.changed_lines
        );
        for r in &out.reasons {
            println!(
                "  [{}] {}: {}",
                r.class,
                r.path.as_deref().unwrap_or("(global)"),
                r.rule
            );
        }
    }
    0
}

fn emit_fail(mode: OutputMode, code: &str, msg: &str) -> u8 {
    match mode {
        OutputMode::Json => {
            let err = serde_json::json!({"error": code, "message": msg});
            if let Ok(s) = serde_json::to_string(&err) {
                println!("{s}");
            }
        }
        _ => eprintln!("FAIL [{code}] {msg}"),
    }
    2
}

fn resolve_base_oid(repo: &Path, base: Option<&str>) -> Result<String, String> {
    if let Some(b) = base {
        let (ok, out) = run_cmd_in(
            repo,
            "git",
            &["rev-parse", "--verify", &format!("{b}^{{commit}}")],
        );
        if !ok {
            return Err(format!("invalid --base '{b}': {out}"));
        }
        let oid = out.trim().to_string();
        if oid.is_empty() {
            return Err(format!("--base '{b}' resolved to empty OID"));
        }
        Ok(oid)
    } else {
        diff_base(repo).ok_or_else(|| {
            "no resolvable diff base (worktree base, main, or origin/main)".to_string()
        })
    }
}

fn collect_diff_changes(repo: &Path, base_oid: &str) -> Result<Vec<FileChange>, String> {
    let mut changes = Vec::new();

    let (ok_numstat, numstat_out) = run_cmd_in(
        repo,
        "git",
        &["diff", "-z", "--numstat", "-M", base_oid, "--"],
    );
    if !ok_numstat {
        return Err(format!("git diff --numstat failed: {numstat_out}"));
    }
    let (ok_namestatus, namestatus_out) = run_cmd_in(
        repo,
        "git",
        &["diff", "-z", "--name-status", "-M", base_oid, "--"],
    );
    if !ok_namestatus {
        return Err(format!("git diff --name-status failed: {namestatus_out}"));
    }

    // Parse numstat -z output: each record is NUL-terminated, tab-separated.
    // Normal: "added\tremoved\tpath\0"
    // Rename: "added\tremoved\t\0old\0new\0" (empty path -> next two NUL records are old,new)
    // Binary: "-\t-\tpath\0"
    let mut numstat_map: std::collections::HashMap<String, (usize, usize)> =
        std::collections::HashMap::new();
    let tokens: Vec<&str> = numstat_out.split('\0').filter(|s| !s.is_empty()).collect();
    let mut i = 0;
    while i < tokens.len() {
        let record = tokens[i];
        let parts: Vec<&str> = record.split('\t').collect();
        if parts.len() != 3 {
            i += 1;
            continue;
        }
        let added = if parts[0] == "-" {
            0
        } else {
            parts[0].parse().unwrap_or(0)
        };
        let removed = if parts[1] == "-" {
            0
        } else {
            parts[1].parse().unwrap_or(0)
        };
        if parts[2].is_empty() {
            // Rename: next two tokens are old and new path
            if i + 2 < tokens.len() {
                let new_path = tokens[i + 2].to_string();
                numstat_map.insert(new_path, (added, removed));
                i += 3; // current + old + new
            } else {
                i += 1;
            }
        } else {
            numstat_map.insert(parts[2].to_string(), (added, removed));
            i += 1;
        }
    }

    // Parse name-status -z output: status token, then path(s).
    // A/D/M/T: one path. R/C: two paths (keep second).
    let ns: Vec<&str> = namestatus_out
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect();
    let mut j = 0;
    while j < ns.len() {
        let status_char = ns[j].chars().next().unwrap_or('M');
        j += 1;
        if j >= ns.len() {
            break;
        }
        let (status, path) = match status_char {
            'A' => (ChangeStatus::Added, ns[j].to_string()),
            'D' => (ChangeStatus::Deleted, ns[j].to_string()),
            'R' | 'C' => {
                // R/C: ns[j] is old, ns[j+1] is new
                if j + 1 < ns.len() {
                    let path = ns[j + 1].to_string();
                    j += 1;
                    (ChangeStatus::Renamed, path)
                } else {
                    j += 1;
                    continue;
                }
            }
            _ => (ChangeStatus::Modified, ns[j].to_string()),
        };
        j += 1;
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

    // Untracked files as Added with line count
    let (ok_untracked, untracked_out) = run_cmd_in(
        repo,
        "git",
        &["ls-files", "-z", "--others", "--exclude-standard"],
    );
    if ok_untracked {
        for path in untracked_out.split('\0').filter(|s| !s.is_empty()) {
            if !changes.iter().any(|c| c.path == path) {
                let added = std::fs::read_to_string(repo.join(path))
                    .map(|c| c.lines().count())
                    .unwrap_or(0);
                changes.push(FileChange {
                    path: path.to_string(),
                    status: ChangeStatus::Added,
                    added,
                    removed: 0,
                });
            }
        }
    }

    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes.dedup_by(|a, b| a.path == b.path);
    Ok(changes)
}

fn load_protected_paths(repo: &Path) -> Vec<String> {
    match load_harness_config(repo) {
        Ok(Some(cfg)) => cfg.protected_paths,
        _ => Vec::new(),
    }
}

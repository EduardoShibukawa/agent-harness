//! Docs-only dirty-tree stop gate (moved out of `hook_state.rs` for the 750L cap).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::run_cmd_in;
use hkit_core::HookDecision;
use std::fs;
use std::path::Path;

/// Dirty paths when every one is an allowlisted documentation file.
/// A clean tree or any other path takes the full receipt path instead.
pub(crate) fn docs_only_dirty(repo: &Path) -> Option<Vec<String>> {
    let (ok, status) = run_cmd_in(
        repo,
        "git",
        &["status", "--porcelain", "--untracked-files=all"],
    );
    if !ok {
        return None;
    }
    let mut paths = Vec::new();
    for line in status.lines() {
        if line.len() < 4 {
            continue;
        }
        let target = &line[3..];
        let pieces: Vec<&str> = target
            .split_once(" -> ")
            .map_or_else(|| vec![target], |(old, new)| vec![old, new]);
        for path in pieces {
            let allowlisted = matches!(
                path,
                "README.md"
                    | "ARCHITECTURE.md"
                    | "CONVENTIONS.md"
                    | "VISION_AND_MVP.md"
                    | "AGENTS.md"
                    | "CLAUDE.md"
            ) || ((path.starts_with("docs/") || path.starts_with("templates/"))
                && path.ends_with(".md"));
            if !allowlisted {
                return None;
            }
            paths.push(path.to_string());
        }
    }
    (!paths.is_empty()).then_some(paths)
}

/// Gate a docs-only dirty tree on config, CLAUDE.md budget and (when adopted)
/// the in-process contract, without requiring a code receipt.
pub(crate) fn docs_only_stop_decision(repo: &Path, dirty: &[String]) -> HookDecision {
    let budget = match crate::config::load_harness_config(repo) {
        Ok(Some(cfg)) => cfg.slop_budget.claude_md_max_lines,
        Ok(None) => hkit_core::config::SlopBudget::default().claude_md_max_lines,
        Err(err) => {
            return HookDecision::deny(
                "HG-STOP-DOCS-CONFIG",
                format!("docs-only dirty tree but harness.yaml is invalid: {err}"),
                "Fix harness.yaml before stopping on a docs-only tree.",
            )
        }
    };
    for name in ["AGENTS.md", "CLAUDE.md"] {
        if dirty.iter().any(|p| p == name) {
            let text = fs::read_to_string(repo.join(name)).ok();
            let count = text.as_deref().map(|t| t.lines().count());
            if count.is_none_or(|n| n > budget as usize) {
                return HookDecision::deny(
                    "HG-STOP-DOCS-CLAUDE-MD",
                    format!("{name} line count {count:?} exceeds budget {budget}"),
                    "Trim AGENTS.md/CLAUDE.md to the configured line budget.",
                );
            }
        }
    }
    if repo.join("docs/tasks").exists() {
        let (ok, log) =
            crate::contract::check_contract(repo, &crate::layers::LayerInputs::default());
        if !ok {
            let first = log
                .lines()
                .find(|line| !line.contains("HG-DOC-SKIPPED"))
                .unwrap_or("contract check failed");
            return HookDecision::deny(
                "HG-STOP-DOCS-CONTRACT",
                format!("docs-only dirty tree failed the contract: {first}"),
                "Fix the contract finding before stopping on a docs-only tree.",
            );
        }
    }
    HookDecision::allow(
        "HG-STOP-DOCS-ONLY",
        "docs-only dirty tree; no code receipt required",
    )
}

//! Thin I/O shell for the Sans-IO contract gates.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{config::load_harness_config, layers::LayerInputs, run_cmd_in};
use hkit_core::contract::{evaluate_docs, evaluate_task_diff, ContractFinding, ContractInputs};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Collect repo data and run the pure contract gates; fail closed on bad I/O.
pub(crate) fn check_contract(repo: &Path, opts: &LayerInputs) -> (bool, String) {
    let mut findings = Vec::new();
    let repo_files = repo_files(repo, &mut findings);
    let horizons = horizons(repo, &mut findings);
    let legacy = legacy(repo, &mut findings);

    let mut specs = Vec::new();
    let mut tasks = Vec::new();
    let mut tests = Vec::new();
    for file in &repo_files {
        if !(is_spec(file) || is_task(file) || is_test(file)) {
            continue;
        }
        if let Some(text) = read(repo, file, &mut findings) {
            if is_spec(file) {
                specs.push((file.clone(), text));
            } else if is_task(file) {
                tasks.push((file.clone(), text));
            } else {
                tests.push((file.clone(), text));
            }
        }
    }

    let inputs = ContractInputs {
        specs,
        tasks,
        tests,
        repo_files,
        horizons,
        legacy,
    };
    findings.extend(evaluate_docs(&inputs));

    if let Some(task) = &opts.task {
        if let Some(text) = read(repo, &task.to_string_lossy(), &mut findings) {
            let changed = changed(repo, opts, &mut findings);
            findings.extend(evaluate_task_diff(&text, &changed, &[]));
        }
    }

    let mut ok = true;
    let mut log = String::new();
    for finding in &findings {
        log.push_str(&format!(
            "[hkit {}] {} ({})\n",
            finding.rule_id, finding.message, finding.path
        ));
        if !finding.skipped {
            ok = false;
        }
    }
    (ok, log)
}

fn io_error(path: &str, message: impl Into<String>) -> ContractFinding {
    ContractFinding {
        rule_id: "HG-CONTRACT-IO".to_string(),
        path: path.to_string(),
        message: message.into(),
        skipped: false,
    }
}

fn repo_files(repo: &Path, findings: &mut Vec<ContractFinding>) -> BTreeSet<String> {
    let (ok, out) = run_cmd_in(repo, "git", &["ls-files"]);
    if !ok {
        findings.push(io_error("<git>", "git ls-files failed"));
    }
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn read(repo: &Path, path: &str, findings: &mut Vec<ContractFinding>) -> Option<String> {
    match fs::read_to_string(repo.join(path)) {
        Ok(text) => Some(text),
        Err(err) => {
            findings.push(io_error(path, format!("unreadable file: {err}")));
            None
        }
    }
}

fn horizons(repo: &Path, findings: &mut Vec<ContractFinding>) -> BTreeSet<String> {
    let Some(text) = read(repo, "VISION_AND_MVP.md", findings) else {
        return BTreeSet::new();
    };
    text.lines()
        .filter_map(|line| {
            line.trim_start()
                .strip_prefix("| **")
                .and_then(|rest| rest.find("**").map(|end| rest[..end].to_string()))
        })
        .collect()
}

fn legacy(repo: &Path, findings: &mut Vec<ContractFinding>) -> Vec<String> {
    match load_harness_config(repo) {
        Ok(Some(cfg)) => cfg.contract.legacy,
        Ok(None) => Vec::new(),
        Err(err) => {
            findings.push(io_error(
                "harness.yaml",
                format!("invalid harness config: {err}"),
            ));
            Vec::new()
        }
    }
}

fn md_below(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.ends_with(".md") && !rest.contains('/'))
}

fn is_spec(path: &str) -> bool {
    md_below(path, "docs/specs/") || md_below(path, "specs/")
}

fn is_task(path: &str) -> bool {
    path.strip_prefix("docs/tasks/")
        .is_some_and(|rest| rest.ends_with(".md") && rest.contains('/'))
}

fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.starts_with("tests/")
        || path.contains("/tests/")
        || name.starts_with("test_")
        || name.ends_with("_tests.rs")
        || name.ends_with(".test.ts")
}

fn changed(repo: &Path, opts: &LayerInputs, findings: &mut Vec<ContractFinding>) -> Vec<String> {
    let base = opts.contract_base.as_deref().unwrap_or("main");
    let range = format!("{base}...HEAD");
    let mut paths = BTreeSet::new();
    for rev in [range.as_str(), "HEAD"] {
        let (ok, out) = run_cmd_in(repo, "git", &["diff", "--name-only", rev]);
        if !ok {
            findings.push(io_error("<git>", "git diff --name-only failed"));
            continue;
        }
        paths.extend(
            out.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string),
        );
    }
    paths.into_iter().collect()
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;

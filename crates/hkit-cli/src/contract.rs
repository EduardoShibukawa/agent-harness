//! Thin I/O shell for the Sans-IO contract gates.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{config::load_harness_config, layers::LayerInputs, run_cmd_in};
use hkit_core::contract::{
    classify_red, evaluate_docs, evaluate_task_diff, parse_frontmatter, red_subject_task,
    ContractFinding, ContractInputs,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use yaml_serde::Value;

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
            let frozen_changed = red_proof(repo, opts, &text, &mut findings);
            findings.extend(evaluate_task_diff(&text, &changed, &frozen_changed));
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

fn red_finding(message: impl Into<String>) -> ContractFinding {
    ContractFinding {
        rule_id: "HG-RED-UNPROVEN".to_string(),
        path: "<red>".to_string(),
        message: message.into(),
        skipped: false,
    }
}

fn yaml_strings(value: &Value, key: &str) -> Vec<String> {
    match value.get(key) {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn yaml_string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn git_log(repo: &Path, base: &str, findings: &mut Vec<ContractFinding>) -> Vec<(String, String)> {
    let range = format!("{base}..HEAD");
    let (ok, out) = run_cmd_in(repo, "git", &["log", "--format=%H%x09%s", &range]);
    if !ok {
        findings.push(io_error("<git>", "git log failed"));
    }
    out.lines()
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.into(), b.into())))
        .collect()
}

fn git_files(repo: &Path, sha: &str, findings: &mut Vec<ContractFinding>) -> Vec<String> {
    let (ok, out) = run_cmd_in(repo, "git", &["show", "--name-only", "--format=", sha]);
    if !ok {
        findings.push(io_error("<git>", "git show failed"));
    }
    out.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect()
}

/// Run `done_when` on the RED commit in a detached worktree sharing the build cache.
/// Returns an empty string on success, else the finding message.
fn run_red(repo: &Path, red_sha: &str, frozen: &[String], done_when: &str) -> String {
    let packs = match crate::verify::load_active_packs(repo) {
        Ok(packs) => packs,
        Err(invalid) => return format!("invalid language packs: {}", invalid.join(", ")),
    };
    let ext = frozen
        .first()
        .and_then(|p| Path::new(p).extension().and_then(|e| e.to_str()))
        .unwrap_or("");
    let language = match ext {
        "rs" => "rust",
        "py" => "python",
        "ts" | "tsx" => "typescript",
        _ => "",
    };
    let markers = packs
        .iter()
        .find(|p| p.language == language)
        .map(|p| p.red_assertion_markers.clone())
        .unwrap_or_default();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let prefix = &red_sha[..red_sha.len().min(8)];
    let tmp = std::env::temp_dir().join(format!("hkit-red-{prefix}-{nonce}"));
    let tmp_name = tmp.to_string_lossy();
    let add = ["worktree", "add", "--detach", tmp_name.as_ref(), red_sha];
    let (added, out) = run_cmd_in(repo, "git", &add);
    if !added {
        let _ = fs::remove_dir_all(&tmp);
        return format!("git worktree add failed: {out}");
    }
    let result = Command::new("sh")
        .arg("-c")
        .arg(done_when)
        .current_dir(&tmp)
        .env("CARGO_TARGET_DIR", repo.join("target"))
        .output();
    let (exit_code, output) = match result {
        Ok(out) => {
            let text = [&out.stdout, &out.stderr]
                .iter()
                .map(|b| String::from_utf8_lossy(b))
                .collect::<String>();
            (out.status.code().unwrap_or(-1), text)
        }
        Err(err) => (-1, format!("failed to spawn sh: {err}")),
    };
    let _ = run_cmd_in(repo, "git", &["worktree", "remove", "--force", &tmp_name]);
    match classify_red(exit_code, &output, &markers) {
        Ok(()) => String::new(),
        Err(f) => f.message,
    }
}

/// Prove the task's RED commit and report frozen tests changed in its window.
fn red_proof(
    repo: &Path,
    opts: &LayerInputs,
    task_text: &str,
    findings: &mut Vec<ContractFinding>,
) -> Vec<String> {
    let Some(front) = parse_frontmatter(task_text) else {
        return Vec::new();
    };
    let (Some(task), Some(done_when)) = (
        yaml_string(&front, "task"),
        yaml_string(&front, "done_when"),
    ) else {
        return Vec::new();
    };
    let frozen = yaml_strings(&front, "tests_frozen");
    if frozen.is_empty() {
        return Vec::new();
    }
    let base = opts.contract_base.as_deref().unwrap_or("main");
    let log = git_log(repo, base, findings);
    let subject = format!("test({task}): RED");
    let Some((red_sha, _)) = log.iter().find(|(_, s)| s == &subject) else {
        findings.push(red_finding("no RED commit"));
        return Vec::new();
    };
    let red_files = git_files(repo, red_sha, findings);
    if red_files.is_empty() || red_files.iter().any(|p| !frozen.contains(p)) {
        findings.push(red_finding(
            "RED commit touches a path outside tests_frozen",
        ));
        return Vec::new();
    }
    let hash = blake3::hash(done_when.as_bytes()).to_hex();
    let key = format!("{red_sha}:{hash}");
    let cache_path = repo.join(".storage/red_proofs.json");
    let mut cache: BTreeMap<String, String> = fs::read_to_string(&cache_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let message = if let Some(cached) = cache.get(&key) {
        cached.clone()
    } else {
        let fresh = run_red(repo, red_sha, &frozen, &done_when);
        cache.insert(key, fresh.clone());
        let _ = fs::create_dir_all(cache_path.parent().unwrap_or(Path::new(".")));
        if let Ok(json) = serde_json::to_string_pretty(&cache) {
            let tmp = cache_path.with_extension("json.tmp");
            let _ = fs::write(&tmp, json).and_then(|()| fs::rename(&tmp, &cache_path));
        }
        fresh
    };
    if !message.is_empty() {
        findings.push(red_finding(message));
    }
    let Some(index) = log.iter().position(|(sha, _)| sha == red_sha) else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    for (sha, next_subject) in log.iter().take(index).rev() {
        if next_subject.starts_with("scaffold(")
            || red_subject_task(next_subject).is_some_and(|other| other != task)
        {
            break;
        }
        for path in git_files(repo, sha, findings) {
            if frozen.contains(&path) && !changed.contains(&path) {
                changed.push(path);
            }
        }
    }
    changed
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .next()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
}

fn file_subject(repo: &Path, path: &str) -> Option<String> {
    fs::read_to_string(repo.join(path))
        .ok()
        .and_then(|s| first_line(&s))
}

fn joined_value(first: &str, rest: &[String]) -> String {
    std::iter::once(first.to_string())
        .chain(rest.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse an allow-listed commit invocation; every token must be consumed.
fn commit_subject(repo: &Path, args: &[String]) -> Option<String> {
    let mut subject = None;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if matches!(arg.as_str(), "-q" | "--quiet") {
            i += 1;
        } else if arg == "-m" || arg == "--message" {
            subject = args.get(i + 1).and_then(|s| first_line(s));
            i += 2;
        } else if arg == "-F" || arg == "--file" {
            subject = file_subject(repo, args.get(i + 1)?);
            i += 2;
        } else if let Some(msg) = arg.strip_prefix("--message=") {
            subject = first_line(msg);
            i += 1;
        } else if let Some(path) = arg.strip_prefix("--file=") {
            subject = file_subject(repo, path);
            i += 1;
        } else if let Some(msg) = arg.strip_prefix("-m").filter(|m| !m.is_empty()) {
            subject = first_line(&joined_value(msg, &args[i + 1..]));
            i = args.len();
        } else {
            let path = arg.strip_prefix("-F").filter(|p| !p.is_empty())?;
            subject = file_subject(repo, &joined_value(path, &args[i + 1..]));
            i = args.len();
        }
    }
    subject.filter(|s| !s.is_empty())
}

fn task_text_for(repo: &Path, task: &str) -> Option<String> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(repo.join("docs/tasks"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .find_map(|dir| fs::read_to_string(dir.join(format!("{task}.md"))).ok())
}

/// Narrow receipt-gate exception: a RED commit may stage only frozen test paths.
pub(crate) fn red_commit_gate(repo: &Path, cmd: &str) -> bool {
    if ["|", ";", "&&", "||", "&", "$(", "`"]
        .iter()
        .any(|op| cmd.contains(op))
    {
        return false;
    }
    let tokens = hkit_core::shell_policy::tokenize_shell(cmd);
    if tokens.len() < 2 || tokens[0] != "git" || tokens[1] != "commit" {
        return false;
    }
    let Some(subject) = commit_subject(repo, &tokens[2..]) else {
        return false;
    };
    let (ok, staged_out) = run_cmd_in(repo, "git", &["diff", "--cached", "--name-only"]);
    if !ok {
        return false;
    }
    let staged: Vec<String> = staged_out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect();
    hkit_core::contract::red_commit_allowed(&subject, &staged, |task| task_text_for(repo, task))
}

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;

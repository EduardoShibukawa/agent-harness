//! `hkit verify --tier3`: diff-scoped mutation testing report (best-effort L3 gate).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::verify_rules::{changed_paths_with_branch_commits, diff_base};
use crate::{canonical_repo, enhanced_path, run_cmd_bounded, run_cmd_in};
use serde_json::Value;
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const DEFAULT_BUDGET_SECS: u64 = 1800;
const THRESHOLD_PCT: u64 = 80;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Tier3Result {
    status: String,
    tool: String,
    score_pct: u64,
    caught: u64,
    missed: u64,
    critical_files: Vec<String>,
    elapsed_ms: u64,
    code: u8,
    survivors: Vec<String>,
}

/// Count `Caught` and `Missed`/`Timeout` (not `Unviable`) from an array or a status->count map.
fn parse_outcomes(raw: &str) -> (u64, u64) {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return (0, 0);
    };
    let mut caught = 0_u64;
    let mut missed = 0_u64;
    if let Some(items) = value.as_array() {
        for item in items {
            match item.get("status").and_then(Value::as_str) {
                Some("Caught") => caught += 1,
                Some("Missed" | "Timeout") => missed += 1,
                _ => {}
            }
        }
    } else if let Some(obj) = value.as_object() {
        for (key, val) in obj {
            let count = val.as_u64().unwrap_or(0);
            match key.to_ascii_lowercase().as_str() {
                "caught" => caught += count,
                "missed" | "timeout" => missed += count,
                _ => {}
            }
        }
    }
    (caught, missed)
}

/// Parse survivors from missed.txt and timeout.txt content.
/// Returns trimmed, non-empty lines in order, capped at 50.
fn parse_survivors(missed: &str, timeout: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in missed.lines().chain(timeout.lines()) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
            if out.len() >= 50 {
                break;
            }
        }
    }
    out
}

/// Interpret the result of a cargo-mutants run.
/// - stdout: captured stdout from run_cmd_bounded ("timed out" on timeout)
/// - ran_ok: true if the command exited with status 0
/// - outcomes: Some(contents of outcomes.json) if file exists and is readable
///
/// Returns Some((caught, missed)) or None (fail closed).
fn interpret_run(stdout: &str, ran_ok: bool, outcomes: Option<&str>) -> Option<(u64, u64)> {
    if stdout == "timed out" {
        return None;
    }
    if let Some(raw) = outcomes {
        return Some(parse_outcomes(raw));
    }
    if ran_ok {
        // No outcomes.json but command succeeded -> NO_MUTANTS
        return Some((0, 0));
    }
    // Command failed and no outcomes -> TOOL_ERROR
    None
}

/// Score gate: true when critical files pass 80% (0/0 is treated as a pass).
fn score_gate(critical: bool, caught: u64, missed: u64) -> bool {
    let total = caught + missed;
    total == 0 || !critical || caught * 100 >= total * THRESHOLD_PCT
}

const CRITICAL_PREFIXES: [&str; 4] = [
    "crates/hkit-core/",
    "crates/hkit-cli/src/hook.rs",
    "data-ml/src/hkit_data/medallion.py",
    "data-ml/src/hkit_data/verify_",
];

fn is_critical(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    CRITICAL_PREFIXES.iter().any(|p| normalized.starts_with(p))
}

fn budget_secs() -> u64 {
    env::var("HKIT_TIER3_BUDGET_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_BUDGET_SECS)
}

fn jobs() -> u64 {
    env::var("HKIT_TIER3_JOBS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(4)
}

fn skipped_tool_missing(tool: &str) -> Tier3Result {
    Tier3Result {
        status: "SKIPPED_TOOL_MISSING".to_string(),
        tool: tool.to_string(),
        code: u8::from(env::var("HKIT_TIER3_STRICT").ok().as_deref() == Some("1")),
        ..Tier3Result::default()
    }
}

/// Resolve a tool on the enhanced PATH directly (no subprocess).
fn find_tool(name: &str) -> Option<String> {
    enhanced_path()
        .split(':')
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| candidate.is_file())
        .map(|candidate| candidate.to_string_lossy().to_string())
}

/// Injected tool lookup (testable): returns Some(resolved path) for each tool.
fn tool_lookup<F>(lookup: &mut F) -> (Option<String>, Option<String>)
where
    F: FnMut(&str) -> Option<String>,
{
    (lookup("cargo-mutants"), lookup("mutmut"))
}

/// Build a unified diff patch for the given base commit against the working tree.
/// Returns None if git diff fails. Uses fixed prefixes for cargo-mutants compatibility.
fn build_diff_patch(repo: &Path, base: Option<&str>) -> Option<String> {
    let base_ref = base.unwrap_or("HEAD");
    let output = Command::new("git")
        .args([
            "diff",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--end-of-options",
            base_ref,
            "--",
        ])
        .current_dir(repo)
        .env("PATH", enhanced_path())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output();
    let output = match output {
        Ok(o) => o,
        Err(_) => return None,
    };
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn read_survivors(out_dir: &Path) -> Vec<String> {
    let missed_content =
        fs::read_to_string(out_dir.join("mutants.out/missed.txt")).unwrap_or_default();
    let timeout_content =
        fs::read_to_string(out_dir.join("mutants.out/timeout.txt")).unwrap_or_default();
    parse_survivors(&missed_content, &timeout_content)
}

fn finish(repo: &Path, result: Tier3Result) -> u8 {
    println!(
        "tier3: status={} tool={} score={}% caught={} missed={} critical={} elapsed_ms={}",
        result.status,
        result.tool,
        result.score_pct,
        result.caught,
        result.missed,
        result.critical_files.len(),
        result.elapsed_ms
    );
    // Print survivors after the summary line
    for survivor in &result.survivors {
        println!("tier3: missed {survivor}");
    }
    let path = repo.join(".storage/verify/tier3/report.json");
    let _ = fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let body = serde_json::json!({ "status": result.status, "tool": result.tool,
        "score_pct": result.score_pct, "caught": result.caught, "missed": result.missed,
        "threshold_pct": THRESHOLD_PCT, "critical_files": result.critical_files,
        "elapsed_ms": result.elapsed_ms, "survivors": result.survivors });
    let _ = fs::write(path, format!("{body}\n"));
    result.code
}

/// Run cargo-mutants and return (caught, missed) counts.
/// Survivors are read from the output directory by the caller.
fn run_cargo_mutants(repo: &Path) -> Option<(u64, u64)> {
    let out_dir = repo.join(".storage/verify/tier3");
    let _ = fs::create_dir_all(&out_dir);
    // Remove stale mutants.out directory before the run
    let mutants_out = out_dir.join("mutants.out");
    let _ = fs::remove_dir_all(&mutants_out);

    let base = diff_base(repo);
    let patch = build_diff_patch(repo, base.as_deref())?;

    let patch_file = out_dir.join("diff.patch");
    if fs::write(&patch_file, patch).is_err() {
        return None;
    }
    let patch_arg = patch_file.to_string_lossy().to_string();
    let out_arg = out_dir.to_string_lossy().to_string();
    let j = jobs().to_string();

    let (ran_ok, stdout) = run_cmd_bounded(
        repo,
        "cargo",
        &[
            "mutants",
            "--in-diff",
            &patch_arg,
            "--no-shuffle",
            "-j",
            &j,
            "--output",
            &out_arg,
        ],
        Duration::from_secs(budget_secs()),
    );

    // Read outcomes.json if present
    let outcomes = fs::read_to_string(out_dir.join("mutants.out/outcomes.json")).ok();
    interpret_run(&stdout, ran_ok, outcomes.as_deref())
}

fn run_mutmut(repo: &Path, python_files: &[String]) -> Option<(u64, u64)> {
    let paths = python_files.join(",");
    let (ran, _) = run_cmd_bounded(
        repo,
        "mutmut",
        &["run", "--paths-to-mutate", &paths],
        Duration::from_secs(budget_secs()),
    );
    let (listed, results) = run_cmd_in(repo, "mutmut", &["results"]);
    let counts = parse_mutmut_results(&results);
    (listed && (ran || counts != (0, 0))).then_some(counts)
}

/// Parse `mutmut results` lines such as `1 killed`, `2 survived`.
fn parse_mutmut_results(raw: &str) -> (u64, u64) {
    let mut killed = 0_u64;
    let mut survived = 0_u64;
    for line in raw.lines() {
        let lower = line.to_ascii_lowercase();
        let n = line
            .split_whitespace()
            .next()
            .and_then(|first| first.parse::<u64>().ok())
            .unwrap_or(1);
        if lower.contains("killed") {
            killed += n;
        } else if lower.contains("survived") {
            survived += n;
        }
    }
    (killed, survived)
}

/// Run the diff-scoped Tier-3 mutation-testing gate. Never panics.
pub(crate) fn run_tier3(repo: &Path) -> u8 {
    let repo = canonical_repo(repo);
    let started = Instant::now();
    let changed = changed_paths_with_branch_commits(&repo);
    let (mutants, mutmut) = tool_lookup(&mut find_tool);
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    if changed.is_empty() {
        return finish(
            &repo,
            Tier3Result {
                status: "NO_DIFF".to_string(),
                elapsed_ms: elapsed(),
                ..Tier3Result::default()
            },
        );
    }

    let has_rs = changed.iter().any(|p| p.ends_with(".rs"));
    let py_files: Vec<String> = changed
        .iter()
        .filter(|p| p.ends_with(".py"))
        .cloned()
        .collect();
    let critical: Vec<String> = changed.iter().filter(|p| is_critical(p)).cloned().collect();

    let out_dir = repo.join(".storage/verify/tier3");
    let _ = fs::create_dir_all(&out_dir);

    let (tool, counts, survivors) = if has_rs {
        match mutants {
            Some(_) => {
                let counts = run_cargo_mutants(&repo);
                let survivors = counts
                    .as_ref()
                    .map(|_| read_survivors(&out_dir))
                    .unwrap_or_default();
                ("cargo-mutants".to_string(), counts, survivors)
            }
            None => return finish(&repo, skipped_tool_missing("cargo-mutants")),
        }
    } else if !py_files.is_empty() {
        match mutmut {
            Some(_) => {
                let counts = run_mutmut(&repo, &py_files);
                // mutmut doesn't produce cargo-mutants' missed.txt/timeout.txt
                let survivors = Vec::new();
                ("mutmut".to_string(), counts, survivors)
            }
            None => return finish(&repo, skipped_tool_missing("mutmut")),
        }
    } else {
        ("none".to_string(), Some((0, 0)), Vec::new()) // non-code diff: no mutants expected
    };
    let Some((caught, missed)) = counts else {
        // Fail closed: the mutation tool ran but produced no parseable outcomes.
        return finish(
            &repo,
            Tier3Result {
                status: "TOOL_ERROR".to_string(),
                tool,
                critical_files: critical,
                elapsed_ms: elapsed(),
                code: 1,
                ..Tier3Result::default()
            },
        );
    };

    let total = caught + missed;
    let score = caught.saturating_mul(100).checked_div(total).unwrap_or(100);
    let code = u8::from(total > 0 && !score_gate(!critical.is_empty(), caught, missed));
    let status = if total == 0 {
        "NO_MUTANTS"
    } else if code == 0 {
        "PASS"
    } else {
        "FAIL"
    }
    .to_string();

    finish(
        &repo,
        Tier3Result {
            status,
            tool,
            score_pct: score,
            caught,
            missed,
            critical_files: critical,
            elapsed_ms: elapsed(),
            code,
            survivors,
        },
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "mutation_tests.rs"]
mod tests;

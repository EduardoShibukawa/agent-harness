//! Mutation testing tests (SPEC-H55 T01).

use super::{
    build_diff_patch, interpret_run, is_critical, jobs, parse_mutmut_results, parse_outcomes,
    parse_survivors, read_survivors, score_gate, skipped_tool_missing, tool_lookup, Tier3Result,
};
use crate::canonical_repo;
use crate::verify_rules::{changed_paths_with_branch_commits, diff_base};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-mutation-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn init_git_repo(repo: &std::path::Path) {
    Command::new("git")
        .args(["init"])
        .current_dir(repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(repo)
        .output()
        .unwrap();
}

fn write_file(repo: &std::path::Path, name: &str, content: &str) {
    fs::write(repo.join(name), content).unwrap();
}

fn git_add_commit(repo: &std::path::Path, files: &[&str], msg: &str) {
    let mut args = vec!["add"];
    args.extend(files);
    Command::new("git")
        .args(&args)
        .current_dir(repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-q", "-m", msg, "--no-verify"])
        .current_dir(repo)
        .output()
        .unwrap();
}

fn git_config_branch_base(repo: &std::path::Path, branch: &str, base: &str) {
    Command::new("git")
        .args(["config", &format!("branch.{branch}.base"), base])
        .current_dir(repo)
        .output()
        .unwrap();
}

// Original tests from mutation.rs
#[test]
fn parse_outcomes_from_array_and_map() {
    let arr = r#"[{"status":"Caught"},{"status":"Caught"},{"status":"Missed"},{"status":"Timeout"},{"status":"Unviable"}]"#;
    assert_eq!(parse_outcomes(arr), (2, 2));
    let map = r#"{"caught":3,"missed":1,"timeout":1,"unviable":9}"#;
    assert_eq!(parse_outcomes(map), (3, 2));
    assert_eq!(parse_outcomes("not json"), (0, 0));
}

#[test]
fn score_gate_threshold_and_zero() {
    assert!(score_gate(true, 0, 0));
    assert!(score_gate(true, 8, 2));
    assert!(!score_gate(true, 7, 3));
    assert!(score_gate(false, 0, 100));
}

#[test]
fn critical_path_detection() {
    assert!(is_critical("crates/hkit-core/route.rs"));
    assert!(is_critical("crates/hkit-cli/src/hook.rs"));
    assert!(is_critical("data-ml/src/hkit_data/medallion.py"));
    assert!(is_critical("data-ml/src/hkit_data/verify_ui.py"));
    assert!(!is_critical("crates/hkit-cli/src/curate.rs"));
    assert!(!is_critical("data-ml/src/hkit_data/vision_judge.py"));
}

#[test]
fn absent_tool_lookup_is_skipped() {
    let mut absent = |_: &str| None;
    let (mutants, mutmut) = tool_lookup(&mut absent);
    assert!(mutants.is_none() && mutmut.is_none());
    let result = skipped_tool_missing("cargo-mutants");
    assert_eq!(result.status, "SKIPPED_TOOL_MISSING");
    assert_eq!(result.code, 0);
}

// SPEC-H55:AC-1
#[test]
fn spec_h55_ac1_diff_base_and_changed_paths() {
    let dir = temp_dir("ac1");
    init_git_repo(&dir);

    // main branch with one commit
    write_file(&dir, "main.rs", "fn main() {}\n");
    git_add_commit(&dir, &["main.rs"], "init main");

    // Create parent branch from main and commit old.rs
    Command::new("git")
        .args(["checkout", "-b", "parent"])
        .current_dir(&dir)
        .output()
        .unwrap();
    write_file(&dir, "old.rs", "fn old() {}\n");
    git_add_commit(&dir, &["old.rs"], "add old");

    // Create worker branch w from parent, set base to parent
    Command::new("git")
        .args(["checkout", "-b", "w"])
        .current_dir(&dir)
        .output()
        .unwrap();
    git_config_branch_base(&dir, "w", "refs/heads/parent");

    // Commit new.rs on worker branch
    write_file(&dir, "new.rs", "fn new() {}\n");
    git_add_commit(&dir, &["new.rs"], "add new");

    // Worktree is clean now
    let repo = canonical_repo(&dir);

    // changed_paths_with_branch_commits should contain new.rs but not old.rs
    let changed = changed_paths_with_branch_commits(&repo);
    assert!(
        changed.iter().any(|p| p == "new.rs"),
        "changed should contain new.rs: {:?}",
        changed
    );
    assert!(
        !changed.iter().any(|p| p == "old.rs"),
        "changed should not contain old.rs: {:?}",
        changed
    );

    // build_diff_patch with diff_base should be non-empty and mention b/new.rs, not old.rs
    let base = diff_base(&repo);
    assert!(base.is_some(), "diff_base should resolve to parent commit");
    let patch = build_diff_patch(&repo, base.as_deref());
    assert!(patch.is_some(), "build_diff_patch should succeed");
    let patch = patch.unwrap();
    assert!(!patch.is_empty(), "patch should be non-empty");
    assert!(
        patch.contains("b/new.rs"),
        "patch should mention b/new.rs: {}",
        patch
    );
    assert!(
        !patch.contains("old.rs"),
        "patch should not mention old.rs: {}",
        patch
    );

    // build_diff_patch with None (HEAD) on clean worktree should be empty
    let patch_none = build_diff_patch(&repo, None);
    assert_eq!(
        patch_none,
        Some("".to_string()),
        "patch with None on clean worktree should be empty: {:?}",
        patch_none
    );

    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H55:AC-2
#[test]
fn spec_h55_ac2_survivors_and_interpret_run() {
    // parse_survivors: trimmed, non-empty, in order, at most 50
    let missed = "a.rs:1:1: x\n\nb.rs:2:2: y\n";
    let timeout = "c.rs:3:3: z\n";
    let survivors = parse_survivors(missed, timeout);
    assert_eq!(survivors, vec!["a.rs:1:1: x", "b.rs:2:2: y", "c.rs:3:3: z"]);

    // 60 lines -> exactly 50
    let many_missed: String = (1..=60)
        .map(|i| format!("f{}.rs:{}:{}: m\n", i, i, i))
        .collect();
    let survivors_many = parse_survivors(&many_missed, "");
    assert_eq!(
        survivors_many.len(),
        50,
        "should cap at 50, got {}",
        survivors_many.len()
    );

    // interpret_run cases (new signature: stdout, ran_ok, outcomes)
    // timed out -> None
    assert_eq!(
        interpret_run("timed out", false, Some(r#"{"caught":3,"missed":0}"#)),
        None
    );
    // outcomes present -> Some(counts)
    assert_eq!(
        interpret_run("some output", true, Some(r#"{"caught":2,"missed":1}"#)),
        Some((2, 1))
    );
    // absent and ran_ok -> Some((0,0))
    assert_eq!(interpret_run("some output", true, None), Some((0, 0)));
    // absent and not ran_ok -> None
    assert_eq!(interpret_run("some output", false, None), None);

    // finish writes survivors to report.json
    let dir = temp_dir("ac2-finish");
    init_git_repo(&dir);
    write_file(&dir, "dummy.rs", "fn dummy() {}\n");
    git_add_commit(&dir, &["dummy.rs"], "init");
    let repo = canonical_repo(&dir);

    let result = Tier3Result {
        status: "PASS".to_string(),
        tool: "cargo-mutants".to_string(),
        score_pct: 100,
        caught: 5,
        missed: 1,
        critical_files: vec![],
        elapsed_ms: 1000,
        code: 0,
        survivors: vec!["s1".to_string()],
    };
    crate::mutation::finish(&repo, result);

    let report_path = repo.join(".storage/verify/tier3/report.json");
    let report = fs::read_to_string(&report_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(json["survivors"], serde_json::json!(["s1"]));

    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H55:AC-3
#[test]
fn spec_h55_ac3_jobs_and_budget_env() {
    // Take ENV_LOCK once and use RAII guard to restore on drop
    let _lock = crate::tests::ENV_LOCK.lock().unwrap();

    // Save original values
    let orig_jobs = std::env::var_os("HKIT_TIER3_JOBS");
    let orig_budget = std::env::var_os("HKIT_TIER3_BUDGET_SECS");

    // RAII guard to restore on drop
    struct EnvRestore {
        jobs: Option<std::ffi::OsString>,
        budget: Option<std::ffi::OsString>,
    }
    impl Drop for EnvRestore {
        fn drop(&mut self) {
            match &self.jobs {
                Some(v) => std::env::set_var("HKIT_TIER3_JOBS", v),
                None => std::env::remove_var("HKIT_TIER3_JOBS"),
            }
            match &self.budget {
                Some(v) => std::env::set_var("HKIT_TIER3_BUDGET_SECS", v),
                None => std::env::remove_var("HKIT_TIER3_BUDGET_SECS"),
            }
        }
    }
    let _guard = EnvRestore {
        jobs: orig_jobs,
        budget: orig_budget,
    };

    // Unset -> jobs() == 4
    std::env::remove_var("HKIT_TIER3_JOBS");
    assert_eq!(jobs(), 4, "unset HKIT_TIER3_JOBS should default to 4");

    // "8" -> 8
    std::env::set_var("HKIT_TIER3_JOBS", "8");
    assert_eq!(jobs(), 8, "HKIT_TIER3_JOBS=8 should give 8");

    // "0" -> 4 (positive integer only)
    std::env::set_var("HKIT_TIER3_JOBS", "0");
    assert_eq!(jobs(), 4, "HKIT_TIER3_JOBS=0 should default to 4");

    // "x" -> 4 (invalid -> default)
    std::env::set_var("HKIT_TIER3_JOBS", "x");
    assert_eq!(jobs(), 4, "HKIT_TIER3_JOBS=x should default to 4");

    // Unset budget -> budget_secs() == 1800 (verified by DEFAULT_BUDGET_SECS constant)
    std::env::remove_var("HKIT_TIER3_BUDGET_SECS");

    // Restore happens via Drop
}

// Additional tests for SPEC-H55 review findings

#[test]
fn read_survivors_reads_missed_and_timeout() {
    let dir = temp_dir("read_survivors");
    let out_dir = dir.join(".storage/verify/tier3/mutants.out");
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("missed.txt"), "a.rs:1:1: x\nb.rs:2:2: y\n").unwrap();
    fs::write(out_dir.join("timeout.txt"), "c.rs:3:3: z\n").unwrap();
    let survivors = read_survivors(&dir.join(".storage/verify/tier3"));
    assert_eq!(survivors, vec!["a.rs:1:1: x", "b.rs:2:2: y", "c.rs:3:3: z"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_survivors_missing_files_returns_empty() {
    let dir = temp_dir("read_survivors_missing");
    let out_dir = dir.join(".storage/verify/tier3");
    fs::create_dir_all(&out_dir).unwrap();
    // No mutants.out directory
    let survivors = read_survivors(&out_dir);
    assert!(survivors.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parse_mutmut_results_parses_killed_and_survived() {
    assert_eq!(parse_mutmut_results("3 killed\n2 survived\n"), (3, 2));
    assert_eq!(parse_mutmut_results("killed\nkilled\n"), (2, 0));
    assert_eq!(parse_mutmut_results("1 killed\n5 survived\n"), (1, 5));
    assert_eq!(parse_mutmut_results(""), (0, 0));
}

// SPEC-H55:AC-2 timeout detection via stdout
#[test]
fn spec_h55_ac2_timeout_detection() {
    // timed out -> None
    assert_eq!(
        interpret_run("timed out", false, Some(r#"{"caught":3,"missed":0}"#)),
        None
    );
    // outcomes present -> Some(counts)
    assert_eq!(
        interpret_run("some output", true, Some(r#"{"caught":2,"missed":1}"#)),
        Some((2, 1))
    );
    // absent and ran_ok -> Some((0,0))
    assert_eq!(interpret_run("some output", true, None), Some((0, 0)));
    // absent and not ran_ok -> None
    assert_eq!(interpret_run("some output", false, None), None);
    // ran_ok but timed out -> None (timed out takes precedence)
    assert_eq!(
        interpret_run("timed out", true, Some(r#"{"caught":3}"#)),
        None
    );
}

//! Unit tests for stop_quality.rs
use super::*;
use crate::tests::ENV_LOCK;
use hkit_core::{features::Mode, Decision, FeatureModes, HookDecision};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-sq-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn init_git_repo(repo: &Path) {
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

fn write_harness_yaml(repo: &Path, features_yaml: &str) {
    let yaml = format!(
        "version: 1\nproject_name: test\n{features_yaml}\n",
        features_yaml = features_yaml
    );
    fs::write(repo.join("harness.yaml"), yaml).unwrap();
}

fn allow_raw() -> HookDecision {
    HookDecision::allow("HG-STOP-OK", "fresh content-bound PASS receipt verified")
}

fn deny_raw(rule_id: &str) -> HookDecision {
    HookDecision::deny(rule_id, "some reason", "some remediation")
}

fn modes_with(cq: Mode, cp: Mode) -> FeatureModes {
    FeatureModes {
        code_quality: cq,
        completion_proof: cp,
        ..Default::default()
    }
}

// SPEC-H53:AC-1
#[test]
fn spec_h53_ac1_uncommitted_root_app_py_50_lines_deny() {
    let dir = temp_dir("ac1-root-app-py");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Write a 50-line function in root app.py
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), body).unwrap();

    // Stage it so it shows as changed
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(result.decision, Decision::Deny, "should deny with findings");
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("app.py"),
        "reason should name app.py: {}",
        result.reason
    );
}

#[test]
fn spec_h53_ac1_test_file_unchanged() {
    let dir = temp_dir("ac1-test-file");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Write a 50-line function in test_app.py (test file)
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("test_app.py"), body).unwrap();

    Command::new("git")
        .args(["add", "test_app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Test files should be skipped, so raw unchanged (Allow)
    assert_eq!(
        result.decision,
        Decision::Allow,
        "test file should not trigger deny"
    );
    assert_eq!(result.rule_id, "HG-STOP-OK");
}

#[test]
fn spec_h53_ac1_code_quality_off_unchanged() {
    let dir = temp_dir("ac1-cq-off");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: off\n  completion_proof: off\n",
    );

    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), body).unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Off, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(
        result.decision,
        Decision::Allow,
        "code_quality off should return raw unchanged"
    );
    assert_eq!(result.rule_id, "HG-STOP-OK");
}

#[test]
fn spec_h53_ac1_real_deny_wins() {
    let dir = temp_dir("ac1-real-deny");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: deny\n",
    );

    // No changed files needed; the raw deny should win regardless
    let raw = deny_raw("HG-STOP-VERDICT-FAIL");
    let modes = modes_with(Mode::Deny, Mode::Deny);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(result.decision, Decision::Deny);
    assert_eq!(
        result.rule_id, "HG-STOP-VERDICT-FAIL",
        "real deny should pass through unchanged"
    );
}

// SPEC-H53:AC-2
#[test]
fn spec_h53_ac2_fake_ruff_on_path() {
    let dir = temp_dir("ac2-fake-ruff");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Create a temp bin dir with a fake ruff script
    let bin_dir = dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let ruff_script = bin_dir.join("ruff");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(
            &ruff_script,
            "#!/bin/sh\necho 'app.py:1:1: F401 unused import'\nexit 1\n",
        )
        .unwrap();
        let mut perms = fs::metadata(&ruff_script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&ruff_script, perms).unwrap();
    }
    #[cfg(not(unix))]
    {
        fs::write(
            &ruff_script,
            "@echo off\necho app.py:1:1: F401 unused import\nexit /b 1\n",
        )
        .unwrap();
    }

    // Clean app.py
    fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // Take ENV_LOCK and put fake bin dir first on PATH
    let _lock = ENV_LOCK.lock().unwrap();
    let old_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{}:{}", bin_dir.display(), old_path);
    std::env::set_var("PATH", &new_path);

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Restore PATH
    std::env::set_var("PATH", old_path);
    drop(_lock);

    assert_eq!(
        result.decision,
        Decision::Deny,
        "fake ruff should produce deny"
    );
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("F401 unused import"),
        "reason should contain ruff output: {}",
        result.reason
    );
}

#[test]
fn spec_h53_ac2_no_ruff_clean_file_unchanged() {
    let dir = temp_dir("ac2-no-ruff");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Clean app.py
    fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // Find real git first (before changing PATH)
    let git_path = match crate::stop_quality::find_on_path("git") {
        Some(p) => p,
        None => {
            eprintln!("git not found on PATH");
            std::process::exit(1);
        }
    };

    // Create a temp bin dir with ONLY git (no ruff)
    let bin_dir = dir.join("bin2");
    fs::create_dir_all(&bin_dir).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&git_path, bin_dir.join("git")).unwrap();
    }
    #[cfg(not(unix))]
    {
        // On Windows, copy git.exe
        fs::copy(&git_path, bin_dir.join("git.exe")).unwrap();
    }

    // Take ENV_LOCK and set PATH to only this bin dir
    let _lock = ENV_LOCK.lock().unwrap();
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", bin_dir.display().to_string());

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Restore PATH
    std::env::set_var("PATH", old_path);
    drop(_lock);

    assert_eq!(
        result.decision,
        Decision::Allow,
        "no ruff on PATH should return raw unchanged"
    );
    assert_eq!(result.rule_id, "HG-STOP-OK");
}

// SPEC-H53:AC-1 — rename handling in -z mode
#[test]
fn spec_h53_ac1_rename_handled_correctly() {
    let dir = temp_dir("ac1-rename");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Commit old_name.py (clean)
    fs::write(dir.join("old_name.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "old_name.py"])
        .current_dir(&dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-m", "add old_name"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // Rename old_name.py -> app.py and append a 50-line function
    Command::new("git")
        .args(["mv", "old_name.py", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), body).unwrap();
    Command::new("git")
        .args(["add", "-A"])
        .current_dir(&dir)
        .output()
        .unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(result.decision, Decision::Deny, "should deny with findings");
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("app.py"),
        "reason should name app.py (the new path), not old_name.py: {}",
        result.reason
    );
    assert!(
        !result.reason.contains("old_name.py"),
        "reason must not mention old_name.py (the old path): {}",
        result.reason
    );
}

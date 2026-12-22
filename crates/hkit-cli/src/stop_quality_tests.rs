//! Unit tests for stop_quality.rs
use super::*;
use crate::tests::ENV_LOCK;
use hkit_core::{features::Mode, Decision, FeatureModes, HookDecision};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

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
    // Hold the env lock while git runs: a test holding `HermeticGitPath` can
    // point PATH at a temp dir and remove it, and `git` then is not found.
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    // Hold the env lock while git runs: a test holding `HermeticGitPath` can
    // point PATH at a temp dir and remove it, and `git` then is not found.
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    // Hold the env lock while git runs: a test holding `HermeticGitPath` can
    // point PATH at a temp dir and remove it, and `git` then is not found.
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    // Hold the env lock while git runs: a test holding `HermeticGitPath` can
    // point PATH at a temp dir and remove it, and `git` then is not found.
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    // Hold ENV_LOCK from the start: the setup runs git and reads PATH, which
    // `HermeticGitPath` tests swap process-wide.
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    // Put the fake bin dir first on PATH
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
    // Hold ENV_LOCK from the start: the setup runs git and reads PATH, which
    // `HermeticGitPath` tests swap process-wide.
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    // Set PATH to only this bin dir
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

// SPEC-H53:AC-1 — pure parser for porcelain -z output
#[test]
fn spec_h53_ac1_parse_porcelain_z_rename_and_copy() {
    // Input: R app.py\0old_name.py\0C new_copy.py\0orig.py\0?? new.py\0 D gone.py\0
    // In -z mode, renames/copies are TWO entries: status+new\0old\0
    // Deleted (D in either column) are skipped.
    // "??" is untracked -> included.
    let input = "R  app.py\0old_name.py\0C  new_copy.py\0orig.py\0?? new.py\0 D gone.py\0";
    let result = parse_porcelain_z(input);
    // Should get: app.py (from rename), new_copy.py (from copy), new.py (untracked)
    // gone.py is deleted (D in first col) -> skipped
    // old_name.py and orig.py are the old paths from rename/copy -> skipped
    assert_eq!(result, vec!["app.py", "new_copy.py", "new.py"]);
}

#[test]
fn spec_h53_ac1_parse_porcelain_z_rename_second_column() {
    // Rename can also be " R" (R in second column)
    let input = " R app.py\0old_name.py\0";
    let result = parse_porcelain_z(input);
    assert_eq!(result, vec!["app.py"]);
}

#[test]
fn spec_h53_ac1_parse_porcelain_z_cap_20() {
    // More than 20 entries -> exactly 20 returned
    let mut input = String::new();
    for i in 0..25 {
        input.push_str(&format!("?? file{}.py\0", i));
    }
    let result = parse_porcelain_z(&input);
    assert_eq!(result.len(), 20, "cap at 20 entries");
    assert_eq!(result[0], "file0.py");
    assert_eq!(result[19], "file19.py");
}

#[test]
fn spec_h53_ac1_parse_porcelain_z_skips_deleted_and_dotdot() {
    let input = " D deleted.py\0?? kept.py\0?? ../outside.py\0";
    let result = parse_porcelain_z(input);
    // deleted.py has D in first column -> skipped
    // ../outside.py starts with .. -> skipped
    assert_eq!(result, vec!["kept.py"]);
}

#[test]
fn spec_h53_ac1_parse_porcelain_z_empty_and_short_entries() {
    // Empty entries and entries < 3 chars should be skipped
    // " M a" has status " M" (space+M) and path "a" -> valid
    let input = "\0\0 M a\0?? b.py\0";
    let result = parse_porcelain_z(input);
    assert_eq!(result, vec!["a", "b.py"]);
}

// SPEC-H55:AC-4
#[cfg(unix)]
#[test]
fn spec_h55_ac4_non_executable_ruff_ignored() {
    // Hold ENV_LOCK from the start: the setup runs git and reads PATH, which
    // `HermeticGitPath` tests swap process-wide.
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("ac4-non-exec-ruff");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Create a temp bin dir with a NON-EXECUTABLE ruff script (mode 0o644)
    let bin_dir = dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let ruff_script = bin_dir.join("ruff");
    fs::write(
        &ruff_script,
        "#!/bin/sh\necho 'app.py:1:1: F401 unused import'\nexit 1\n",
    )
    .unwrap();
    // Set mode to 0o644 (NOT executable)
    let mut perms = fs::metadata(&ruff_script).unwrap().permissions();
    perms.set_mode(0o644);
    fs::set_permissions(&ruff_script, perms).unwrap();

    // Clean app.py
    fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // Find real git first (before changing PATH)
    let git_path = crate::stop_quality::find_on_path("git").unwrap();

    // Create a temp bin dir with ONLY git symlinked
    let bin_dir2 = dir.join("bin2");
    fs::create_dir_all(&bin_dir2).unwrap();
    std::os::unix::fs::symlink(&git_path, bin_dir2.join("git")).unwrap();

    // Hermetic PATH: only our non-executable ruff bin dir + git bin dir
    let old_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{}:{}", bin_dir.display(), bin_dir2.display());
    std::env::set_var("PATH", &new_path);

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Restore PATH
    std::env::set_var("PATH", old_path);
    drop(_lock);

    // Non-executable ruff should be ignored -> raw unchanged (Allow)
    assert_eq!(
        result.decision,
        Decision::Allow,
        "non-executable ruff should be ignored, returning raw unchanged"
    );
    assert_eq!(result.rule_id, "HG-STOP-OK");
}

#[test]
fn spec_h55_ac4_parse_porcelain_z_short_entries_skipped() {
    // "x\0" (1 byte) and "?? \0" (3 bytes, empty path) should be skipped
    // "?? a.py\0" should be parsed as "a.py"
    let input = "x\0?? \0?? a.py\0";
    let result = parse_porcelain_z(input);
    assert_eq!(
        result,
        vec!["a.py"],
        "should skip short/empty entries and parse a.py"
    );
}

#[cfg(unix)]
#[test]
fn spec_h55_ac4_fake_ruff_real_findings_deny() {
    // Hold ENV_LOCK from the start: the setup runs git and reads PATH, which
    // `HermeticGitPath` tests swap process-wide.
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("ac4-fake-ruff-findings");
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Create a temp bin dir with a fake ruff that prints real findings + summary lines
    let bin_dir = dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let ruff_script = bin_dir.join("ruff");
    fs::write(
        &ruff_script,
        "#!/bin/sh\necho 'app.py:1:1: E999 Syntax error'\necho 'app.py:2:1: RUF100 unfixable noqa'\necho 'Found 2 errors.'\necho '[*] 1 fixable with the --fix option.'\nexit 1\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&ruff_script).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&ruff_script, perms).unwrap();

    // app.py with some content (doesn't matter, fake ruff ignores it)
    fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // Find real git first
    let git_path = crate::stop_quality::find_on_path("git").unwrap();

    // Create a temp bin dir with ONLY git symlinked
    let bin_dir2 = dir.join("bin2");
    fs::create_dir_all(&bin_dir2).unwrap();
    std::os::unix::fs::symlink(&git_path, bin_dir2.join("git")).unwrap();

    // Hermetic PATH: fake ruff bin dir + git bin dir
    let old_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{}:{}", bin_dir.display(), bin_dir2.display());
    std::env::set_var("PATH", &new_path);

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Restore PATH
    std::env::set_var("PATH", old_path);
    drop(_lock);

    // Should deny with specific reason
    assert_eq!(
        result.decision,
        Decision::Deny,
        "fake ruff with real findings should deny"
    );
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    let reason = &result.reason;
    assert!(
        reason.starts_with("2 code-quality findings"),
        "reason should start with '2 code-quality findings': {}",
        reason
    );
    assert!(
        reason.contains("E999 Syntax error"),
        "reason should contain 'E999 Syntax error': {}",
        reason
    );
    assert!(
        reason.contains("RUF100 unfixable noqa"),
        "reason should contain 'RUF100 unfixable noqa': {}",
        reason
    );
    assert!(
        !reason.contains("Found 2 errors"),
        "reason should NOT contain summary line 'Found 2 errors': {}",
        reason
    );
}

// ===== SPEC-H56:AC-3 — stop uses HEAD blob for regression checks =====

/// RAII guard for hermetic PATH with only a symlinked git.
/// Models `EnvOff` from `stop_quality_cap_tests.rs` but only manages PATH.
struct HermeticGitPath {
    _guard: std::sync::MutexGuard<'static, ()>,
    saved_path: std::ffi::OsString,
    _temp_bin: PathBuf, // kept alive so the symlink stays valid
}

impl HermeticGitPath {
    fn new() -> Self {
        let guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let saved_path = std::env::var_os("PATH").unwrap_or_default();

        // Create a temp bin dir with only a symlink to the real git
        let temp_bin = std::env::temp_dir().join(format!(
            "hkit-hermetic-git-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&temp_bin);
        fs::create_dir_all(&temp_bin).unwrap();

        let git_path = crate::stop_quality::find_on_path("git").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&git_path, temp_bin.join("git")).unwrap();
        #[cfg(not(unix))]
        fs::copy(&git_path, temp_bin.join("git.exe")).unwrap();

        std::env::set_var("PATH", temp_bin.display().to_string());

        HermeticGitPath {
            _guard: guard,
            saved_path,
            _temp_bin: temp_bin,
        }
    }
}

impl Drop for HermeticGitPath {
    fn drop(&mut self) {
        std::env::set_var("PATH", &self.saved_path);
        let _ = fs::remove_dir_all(&self._temp_bin);
    }
}

/// Temp git repo with a committed 50-line function in app.py; hold `HermeticGitPath` first.
fn repo_with_committed_50_line_function(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    init_git_repo(&dir);
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );

    // Write a 50-line function (analyzer count) and commit it
    // Using 0..49 (49 iterations) to match what the rewrite produces
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), &body).unwrap();

    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-q", "-m", "init", "--no-verify"])
        .current_dir(&dir)
        .output()
        .unwrap();

    dir
}

/// SPEC-H56:AC-3 - uncommitted one-line edit elsewhere in committed file gives raw unchanged
#[test]
fn spec_h56_ac3_uncommitted_edit_elsewhere_no_regression() {
    let _hermetic = HermeticGitPath::new();
    let dir = repo_with_committed_50_line_function("ac3-edit-elsewhere");

    // Add a comment line after the function (one-line edit elsewhere)
    // Keep giant() at same line count as base (0..49 = 49 iterations)
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    body.push_str("# a comment line\n");
    fs::write(dir.join("app.py"), &body).unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    // Should return raw unchanged (Allow) because the change is not a regression
    assert_eq!(
        result.decision,
        Decision::Allow,
        "uncommitted edit elsewhere should not deny: {}",
        result.reason
    );
    assert_eq!(result.rule_id, "HG-STOP-OK");
}

/// SPEC-H56:AC-3 - growing the 50-line function to 52 lines denies HG-STOP-CODE-QUALITY
#[test]
fn spec_h56_ac3_growing_function_regression_denies() {
    let _hermetic = HermeticGitPath::new();
    let dir = repo_with_committed_50_line_function("ac3-grow-function");

    // Grow the function from 50 to 52 lines (analyzer count)
    // Base uses 0..49 (49 iterations), grown uses 0..51 (51 iterations) = +2 lines
    let mut body = String::from("def giant():\n");
    for i in 0..51 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), &body).unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(
        result.decision,
        Decision::Deny,
        "growing function should deny: {}",
        result.reason
    );
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("app.py"),
        "reason should name app.py: {}",
        result.reason
    );
    assert!(
        result.reason.contains("FUNCTION-LINES") || result.reason.contains("function"),
        "reason should mention function lines: {}",
        result.reason
    );
}

/// SPEC-H56:AC-3 - new untracked new.py with 50-line function denies naming new.py
#[test]
fn spec_h56_ac3_new_untracked_file_denies_naming_file() {
    let _hermetic = HermeticGitPath::new();
    let dir = repo_with_committed_50_line_function("ac3-new-file");

    // Create a new untracked file with a 50-line function (analyzer count = 50)
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("new.py"), &body).unwrap();

    let raw = allow_raw();
    let modes = modes_with(Mode::Deny, Mode::Off);
    let result = with_code_quality(&dir, &modes, raw);

    assert_eq!(
        result.decision,
        Decision::Deny,
        "new untracked file should deny: {}",
        result.reason
    );
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("new.py"),
        "reason should name new.py: {}",
        result.reason
    );
}

/// SPEC-H56:AC-3 - read_base_file on a directory returns None, on committed file returns Some
#[test]
fn spec_h56_ac3_read_base_file_directory_and_file() {
    let _hermetic = HermeticGitPath::new();
    let dir = repo_with_committed_50_line_function("ac3-read-base-file");

    // Create a committed directory
    fs::create_dir_all(dir.join("somedir")).unwrap();
    fs::write(dir.join("somedir").join("file.txt"), "content").unwrap();
    Command::new("git")
        .args(["add", "somedir/file.txt"])
        .current_dir(&dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-q", "-m", "add dir", "--no-verify"])
        .current_dir(&dir)
        .output()
        .unwrap();

    // read_base_file on a directory path should return None
    let dir_result = crate::stop_quality::read_base_file(&dir, "somedir");
    assert_eq!(
        dir_result, None,
        "read_base_file on directory should be None"
    );

    // read_base_file on committed app.py should return Some with the committed text
    let file_result = crate::stop_quality::read_base_file(&dir, "app.py");
    assert!(
        file_result.is_some(),
        "read_base_file on committed file should be Some"
    );
    let content = file_result.unwrap();
    assert!(
        content.contains("def giant():"),
        "content should have the committed function: {}",
        content
    );
    assert!(
        content.lines().count() >= 50,
        "content should have ~50 lines: {}",
        content.lines().count()
    );
}

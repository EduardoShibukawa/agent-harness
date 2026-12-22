//! SPEC-H52:AC-1 — integration tests for no-tests detection in verify.
//! These tests wire through the full verify pipeline with a temp repo.

use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
use crate::LayerArg;
use hkit_core::EvidenceReceipt;
use std::fs;
use std::io;
use std::path::Path;

fn temp_repo(tag: &str) -> io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("hkit-h52-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn write_pyproject(dir: &Path) -> io::Result<()> {
    fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname='h52-fixture'\nversion='0.1.0'\n",
    )
}

fn write_harness_yaml(dir: &Path, verify_cmd: &str) -> io::Result<()> {
    let harness = format!(
        "version: 1\nproject_name: h52-fixture\nstacks: [python]\nverify_commands:\n  python:\n    - {}\n",
        verify_cmd
    );
    fs::write(dir.join("harness.yaml"), harness)
}

fn write_fake_pytest(dir: &Path, name: &str, content: &str) -> io::Result<()> {
    let script = dir.join(name);
    fs::write(&script, content)?;
    let mut perms = fs::metadata(&script)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o755);
    }
    fs::set_permissions(&script, perms)
}

fn git_init(dir: &Path) -> io::Result<()> {
    let (ok, _) = crate::run_cmd_in(dir, "git", &["init", "-q"]);
    assert!(ok, "git init failed");
    let (ok, _) = crate::run_cmd_in(dir, "git", &["config", "user.email", "test@example.com"]);
    assert!(ok, "git config email failed");
    let (ok, _) = crate::run_cmd_in(dir, "git", &["config", "user.name", "Test"]);
    assert!(ok, "git config name failed");
    let (ok, _) = crate::run_cmd_in(dir, "git", &["add", "-A"]);
    assert!(ok, "git add failed");
    let (ok, _) = crate::run_cmd_in(dir, "git", &["commit", "-q", "-m", "base"]);
    assert!(ok, "git commit failed");
    Ok(())
}

fn read_receipt(dir: &Path) -> io::Result<EvidenceReceipt> {
    let path = dir.join(".storage/receipts/latest.json");
    let json = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&json)?)
}

/// SPEC-H52:AC-1 — no tests ran (pytest exit 5) yields HG-VERIFY-NO-TESTS in summary,
/// tests_failed == 0, verdict == FAIL.
#[test]
fn h52_ac1_no_tests_ran_is_own_case() -> io::Result<()> {
    let dir = temp_repo("no-tests")?;
    write_pyproject(&dir)?;
    write_fake_pytest(
        &dir,
        "fake_pytest.sh",
        "#!/bin/sh\necho 'no tests ran in 0.00s'\nexit 5\n",
    )?;
    write_harness_yaml(&dir, "sh ./fake_pytest.sh")?;
    git_init(&dir)?;

    let opts = VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    let code = run_verify_with(opts, &dir);
    assert_ne!(code, 0, "verify must exit non-zero when no tests");

    let receipt = read_receipt(&dir)?;
    assert_eq!(receipt.verdict, "FAIL");
    assert_eq!(receipt.tests_failed, 0, "no-tests must not count as failed");
    assert_eq!(receipt.tests_passed, 0);
    assert_eq!(receipt.tests_run, 0);
    assert!(
        receipt.summary.contains("HG-VERIFY-NO-TESTS"),
        "summary must contain HG-VERIFY-NO-TESTS: {}",
        receipt.summary
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// SPEC-H52:AC-1 — collected 0 items also triggers no-tests case.
#[test]
fn h52_ac1_collected_zero_items_is_own_case() -> io::Result<()> {
    let dir = temp_repo("collected-zero")?;
    write_pyproject(&dir)?;
    write_fake_pytest(
        &dir,
        "fake_pytest.sh",
        "#!/bin/sh\necho 'collected 0 items'\nexit 5\n",
    )?;
    write_harness_yaml(&dir, "sh ./fake_pytest.sh")?;
    git_init(&dir)?;

    let opts = VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    let code = run_verify_with(opts, &dir);
    assert_ne!(code, 0);

    let receipt = read_receipt(&dir)?;
    assert_eq!(receipt.verdict, "FAIL");
    assert_eq!(receipt.tests_failed, 0);
    assert!(
        receipt.summary.contains("HG-VERIFY-NO-TESTS"),
        "summary must contain HG-VERIFY-NO-TESTS: {}",
        receipt.summary
    );

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// SPEC-H52:AC-1 — compile error (0/0 counts, no marker) still yields tests_failed == 1.
#[test]
fn h52_ac1_compile_error_still_counts_as_failure() -> io::Result<()> {
    let dir = temp_repo("compile-err")?;
    write_pyproject(&dir)?;
    write_fake_pytest(
        &dir,
        "fake_compile.sh",
        "#!/bin/sh\necho 'error: could not compile'\nexit 1\n",
    )?;
    write_harness_yaml(&dir, "sh ./fake_compile.sh")?;
    git_init(&dir)?;

    let opts = VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    let code = run_verify_with(opts, &dir);
    assert_ne!(code, 0);

    let receipt = read_receipt(&dir)?;
    assert_eq!(receipt.verdict, "FAIL");
    assert_eq!(
        receipt.tests_failed, 1,
        "compile error must count as one failure"
    );
    assert!(!receipt.summary.contains("HG-VERIFY-NO-TESTS"));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

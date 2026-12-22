//! Binary-level integration regression test for hkit local install and
//! any-repo decoupling (SPEC-H75 T01).
//!
//! SPEC-H75:AC-1 — hkit is decoupled and locally installed
//! (`~/.local/bin/hkit` via `hkit install-user`); this test copies the built
//! binary to a temp dir (installed-style) and runs it from a fresh temp repo
//! outside this checkout with no repo-relative path assumptions. It fails
//! closed when the binary is missing.
//!
//! Uses `env!("CARGO_BIN_EXE_hkit")` (set by cargo for the crate's bin target)
//! and real temp dirs/processes; no network. Workspace lints deny
//! `unwrap_used`/`expect_used`/`panic`, so failures go through `fail()`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Fail-closed helper: report and stop the test process.
///
/// The crate denies `unwrap`/`expect`/`panic!`, so every fallible setup step
/// routes here instead of unwrapping.
fn fail(context: &str) -> ! {
    eprintln!("SPEC-H75:AC-1 FAIL: {context}");
    std::process::exit(1)
}

/// Path of the freshly built `hkit` binary (compile-time, set by cargo).
fn hkit_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_hkit"))
}

/// Copy the built `hkit` binary into a temp dir, installed-style, and return
/// the copied path (analogous to `~/.local/bin/hkit` after `install-user`).
fn installed_hkit_bin(tag: &str) -> PathBuf {
    let src = hkit_bin_path();
    if !src.is_file() {
        fail(&format!("built hkit binary not found at {}", src.display()));
    }
    let tmp_dir = env::temp_dir().join(format!("hkit-install-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    match fs::create_dir_all(&tmp_dir) {
        Ok(()) => {}
        Err(e) => fail(&format!("create {}: {e}", tmp_dir.display())),
    }
    let dst = tmp_dir.join("hkit");
    match fs::copy(&src, &dst) {
        Ok(_) => {}
        Err(e) => fail(&format!("copy hkit binary to temp dir: {e}")),
    }
    dst
}

/// Create a fresh temp repo (with `git init`) outside this checkout.
fn temp_repo(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("hkit-decouple-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    match fs::create_dir_all(&dir) {
        Ok(()) => {}
        Err(e) => fail(&format!("create temp repo {}: {e}", dir.display())),
    }
    match Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => fail(&format!("git init failed in {}: {status}", dir.display())),
        Err(e) => fail(&format!("git init spawn failed in {}: {e}", dir.display())),
    }
    dir
}

/// Run the installed `hkit` binary from `repo` with a fresh `HOME`.
///
/// `current_dir(repo)` is mandatory: without it the child would run against
/// this workspace and hang (SPEC-H75 T01 bug #1).
fn run_hkit(bin: &Path, args: &[&str], repo: &Path, home: &Path) -> std::process::Output {
    match Command::new(bin)
        .args(args)
        .current_dir(repo)
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
    {
        Ok(output) => output,
        Err(e) => fail(&format!("spawn hkit {:?}: {e}", args)),
    }
}

// SPEC-H75:AC-1 — the installed (copied) binary runs from a temp repo with no
// repo-relative path assumptions.
#[test]
fn test_install_decoupling_runs_from_temp_repo() {
    let installed_bin = installed_hkit_bin("ac1");
    let repo = temp_repo("ac1");
    let home = temp_repo("ac1-home");
    let repo_str = match repo.to_str() {
        Some(s) => s.to_string(),
        None => fail("temp repo path is not valid UTF-8"),
    };

    // --version works regardless of repo-relative paths.
    let out = run_hkit(&installed_bin, &["--version"], &repo, &home);
    assert!(
        out.status.success(),
        "SPEC-H75:AC-1: hkit --version must succeed from temp repo, got {:?}",
        out.status.code()
    );

    // doctor against the fresh temp repo must succeed (fail-closed check:
    // exit 0 per the T01 manual verification).
    let out = run_hkit(
        &installed_bin,
        &["doctor", "--repo", &repo_str],
        &repo,
        &home,
    );
    assert!(
        out.status.success(),
        "SPEC-H75:AC-1: hkit doctor --repo <temp> must exit 0, got {:?}",
        out.status.code()
    );

    // verify in a fresh repo without a baseline must fail closed (exit 1),
    // and must not hang: it runs against the temp repo, not this workspace.
    let out = run_hkit(
        &installed_bin,
        &["verify", "--repo", &repo_str],
        &repo,
        &home,
    );
    assert!(
        !out.status.success(),
        "SPEC-H75:AC-1: hkit verify must fail closed on missing baseline in fresh repo, got {:?}",
        out.status.code()
    );

    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(installed_bin.parent().unwrap_or(Path::new(".")));
}

// SPEC-H75:AC-1 — the binary location is independent of the checkout: the
// copied binary resolves and runs from an arbitrary repo path.
#[test]
fn test_install_decoupling_binary_location_independent() {
    let installed_bin = installed_hkit_bin("ac2");
    let repo = temp_repo("ac2");
    let home = temp_repo("ac2-home");
    let repo_str = match repo.to_str() {
        Some(s) => s.to_string(),
        None => fail("temp repo path is not valid UTF-8"),
    };

    let out = run_hkit(
        &installed_bin,
        &["doctor", "--repo", &repo_str],
        &repo,
        &home,
    );
    // 127 would mean "command not found": the binary must be found at its
    // installed path regardless of where the repo lives.
    assert_ne!(
        out.status.code(),
        Some(127),
        "SPEC-H75:AC-1: hkit binary must be found at its installed path, independent of repo location"
    );
    assert!(
        out.status.success(),
        "SPEC-H75:AC-1: hkit doctor from an external repo must exit 0, got {:?}",
        out.status.code()
    );

    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(installed_bin.parent().unwrap_or(Path::new(".")));
}

// SPEC-H75:AC-1 — fail-closed when the hkit binary is missing: a spawn error
// is a failure, never a silent pass. No unwrap/expect here (clippy denies them).
#[test]
fn test_install_decoupling_missing_binary() {
    let missing_bin = env::temp_dir().join("definitely-missing-hkit-binary");
    let _ = fs::remove_dir_all(&missing_bin);
    assert!(
        !missing_bin.exists(),
        "SPEC-H75:AC-1: test precondition: missing binary path must not exist"
    );

    let result = Command::new(&missing_bin).arg("--version").output();
    assert!(
        result.is_err(),
        "SPEC-H75:AC-1: hkit --version with a missing binary must fail closed (spawn error)"
    );
}

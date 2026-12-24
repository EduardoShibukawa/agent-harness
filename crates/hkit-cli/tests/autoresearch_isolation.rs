//! Binary-level test of what gate and bench code can reach (AH-I011-S04): a
//! cleaned environment on every OS; on macOS also no network beyond loopback
//! and no reads of keys and credentials.
//!
//! Fixture: `tests/fixtures/autoresearch/isolation/`, whose gates do the
//! checking. Real `hkit` binary, real processes and, on macOS, real Seatbelt.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fail(context: &str) -> ! {
    eprintln!("autoresearch_isolation FAIL: {context}");
    std::process::exit(1)
}

/// A temp dir with a fake `home/` that holds two credential files.
fn temp_home(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-ar-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for file in ["readable", ".ssh/id_ed25519", ".config/gh/hosts.yml"] {
        let path = dir.join("home").join(file);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, "fake\n"))
            .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    }
    dir
}

/// `hkit autoresearch run` on the fixture, with both token variables set.
/// Returns the exit code, stdout and stderr.
fn run_fixture(dir: &Path, contract: &str, extra: &[&str]) -> (Option<i32>, String, String) {
    let fx =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/autoresearch/isolation");
    let out = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .args(["autoresearch", "run"])
        .arg(fx.join("repo").join(contract))
        .arg("--repo")
        .arg(fx.join("repo"))
        .arg("--candidates")
        .arg(fx.join("candidates"))
        .arg("--out")
        .arg(dir.join("out"))
        .args(extra)
        .env("HOME", dir.join("home"))
        .env("HKIT_FIXTURE_TOKEN", "fake")
        .env("GITHUB_TOKEN", "fake")
        .env("HKIT_FIXTURE_PASS", "kept")
        .output()
        .unwrap_or_else(|e| fail(&format!("spawn hkit: {e}")));
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

// AH-I011-S04:AC-2
#[test]
fn env_is_cleaned_and_passthrough_kept() {
    let dir = temp_home("env");
    let (code, stdout, stderr) = run_fixture(&dir, "program-env.md", &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("\"KEEP\":1"), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}

// AH-I011-S04:AC-1 AH-I011-S04:AC-4
#[cfg(target_os = "macos")]
#[test]
fn seatbelt_blocks_network_and_credentials() {
    let dir = temp_home("seatbelt");
    let (code, stdout, stderr) = run_fixture(&dir, "program.md", &["--require-isolation"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("\"KEEP\":1"), "{stdout}");
    assert!(stdout.contains("\"isolation\":\"seatbelt\""), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}

// AH-I011-S04:AC-4
#[cfg(not(target_os = "macos"))]
#[test]
fn require_isolation_refuses_without_seatbelt() {
    let dir = temp_home("require");
    let (code, stdout, stderr) = run_fixture(&dir, "program.md", &["--require-isolation"]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains("--require-isolation"), "{stderr}");
    assert!(!dir.join("out").exists(), "refused before any output");
    let _ = fs::remove_dir_all(&dir);
}

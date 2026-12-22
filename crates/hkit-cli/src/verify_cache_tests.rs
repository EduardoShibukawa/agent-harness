use crate::cli::LayerArg;
use crate::verify::{run_verify_with, VerifyOptions};
use hkit_core::compute_canonical_receipt_hash;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-verify-cache-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn git(dir: &Path, args: &[&str]) {
    let _ = crate::run_cmd_in(dir, "git", args);
}

/// Python repo whose verify command is an executable `./count.sh`. The counter
/// lives outside the repo so receipt writes cannot alter the working tree hash.
fn fixture(tag: &str) -> (PathBuf, PathBuf) {
    let dir = temp_dir(tag);
    let counter = std::env::temp_dir().join(format!(
        "hkit-verify-cache-count-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_file(&counter);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='cache'\n");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: cache\nstacks: [python]\nverify_commands:\n  python:\n    - ./count.sh\n",
    );
    let script = format!(
        "#!/bin/sh\nprintf 'x\\n' >> '{}'\necho '1 passed'\n",
        counter.display()
    );
    let script_path = dir.join("count.sh");
    let _ = fs::write(&script_path, script);
    if let Ok(meta) = fs::metadata(&script_path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o755);
        let _ = fs::set_permissions(&script_path, perms);
    }
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.py"), "x = 0\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "init"]);
    (dir, counter)
}

fn count(counter: &Path) -> usize {
    fs::read_to_string(counter)
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

fn opts(force: bool, layer: LayerArg, diff: bool, ratchet: bool) -> VerifyOptions {
    VerifyOptions {
        diff,
        ratchet,
        update_ratchet: false,
        update_baseline: false,
        force,
        layer,
        layers: crate::layers::LayerInputs::default(),
    }
}

// SPEC-H26:AC-5 — an unchanged tree reuses the PASS receipt; the script runs once.
#[test]
fn cached_pass_reuses_receipt_for_unchanged_tree() {
    let (dir, counter) = fixture("hit");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(count(&counter), 1, "second verify must reuse the receipt");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — --force always reruns the verify command.
#[test]
fn force_reruns_verify() {
    let (dir, counter) = fixture("force");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(
        run_verify_with(opts(true, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(count(&counter), 2, "--force must rerun");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — editing a tracked file invalidates the cached receipt.
#[test]
fn tracked_edit_reruns_verify() {
    let (dir, counter) = fixture("edit");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let _ = fs::write(dir.join("src/a.py"), "x = 1\n");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(count(&counter), 2, "tree change must rerun");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — a tampered receipt is not reused.
#[test]
fn tampered_receipt_reruns_verify() {
    let (dir, counter) = fixture("tamper");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let path = dir.join(".storage/receipts/latest.json");
    let raw = fs::read_to_string(&path).unwrap_or_default();
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        assert!(!raw.is_empty(), "a receipt must exist");
        return;
    };
    value["summary"] = serde_json::json!("tampered");
    let _ = fs::write(
        &path,
        serde_json::to_string_pretty(&value).unwrap_or_default(),
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(count(&counter), 2, "tampered receipt must rerun");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — a valid FAIL receipt for this tree is not reused.
#[test]
fn fail_receipt_reruns_verify() {
    let (dir, counter) = fixture("fail-receipt");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let path = dir.join(".storage/receipts/latest.json");
    let raw = fs::read_to_string(&path).unwrap_or_default();
    let Ok(mut receipt) = serde_json::from_str::<hkit_core::EvidenceReceipt>(&raw) else {
        assert!(!raw.is_empty(), "a PASS receipt must exist");
        return;
    };
    receipt.verdict = "FAIL".to_string();
    receipt.receipt_hash = compute_canonical_receipt_hash(&receipt);
    let _ = fs::write(
        &path,
        serde_json::to_string_pretty(&receipt).unwrap_or_default(),
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(count(&counter), 2, "FAIL receipt must rerun");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — layers_checked must equal exactly the requested layer.
#[test]
fn all_layer_receipt_does_not_satisfy_contract_request() {
    let (dir, counter) = fixture("layer");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let _ = run_verify_with(opts(false, LayerArg::Contract, false, false), &dir);
    assert_eq!(count(&counter), 2, "layer mismatch must rerun");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — a --diff receipt cannot satisfy a non-diff request.
#[test]
fn diff_receipt_does_not_satisfy_non_diff_request() {
    let (dir, counter) = fixture("diff-to-nondiff");
    let _ = fs::write(dir.join("src/a.py"), "x = 1\n");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, true, false), &dir),
        0
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(
        count(&counter),
        2,
        "--diff receipt must not satisfy a non-diff request"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — a non-diff receipt satisfies a --diff request.
#[test]
fn non_diff_receipt_satisfies_diff_request() {
    let (dir, counter) = fixture("nondiff-to-diff");
    let _ = fs::write(dir.join("src/a.py"), "x = 1\n");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, true, false), &dir),
        0
    );
    assert_eq!(
        count(&counter),
        1,
        "non-diff receipt must satisfy a --diff request"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — --ratchet cannot reuse a SKIPPED-ratchet receipt.
#[test]
fn ratchet_request_does_not_reuse_skipped_receipt() {
    let (dir, counter) = fixture("ratchet");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let _ = run_verify_with(opts(false, LayerArg::All, false, true), &dir);
    assert_eq!(
        count(&counter),
        2,
        "SKIPPED ratchet must not satisfy --ratchet"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-5 — invalid harness.yaml fails before the cache check, without running verify.
#[test]
fn invalid_config_fails_before_cache_hit() {
    let (dir, counter) = fixture("bad-config");
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        0
    );
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 2\nproject_name: broken\n",
    );
    assert_eq!(
        run_verify_with(opts(false, LayerArg::All, false, false), &dir),
        1
    );
    assert_eq!(
        count(&counter),
        1,
        "invalid config must deny before verify runs"
    );
    let _ = fs::remove_dir_all(&dir);
}

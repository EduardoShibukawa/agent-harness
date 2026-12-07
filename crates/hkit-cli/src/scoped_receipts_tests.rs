use super::*;
use crate::run_cmd_in;
use std::fs;
use std::path::PathBuf;

const CMD: &str = "./pass.sh";

fn repo(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hkit-scoped-receipts-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: scoped\nstacks: [python]\nverify_commands:\n  python:\n    - ./pass.sh\n",
    );
    let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='scoped'\n");
    let _ = fs::write(dir.join("src/a.py"), "def a():\n    return 1\n");
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "t@e.st"],
        vec!["config", "user.name", "T"],
        vec!["add", "."],
    ] {
        let (ok, out) = run_cmd_in(&dir, "git", &args);
        assert!(ok, "git {args:?} failed: {out}");
    }
    let (ok, out) = run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init", "--no-verify"]);
    assert!(ok, "git commit failed: {out}");
    dir
}

fn record_valid(dir: &std::path::Path) {
    record_pre_tree_hash(dir, CMD);
    record_scoped_receipt(dir, CMD, true, true);
}

#[test]
fn t06_required_commands_follow_the_configured_stack() {
    let dir = repo("required");
    assert_eq!(required_commands(&dir), vec![CMD.to_string()]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t06_records_only_required_commands_with_explicit_success_and_cwd() {
    let dir = repo("record");
    record_pre_tree_hash(&dir, CMD);

    record_scoped_receipt(&dir, CMD, false, true); // wrong cwd
    assert!(
        read_receipts(&dir).is_empty(),
        "cwd mismatch must not record"
    );

    record_scoped_receipt(&dir, CMD, true, false); // no explicit success
    assert!(
        read_receipts(&dir).is_empty(),
        "missing success must not record"
    );

    record_scoped_receipt(&dir, "pytest -k foo", true, true); // filtered command
    assert!(
        read_receipts(&dir).is_empty(),
        "a filtered command is not in the required set"
    );

    record_valid(&dir);
    let recs = read_receipts(&dir);
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].command, CMD);
    assert!(verify_receipt_hash(&recs[0]));
    assert!(scoped_receipts_satisfied(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t06_missing_pre_hash_and_tree_drift_are_not_recorded() {
    let dir = repo("drift");
    record_scoped_receipt(&dir, CMD, true, true); // no pre hook hash
    assert!(read_receipts(&dir).is_empty(), "pre hash is required");

    record_pre_tree_hash(&dir, CMD);
    let _ = fs::write(dir.join("src/a.py"), "def a():\n    return 2\n");
    record_scoped_receipt(&dir, CMD, true, true);
    assert!(
        read_receipts(&dir).is_empty(),
        "a tree hash change between pre and post must not record"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t06_receipts_are_bound_to_the_current_tree_and_tamper_fails_closed() {
    let dir = repo("stale");
    record_valid(&dir);
    assert!(scoped_receipts_satisfied(&dir));

    let _ = fs::write(dir.join("src/a.py"), "def a():\n    return 3\n");
    assert!(
        !scoped_receipts_satisfied(&dir),
        "a stale tree must not satisfy the required set"
    );

    let _ = fs::write(dir.join("src/a.py"), "def a():\n    return 1\n");
    assert!(scoped_receipts_satisfied(&dir), "restored tree is covered");

    let mut recs = read_receipts(&dir);
    recs[0].command = "true".to_string();
    assert!(write_receipts(&dir, &recs));
    assert!(tampered(&dir));
    assert!(
        !scoped_receipts_satisfied(&dir),
        "tampered receipts must not satisfy the gate"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-2 — an unknown stack closes the gate and records nothing.
#[test]
fn h44_unknown_stack_fails_closed_and_records_nothing() {
    let dir = repo("unknown-stack");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: scoped\nstacks: [go]\nverify_commands:\n  go:\n    - ./pass.sh\n",
    );
    assert!(checked_required_commands(&dir).is_err());
    assert!(required_commands(&dir).is_empty());
    assert!(!scoped_receipts_satisfied(&dir));
    record_pre_tree_hash(&dir, CMD);
    record_scoped_receipt(&dir, CMD, true, true);
    assert!(read_receipts(&dir).is_empty());

    let _ = fs::create_dir_all(dir.join("packs"));
    let go = r##"{"language":"go","extensions":[".go"],"manifests":["go.mod"],"verify_commands":["./pass.sh"],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
    let _ = fs::write(dir.join("packs/go.json"), go);
    assert_eq!(checked_required_commands(&dir), Ok(vec![CMD.to_string()]));
    record_pre_tree_hash(&dir, CMD);
    record_scoped_receipt(&dir, CMD, true, true);
    assert!(scoped_receipts_satisfied(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn t06_clear_removes_receipts_and_pre_hashes() {
    let dir = repo("clear");
    record_valid(&dir);
    assert!(scoped_receipts_satisfied(&dir));
    clear(&dir);
    assert!(read_receipts(&dir).is_empty());
    assert!(
        !scoped_receipts_satisfied(&dir),
        "with no receipts the required set is unsatisfied"
    );
    let _ = fs::remove_dir_all(&dir);
}

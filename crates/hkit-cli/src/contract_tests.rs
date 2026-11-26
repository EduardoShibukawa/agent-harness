use super::check_contract;
use crate::layers::{check_layers, LayerInputs};
use crate::LayerArg;
use std::fs;
use std::path::{Path, PathBuf};

fn cite(spec: &str, ac: u32) -> String {
    format!("{spec}:AC-{ac}")
}

const VISION: &str =
    "| Horizon | What Exists |\n| :--- | :--- |\n| **MVP-0** | first |\n| **V1** | second |\n";

fn git(dir: &Path, args: &[&str]) {
    let _ = crate::run_cmd_in(dir, "git", args);
}

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-contract-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);
    dir
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

fn commit_all(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "init"]);
}

fn spec_doc(adr: &str) -> String {
    format!(
        "---\ntype: Spec\nid: SPEC-T\nhorizon: V1\nadrs: [{adr}]\nacs:\n  AC-1: \"desc\"\n---\n\n# Spec\n"
    )
}

fn task_doc(touch: &str) -> String {
    format!(
        "---\nspec: SPEC-T\ntask: T01\nacs: [AC-1]\ntouch: [\"{touch}\"]\n\
         tests_frozen: []\ndone_when: \"cargo test -p hkit-cli contract\"\n---\n\n# T01\n"
    )
}

fn valid_chain(dir: &Path, adr: &str) {
    write(dir, "VISION_AND_MVP.md", VISION);
    write(dir, "docs/specs/SPEC-T.md", &spec_doc(adr));
    write(dir, "docs/adr/ADR-T-one.md", "# ADR\n");
    write(
        dir,
        "docs/tasks/SPEC-T/T01.md",
        &task_doc("docs/specs/SPEC-T.md"),
    );
    write(
        dir,
        "tests/test_chain.rs",
        &format!("// {}\nfn probe() {{}}\n", cite("SPEC-T", 1)),
    );
}

#[test]
fn valid_doc_chain_passes() {
    // SPEC-H06:AC-1, AC-2, AC-5, AC-7 — a fully resolved chain has zero findings.
    let dir = temp_repo("valid");
    valid_chain(&dir, "ADR-T");
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok, "valid chain must pass, log: {log}");
    assert!(
        log.is_empty(),
        "valid chain must have no findings, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dangling_adr_fails_closed() {
    // SPEC-H06:AC-1 — a spec naming a missing ADR fails with HG-DOC-DANGLING.
    let dir = temp_repo("dangling");
    valid_chain(&dir, "ADR-MISSING");
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "dangling ADR must fail");
    assert!(log.contains("HG-DOC-DANGLING"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_spec_without_frontmatter_is_skipped() {
    // SPEC-H06:AC-5 — harness.yaml legacy globs report SKIPPED and never fail.
    let dir = temp_repo("legacy");
    write(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: legacy\ncontract:\n  legacy: [\"specs/*.md\"]\n",
    );
    write(&dir, "VISION_AND_MVP.md", VISION);
    write(
        &dir,
        "specs/old.md",
        "# WS1\n\nplain markdown, no frontmatter\n",
    );
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok, "legacy spec must not fail, log: {log}");
    assert!(
        log.contains("HG-DOC-SKIPPED"),
        "legacy must log SKIP, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn task_change_outside_touch_fails_scope() {
    // SPEC-H06:AC-3 — an uncommitted change outside touch fails HG-SCOPE-TOUCH.
    let dir = temp_repo("scope");
    valid_chain(&dir, "ADR-T");
    write(&dir, "outside.txt", "v1\n");
    commit_all(&dir);
    let (git_ok, head) = crate::run_cmd_in(&dir, "git", &["rev-parse", "HEAD"]);
    assert!(git_ok, "rev-parse must succeed");
    write(&dir, "outside.txt", "v2\n");
    let opts = LayerInputs {
        task: Some(dir.join("docs/tasks/SPEC-T/T01.md")),
        contract_base: Some(head.trim().to_string()),
        ..LayerInputs::default()
    };
    let (ok, log) = check_contract(&dir, &opts);
    assert!(!ok, "out-of-scope change must fail");
    assert!(log.contains("HG-SCOPE-TOUCH"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_spec_path_fails_closed() {
    // SPEC-H06:AC-1 — a tracked path that cannot be read is a finding, not a pass.
    let dir = temp_repo("unreadable");
    valid_chain(&dir, "ADR-T");
    commit_all(&dir);
    let spec = dir.join("docs/specs/SPEC-T.md");
    let _ = fs::remove_file(&spec);
    let _ = fs::create_dir(&spec);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "unreadable spec must fail closed");
    assert!(log.contains("HG-CONTRACT-IO"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn layer_dispatch_matches_direct_call() {
    // SPEC-H06:AC-10 — LayerArg::Contract dispatches to the same check.
    let dir = temp_repo("dispatch");
    valid_chain(&dir, "ADR-T");
    commit_all(&dir);
    let opts = LayerInputs::default();
    let direct = check_contract(&dir, &opts);
    let dispatched = check_layers(&dir, LayerArg::Contract, &opts);
    assert_eq!(direct, dispatched);
    let _ = fs::remove_dir_all(&dir);
}

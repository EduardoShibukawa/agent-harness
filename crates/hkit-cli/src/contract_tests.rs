use super::{check_contract, red_commit_gate};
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
fn dead_relative_doc_link_fails_closed() {
    // HG-DOC-LINK — a tracked doc linking to a file that moved fails; the fixed link passes.
    let dir = temp_repo("doclink");
    valid_chain(&dir, "ADR-T");
    write(
        &dir,
        "docs/INDEX.md",
        "[T](specs/SPEC-T.md) [gone](tasks/T09.md)\n",
    );
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "dead link must fail");
    assert!(
        log.contains("HG-DOC-LINK") && log.contains("docs/tasks/T09.md") && log.contains("line 1"),
        "got: {log}"
    );
    write(&dir, "docs/INDEX.md", "[T](specs/SPEC-T.md)\n");
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok && log.is_empty(), "fixed link must pass, got: {log}");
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

fn red_task_doc(task_id: &str, done_when: &str) -> String {
    format!(
        "---\nspec: SPEC-T\ntask: {task_id}\nacs: [AC-1]\ntouch: [\"docs/specs/SPEC-T.md\"]\n\
         tests_frozen: [\"tests/test_red.py\"]\ndone_when: \"{done_when}\"\n---\n\n# {task_id}\n"
    )
}

fn red_fixture(tag: &str, task_id: &str, done_when: &str) -> (PathBuf, String) {
    let dir = temp_repo(tag);
    write(&dir, "VISION_AND_MVP.md", VISION);
    write(&dir, "docs/specs/SPEC-T.md", &spec_doc("ADR-T"));
    write(&dir, "docs/adr/ADR-T-one.md", "# ADR\n");
    write(
        &dir,
        &format!("docs/tasks/SPEC-T/{task_id}.md"),
        &red_task_doc(task_id, done_when),
    );
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert True\n", cite("SPEC-T", 1)),
    );
    commit_all(&dir);
    let (_, sha) = crate::run_cmd_in(&dir, "git", &["rev-parse", "HEAD"]);
    (dir, sha.trim().to_string())
}

fn red_opts(base: &str, dir: &Path, task_id: &str) -> LayerInputs {
    LayerInputs {
        task: Some(dir.join(format!("docs/tasks/SPEC-T/{task_id}.md"))),
        contract_base: Some(base.to_string()),
        ..LayerInputs::default()
    }
}

fn red_commit(dir: &Path, paths: &[&str], subject: &str) -> String {
    let mut add = vec!["add", "--"];
    add.extend_from_slice(paths);
    git(dir, &add);
    git(dir, &["commit", "-q", "-m", subject]);
    let (_, sha) = crate::run_cmd_in(dir, "git", &["rev-parse", "HEAD"]);
    sha.trim().to_string()
}

#[test]
fn valid_red_proof_passes() {
    // SPEC-H06:AC-4 — a failing run with a pack assertion marker proves RED.
    let (dir, base) = red_fixture("red-valid", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    let red_sha = red_commit(&dir, &["tests/test_red.py"], "test(T01): RED");
    assert!(!red_sha.is_empty(), "RED commit must be created");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(ok, "valid RED must pass, log: {log}");
    assert!(!log.contains("HG-RED-UNPROVEN"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_red_commit_fails() {
    // SPEC-H06:AC-4 — a task brief without a RED commit fails closed.
    let (dir, base) = red_fixture("red-missing", "T01", "sh -c 'echo AssertionError; exit 1'");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(!ok, "missing RED commit must fail");
    assert!(log.contains("HG-RED-UNPROVEN"), "got: {log}");
    assert!(log.contains("no RED commit"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_commit_touching_non_frozen_file_fails() {
    // SPEC-H06:AC-4 — the RED commit may touch only tests_frozen paths.
    let (dir, base) = red_fixture("red-scope", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(&dir, "outside.txt", "not a test\n");
    red_commit(
        &dir,
        &["tests/test_red.py", "outside.txt"],
        "test(T01): RED",
    );
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(!ok, "RED commit outside tests_frozen must fail");
    assert!(log.contains("HG-RED-UNPROVEN"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_run_exit_zero_fails() {
    // SPEC-H06:AC-4 — a passing RED run is not proof.
    let (dir, base) = red_fixture("red-green", "T01", "sh -c 'echo AssertionError; exit 0'");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "test(T01): RED");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(!ok, "exit 0 must fail the RED proof");
    assert!(log.contains("HG-RED-UNPROVEN"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn second_red_check_reuses_cache() {
    // SPEC-H06:AC-4 — the proof is cached under the RED sha and done_when hash.
    let (dir, base) = red_fixture("red-cache", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    let red_sha = red_commit(&dir, &["tests/test_red.py"], "test(T01): RED");
    let opts = red_opts(&base, &dir, "T01");
    let first = check_contract(&dir, &opts);
    assert!(first.0, "first RED check must pass, log: {}", first.1);
    let cache = dir.join(".storage/red_proofs.json");
    assert!(cache.exists(), "cache file must be written");
    let raw = fs::read_to_string(&cache).unwrap_or_default();
    assert!(
        raw.contains(&red_sha),
        "cache key must include RED sha: {raw}"
    );
    let second = check_contract(&dir, &opts);
    assert_eq!(first, second, "cached proof must give the same verdict");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn frozen_test_change_in_task_window_fails() {
    // SPEC-H06:AC-3 — a frozen test edited after RED in the same task window fails.
    let (dir, base) = red_fixture("red-window", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "test(T01): RED");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\nassert True\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "feat(T01): extend test");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(!ok, "in-window frozen test edit must fail");
    assert!(log.contains("HG-FROZEN-TEST"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn frozen_test_change_after_other_task_red_is_ignored() {
    // SPEC-H06:AC-3 — another task's RED commit closes this task's window.
    let (dir, base) = red_fixture("red-boundary", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "test(T01): RED");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\nassert 1\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "test(T09): RED");
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\nassert 2\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "feat(T01): after boundary");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(ok, "post-boundary edit must not fail T01, log: {log}");
    assert!(!log.contains("HG-FROZEN-TEST"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_commit_gate_allows_only_frozen_staged_paths() {
    // SPEC-H06:AC-13 — subject, brief and staged paths must all agree.
    let (dir, _base) = red_fixture("gate-subject", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(&dir, "tests/test_red.py", "assert False\n");
    write(&dir, "outside.txt", "extra\n");
    write(&dir, "msg.txt", "test(T01): RED\nbody follows\n");

    git(&dir, &["add", "--", "tests/test_red.py"]);
    assert!(red_commit_gate(&dir, "git commit -m \"test(T01): RED\""));
    assert!(red_commit_gate(&dir, "git commit -m 'test(T01): RED'"));
    assert!(red_commit_gate(&dir, "git commit -mtest(T01): RED"));
    assert!(red_commit_gate(&dir, "git commit -F msg.txt"));
    assert!(red_commit_gate(&dir, "git commit --file msg.txt"));

    git(&dir, &["add", "--", "outside.txt"]);
    assert!(
        !red_commit_gate(&dir, "git commit -m \"test(T01): RED\""),
        "an extra staged path must deny"
    );
    git(&dir, &["reset", "-q", "--", "outside.txt"]);
    assert!(
        !red_commit_gate(&dir, "git commit -m \"feat(T01): work\""),
        "a non-RED subject must deny"
    );
    assert!(
        !red_commit_gate(&dir, "git commit -m \"test(T09): RED\""),
        "a missing brief must deny"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_commit_gate_rejects_compound_and_unlisted_forms() {
    // SPEC-H06:AC-13 — only one allow-listed git commit invocation qualifies.
    let (dir, _base) = red_fixture("gate-table", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(&dir, "tests/test_red.py", "assert False\n");
    write(&dir, "src/lib.rs", "pub fn x() {}\n");
    write(&dir, "msg.txt", "test(T01): RED\n");
    git(&dir, &["add", "--", "tests/test_red.py"]);

    for cmd in [
        "git add -A && git commit -m \"test(T01): RED\"",
        "git commit -a -m \"test(T01): RED\"",
        "git commit --all -m \"test(T01): RED\"",
        "git commit -m \"test(T01): RED\" src/lib.rs",
        "git commit --include -m \"test(T01): RED\"",
        "git commit --only -m \"test(T01): RED\"",
        "git commit -i -m \"test(T01): RED\"",
        "git commit -o -m \"test(T01): RED\"",
        "git commit -m \"test(T01): RED\"; git push",
        "git commit -m \"test(T01): RED\" | git push",
        "git commit -m \"test(T01): RED\" || git push",
        "git commit -m \"test(T01): RED\" & git push",
        "git commit -m \"$(printf x)\"",
        "git commit -m `printf x`",
        "git commit -m \"test(T01): RED\"\ngit add -A",
    ] {
        assert!(!red_commit_gate(&dir, cmd), "must deny: {cmd}");
    }
    for cmd in [
        "git commit --message=\"test(T01): RED\"",
        "git commit -q -m \"test(T01): RED\"",
        "git commit --quiet --file=msg.txt",
    ] {
        assert!(red_commit_gate(&dir, cmd), "must allow: {cmd}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_commit_exception_passes_pre_receipt_gate() {
    // SPEC-H06:AC-13 — RED bypasses the receipt gate; a normal commit stays denied.
    let (dir, _base) = red_fixture("gate-hook", "T01", "sh -c 'echo AssertionError; exit 1'");
    write(&dir, "tests/test_red.py", "assert False\n");
    git(&dir, &["add", "--", "tests/test_red.py"]);
    assert!(
        crate::hook_state::pre_receipt_gate(&dir, "git commit -m 'test(T01): RED'").is_none(),
        "RED commit must be allowed"
    );
    assert_eq!(
        crate::hook_state::pre_receipt_gate(&dir, "git commit -m 'wip'").map(|d| d.rule_id),
        Some("HG-COMMIT-NO-RECEIPT".to_string())
    );
    let _ = fs::remove_dir_all(&dir);
}

fn chain_with_vision(dir: &Path, vision_rel: &str) {
    write(dir, vision_rel, VISION);
    write(dir, "docs/specs/SPEC-T.md", &spec_doc("ADR-T"));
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

fn atr_spec_doc(atrs: &str) -> String {
    format!("---\ntype: Spec\nid: SPEC-T\nhorizon: V1\natrs: [{atrs}]\n---\n\n# Spec\n")
}

fn atr_task_doc() -> String {
    "---\nspec: SPEC-T\ntask: T01\nacs: [ATR-K01]\ntouch: [\"docs/specs/SPEC-T.md\"]\n\
     tests_frozen: []\ndone_when: \"cargo test -p hkit-cli contract\"\n---\n\n# T01\n"
        .to_string()
}

fn atr_chain(dir: &Path) {
    write(dir, "VISION_AND_MVP.md", VISION);
    write(dir, "docs/specs/SPEC-T.md", &atr_spec_doc("ATR-001"));
    write(
        dir,
        "docs/atrs/ATR-001-x.md",
        "| **ATR-K01** | gate one (see ATR-ZZ99) |\n",
    );
    write(dir, "docs/tasks/SPEC-T/T01.md", &atr_task_doc());
    write(dir, "tests/test_atr.rs", "// ATR-K01\nfn probe() {}\n");
}

// SPEC-H07:AC-4
#[test]
fn configured_vision_file_passes() {
    // AC-4: contract.vision names the horizon table read by the contract layer.
    let dir = temp_repo("vision-ok");
    write(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: vision\ncontract:\n  vision: docs/VISION.md\n",
    );
    chain_with_vision(&dir, "docs/VISION.md");
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok, "configured vision chain must pass, log: {log}");
    assert!(
        log.is_empty(),
        "configured vision chain must be clean, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H07:AC-4
#[test]
fn missing_configured_vision_fails_closed() {
    // AC-4: a missing configured horizon file is HG-CONTRACT-IO naming that path.
    let dir = temp_repo("vision-missing");
    write(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: vision\ncontract:\n  vision: docs/VISION.md\n",
    );
    chain_with_vision(&dir, "docs/VISION.md");
    commit_all(&dir);
    let _ = fs::remove_file(dir.join("docs/VISION.md"));
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "missing configured vision must fail");
    assert!(log.contains("HG-CONTRACT-IO"), "got: {log}");
    assert!(
        log.contains("docs/VISION.md"),
        "must name configured path, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H07:AC-1 SPEC-H07:AC-2
#[test]
fn atr_gate_chain_passes() {
    // AC-1: an ATR gate declared in docs/atrs is covered by a test and a task brief.
    let dir = temp_repo("atr-ok");
    atr_chain(&dir);
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok, "covered ATR gate chain must pass, log: {log}");
    assert!(
        log.is_empty(),
        "an ATR doc is not a test or spec, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H07:AC-2
#[test]
fn uncited_atr_gate_fails_uncovered() {
    // AC-2: a declared ATR gate with no test citation is HG-AC-UNCOVERED.
    let dir = temp_repo("atr-uncited");
    atr_chain(&dir);
    write(&dir, "tests/test_atr.rs", "// no citation\nfn probe() {}\n");
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "uncited ATR gate must fail");
    assert!(log.contains("HG-AC-UNCOVERED"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H07:AC-1
#[test]
fn spec_naming_missing_atr_fails_dangling() {
    // AC-1: an ATR id that resolves to no docs/atrs file is HG-DOC-DANGLING.
    let dir = temp_repo("atr-dangling");
    write(&dir, "VISION_AND_MVP.md", VISION);
    write(&dir, "docs/specs/SPEC-T.md", &atr_spec_doc("ATR-009"));
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(!ok, "dangling ATR must fail");
    assert!(log.contains("HG-DOC-DANGLING"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-9
#[test]
fn tsx_test_file_cites_ac() {
    // A *.test.tsx file is a test, so its runtime-built citation covers the spec AC.
    let dir = temp_repo("tsx-citation");
    write(&dir, "VISION_AND_MVP.md", VISION);
    write(
        &dir,
        "docs/specs/SPEC-H08.md",
        "---\ntype: Spec\nid: SPEC-H08\nhorizon: V1\nadrs: [ADR-T]\nacs:\n  AC-9: \"desc\"\n---\n\n# Spec\n",
    );
    write(&dir, "docs/adr/ADR-T-one.md", "# ADR\n");
    write(
        &dir,
        "docs/tasks/SPEC-H08/T07.md",
        "---\nspec: SPEC-H08\ntask: T07\nacs: [AC-9]\ntouch: [\"docs/specs/SPEC-H08.md\"]\n\
         tests_frozen: []\ndone_when: \"cargo test -p hkit-cli contract\"\n---\n\n# T07\n",
    );
    write(
        &dir,
        "web/src/app.test.tsx",
        &format!("// {}\n", cite("SPEC-H08", 9)),
    );
    commit_all(&dir);
    let (ok, log) = check_contract(&dir, &LayerInputs::default());
    assert!(ok, "tsx citation must cover AC-9, log: {log}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H28:AC-3
#[test]
fn red_gate_looks_up_every_spec_for_a_bare_task() {
    let dir = temp_repo("cross-spec");
    for (spec, frozen) in [("SPEC-A", "a_tests.rs"), ("SPEC-B", "b_tests.rs")] {
        write(
            &dir,
            &format!("docs/tasks/{spec}/T01.md"),
            &format!(
                "---\nspec: {spec}\ntask: T01\nacs: [AC-1]\ntouch: [\"docs/tasks/{spec}/T01.md\"]\n\
                 tests_frozen: [\"{frozen}\"]\ndone_when: \"true\"\n---\n\n# T01\n"
            ),
        );
        write(&dir, frozen, "fn probe() {}\n");
    }
    commit_all(&dir);
    write(&dir, "b_tests.rs", "fn probe() { /* staged */ }\n");
    git(&dir, &["add", "--", "b_tests.rs"]);

    assert!(red_commit_gate(&dir, "git commit -m 'test(T01): RED'"));
    assert!(red_commit_gate(
        &dir,
        "git commit -m 'test(SPEC-B T01): RED'"
    ));
    assert!(!red_commit_gate(
        &dir,
        "git commit -m 'test(SPEC-A T01): RED'"
    ));
    assert!(
        crate::hook_state::pre_receipt_gate(&dir, "git commit -m 'test(T01): RED'").is_none(),
        "RED commit must bypass the receipt gate"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn red_markers_come_from_the_pack_that_owns_the_extension() {
    use super::red_assertion_markers;
    use crate::verify::ActivePack;
    use hkit_core::OutcomeCounting;
    use std::collections::HashSet;

    let pack = |language: &str, ext: &str, markers: &[&str]| ActivePack {
        language: language.to_string(),
        extensions: HashSet::from([ext.to_string()]),
        verify_commands: vec!["true".to_string()],
        suppression_markers: vec!["noqa".to_string()],
        red_assertion_markers: markers.iter().map(|m| (*m).to_string()).collect(),
        manifests: Vec::new(),
        format_commands: Vec::new(),
        work_dir_manifests: Vec::new(),
        outcome_counting: OutcomeCounting::Parsed,
    };
    let packs = vec![
        pack("go", ".go", &["--- FAIL:"]),
        pack("ruby", ".rb", &["Failure:"]),
    ];
    assert_eq!(
        red_assertion_markers(&packs, "main_test.go"),
        vec!["--- FAIL:".to_string()]
    );
    assert_eq!(
        red_assertion_markers(&packs, "test/calc_test.rb"),
        vec!["Failure:".to_string()]
    );
    assert!(red_assertion_markers(&packs, "Makefile").is_empty());
}

// SPEC-H28:AC-5
#[test]
fn spec_scoped_red_subject_proves_red() {
    let (dir, base) = red_fixture(
        "red-spec-scoped",
        "T01",
        "sh -c 'echo AssertionError; exit 1'",
    );
    write(
        &dir,
        "tests/test_red.py",
        &format!("# {}\nassert False\n", cite("SPEC-T", 1)),
    );
    red_commit(&dir, &["tests/test_red.py"], "test(SPEC-T T01): RED");
    let (ok, log) = check_contract(&dir, &red_opts(&base, &dir, "T01"));
    assert!(ok, "spec-scoped RED must pass, log: {log}");
    assert!(!log.contains("HG-RED-UNPROVEN"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

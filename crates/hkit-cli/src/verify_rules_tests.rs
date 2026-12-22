use super::*;
use crate::post_quality::maybe_run_post_checks;
use std::fs;

#[test]
fn glob_semantics() {
    let cases = [
        ("src/a.rs", "src/*.rs", true),
        ("src/a/b.rs", "src/*.rs", false),
        ("src/a/b.rs", "src/**/*.rs", true),
        ("src/a.rs", "src/**/*.rs", true),
        ("./src/a.rs", "src/*.rs", true),
        (
            "src/copilot/ui/js/views/payouts.js",
            "src/copilot/ui/**",
            true,
        ),
        ("src/copilot/ui.js", "src/copilot/ui/**", false),
        ("harness.yaml", "harness.yaml", true),
        ("a/b/c.txt", "?/b/*.txt", true),
        ("ab/b/c.txt", "?/b/*.txt", false),
        ("crates/hkit-core/src/config.rs", "crates/**/*.rs", true),
    ];
    for (path, pattern, want) in cases {
        assert_eq!(
            path_matches_glob(path, pattern),
            want,
            "path={path} pattern={pattern}"
        );
    }
}

fn rule(paths: &[&str], run: &[&str]) -> PathCommandRule {
    PathCommandRule {
        paths: paths.iter().map(|s| (*s).to_string()).collect(),
        run: run.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[test]
fn selection_dedups_and_filters_by_changed_paths() {
    let rules = vec![
        rule(&["src/**/*.rs"], &["cargo test", "fmt"]),
        rule(&["tests/*.py"], &["cargo test", "pytest"]),
        rule(&["docs/**"], &["docs-check"]),
    ];
    let changed = vec!["src/lib.rs".to_string(), "tests/test_x.py".to_string()];
    assert_eq!(
        select_verify_rules(&rules, &changed, true),
        vec!["cargo test", "fmt", "pytest"]
    );
    assert_eq!(
        select_verify_rules(&rules, &[], false),
        vec!["cargo test", "fmt", "pytest", "docs-check"]
    );
}

#[test]
fn js_only_diff_runs_matching_python_rule_and_passes() {
    use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
    use crate::LayerArg;
    let dir = std::env::temp_dir().join(format!("hkit-rules-diff-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::create_dir_all(dir.join("src/copilot/ui/js/views"));
    // Python-only stack, but the diff touches only a JS file; the matching
    // verify_rules command must still run and yield a PASS receipt.
    let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo format ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
    let _ = fs::write(dir.join("packs/python.json"), pack);
    let _ = fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname='fixture'\nversion='0.1.0'\n",
    );
    let js = dir.join("src/copilot/ui/js/views/payouts.js");
    let _ = fs::write(&js, "export const x = 0;\n");
    let harness = "version: 1\nproject_name: rules-diff\nstacks: [python]\nverify_rules:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo 2 passed\"]\n";
    let _ = fs::write(dir.join("harness.yaml"), harness);
    // Make the JS file the only changed path in a real git repo.
    let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
    let _ = crate::run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "base",
        ],
    );
    let _ = fs::write(&js, "export const x = 1;\n");
    let opts = VerifyOptions {
        diff: true,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    assert_eq!(run_verify_with(opts, &dir), 0, "rules-only diff must pass");
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["verdict"], "PASS");
    assert_eq!(receipt["stacks_checked"][0], "python");
    assert_eq!(receipt["tests_passed"], 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn execute_rules_runs_command_and_counts_output() {
    let dir = std::env::temp_dir().join(format!("hkit-rules-exec-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let run = execute_rules(&dir, &["echo 3 passed, 0 failed"], |out| {
        crate::verify::count_test_outcomes(out, "failed")
    });
    assert!(run.ok);
    assert_eq!(run.passed, 3);
    assert_eq!(run.failed, 0);
    assert_eq!(run.commands, vec!["echo 3 passed, 0 failed"]);
    let bad = execute_rules(&dir, &["false"], |out| {
        crate::verify::count_test_outcomes(out, "failed")
    });
    assert!(!bad.ok);
    assert_eq!(bad.failed, 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn execute_rules_counts_exit_zero_without_counters_as_pass() {
    // `py_compile` / `node --check` / `hkit-verify-ui --offline` print no
    // pytest/cargo counters; an exit-0 rule must still count as one pass.
    let dir = std::env::temp_dir().join(format!("hkit-rules-zerocnt-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let run = execute_rules(
        &dir,
        &[
            "echo PASS [verify/2] ui ok",
            "printf 'ok\\n'",
            "echo 2 passed",
        ],
        |out| crate::verify::count_test_outcomes(out, "failed"),
    );
    assert!(run.ok);
    assert_eq!(run.passed, 4, "two counter-less passes + 2 parsed: {run:?}");
    assert_eq!(run.failed, 0);
    // A failing counter-less command still counts as failed, not passed.
    let bad = execute_rules(&dir, &["false"], |out| {
        crate::verify::count_test_outcomes(out, "failed")
    });
    assert!(!bad.ok);
    assert_eq!(bad.passed, 0);
    assert_eq!(bad.failed, 1);
    // Zero commands running at all keeps passed == 0 (fail-closed zero-tests).
    let none = execute_rules(&dir, &[], |out| {
        crate::verify::count_test_outcomes(out, "failed")
    });
    assert!(none.ok);
    assert_eq!(none.passed, 0);
    assert_eq!(none.failed, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rules_only_diff_with_counterless_pass_command_yields_pass_receipt() -> Result<(), String> {
    // LiveBench u1-style: verify_rules are `py_compile`/`hkit-verify-ui`, whose
    // output has no test counters; the receipt must still be PASS with
    // tests_passed >= 1 so `hook stop` does not hit HG-STOP-ZERO-TESTS.
    use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
    use crate::LayerArg;
    let dir = std::env::temp_dir().join(format!("hkit-rules-nocnt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::create_dir_all(dir.join("src/copilot/ui"));
    let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo format ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
    let _ = fs::write(dir.join("packs/python.json"), pack);
    let _ = fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname='fixture'\nversion='0.1.0'\n",
    );
    let js = dir.join("src/copilot/ui/app.js");
    let _ = fs::write(&js, "export const x = 0;\n");
    let harness = "version: 1\nproject_name: nocnt\nstacks: [python]\nverify_rules:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo PASS [verify/2] ui ok\"]\n";
    let _ = fs::write(dir.join("harness.yaml"), harness);
    // Keep derived state out of the working-tree hash, as the real repo does.
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
    let _ = crate::run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "base",
        ],
    );
    let _ = fs::write(&js, "export const x = 1;\n");
    let opts = VerifyOptions {
        diff: true,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    assert_eq!(
        run_verify_with(opts, &dir),
        0,
        "counter-less passing rule must PASS"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["verdict"], "PASS");
    assert!(
        receipt["tests_passed"].as_u64().unwrap_or(0) >= 1,
        "tests_passed must be >= 1: {receipt}"
    );
    assert!(
        receipt["tests_run"].as_u64().unwrap_or(0) >= 1,
        "tests_run must be >= 1: {receipt}"
    );
    assert_eq!(receipt["tests_failed"], 0);
    // The same receipt must satisfy the Stop gate (`hook stop`) without
    // HG-STOP-ZERO-TESTS / HG-STOP-VERDICT-FAIL.
    let r: hkit_core::EvidenceReceipt =
        serde_json::from_value(receipt.clone()).map_err(|e| e.to_string())?;
    let tree = crate::hook_state::compute_working_tree_hash(&dir);
    let gate = hkit_core::evaluate_stop_gate(Some(&r), &tree, 3600, r.epoch_secs);
    assert_eq!(
        gate.decision,
        hkit_core::Decision::Allow,
        "stop gate must allow a rules-only PASS receipt: {} ({})",
        gate.rule_id,
        gate.reason
    );
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn post_checks_run_on_edit_truncate_and_debounce_by_hash() {
    let dir = std::env::temp_dir().join(format!("hkit-postchk-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src/copilot/ui"));
    let target = dir.join("src/copilot/ui/app.js");
    let _ = fs::write(&target, "const bad = 1;\n");
    let harness = "version: 1\nproject_name: pc\npost_checks:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo line1 && echo line2 && false\"]\n";
    let _ = fs::write(dir.join("harness.yaml"), harness);
    let read_payload = serde_json::json!({"tool_name": "read", "tool_input": {"filePath": "src/copilot/ui/app.js"}});
    assert!(maybe_run_post_checks(&dir, Some(&read_payload)).is_none());

    let edit_payload = serde_json::json!({"tool_name": "edit", "tool_input": {"filePath": "src/copilot/ui/app.js"}});
    let first = maybe_run_post_checks(&dir, Some(&edit_payload));
    assert!(
        first.is_some(),
        "failing post_check must emit advisory context"
    );
    let msg = first.unwrap_or_default();
    assert!(msg.starts_with("[hkit post-check]"), "{msg}");
    assert!(msg.len() <= 600);
    // Same content hash is debounced on immediate retry.
    assert!(maybe_run_post_checks(&dir, Some(&edit_payload)).is_none());
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-4 - diff selection comes from pack manifests and extensions.
#[test]
fn h44_diff_filter_follows_pack_manifests_and_extensions() {
    let dir = std::env::temp_dir().join(format!("hkit-rules-h44-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("packs"));
    let go = r##"{"language":"go","extensions":[".go"],"manifests":["go.mod"],"verify_commands":["go test ./..."],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
    let _ = fs::write(dir.join("packs/go.json"), go);
    let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
    let _ = crate::run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "base",
        ],
    );
    let packs = crate::verify::load_active_packs(&dir).unwrap_or_default();
    let stacks = vec!["rust".to_string(), "python".to_string(), "go".to_string()];
    let cases: [(&str, &[&str]); 5] = [
        ("Cargo.toml", &["rust"]),
        ("pyproject.toml", &["python"]),
        ("go.mod", &["go"]),
        ("main.go", &["go"]),
        ("schemas/x.json", &["rust", "python", "go"]),
    ];
    for (path, want) in cases {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&full, "x\n");
        assert_eq!(
            filter_stacks_for_diff(&dir, &stacks, &packs),
            want.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
            "{path}"
        );
        let _ = fs::remove_file(&full);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nested_verify_guard_uses_injected_probe() {
    let watched = SEATBELT_DEPENDENT_FILES[3].to_string();
    let changed = vec![watched.clone(), "docs/notes.md".to_string()];
    assert!(nested_verify_changed(&changed, Some(true)));
    assert!(!nested_verify_changed(&changed, Some(false)));
    assert!(!nested_verify_changed(&changed, None));
    assert!(!nested_verify_changed(
        &["docs/notes.md".to_string()],
        Some(true)
    ));
    assert!(nested_verify_changed(&[format!("./{watched}")], Some(true)));
    assert_eq!(SEATBELT_DEPENDENT_FILES.len(), 10);
    for jail_path in [
        "data-ml/src/hkit_data/reporting.py",
        "data-ml/tests/test_wave7.py",
    ] {
        assert!(nested_verify_changed(&[jail_path.to_string()], Some(true)));
    }
}

#[test]
fn changed_paths_include_branch_committed_seatbelt_files() {
    let dir = std::env::temp_dir().join(format!("hkit-rules-branch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let git = |args: &[&str]| run_cmd_in(&dir, "git", args);
    let commit = |msg: &str| {
        git(&[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            msg,
        ])
    };
    let watched = SEATBELT_DEPENDENT_FILES[3]; // crates/hkit-cli/src/bronze_os.rs
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = git(&["init", "-q"]);
    let _ = git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("base").0);
    let _ = git(&["checkout", "-q", "-b", "work"]);
    let _ = fs::write(&watched_abs, "changed on branch\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("branch").0);
    // Clean tree: uncommitted paths are empty, the committed diff is not.
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(changed.iter().any(|p| p == watched), "{changed:?}");
    assert!(nested_verify_changed(&changed, Some(true)));
    assert!(!nested_verify_changed(&changed, Some(false)));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H50:AC-1
#[test]
fn h50_diff_base_resolves_worktree_base_then_main_then_origin_main() {
    let dir = std::env::temp_dir().join(format!("hkit-h50-diff-base-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let git = |args: &[&str]| {
        let (ok, out) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {:?} failed: {}", args, out);
        out
    };
    let commit = |msg: &str| {
        git(&[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            msg,
        ])
    };
    let watched = "adapters/agent_shim.ts";
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Init repo with main branch
    git(&["init", "-q"]);
    git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    git(&["add", "-A"]);
    commit("base on main");
    // Create parent branch p that commits the watched file
    git(&["checkout", "-q", "-b", "p"]);
    let _ = fs::write(&watched_abs, "changed on p\n");
    git(&["add", "-A"]);
    commit("commit on p");
    let p_tip = git(&["rev-parse", "HEAD"]).trim().to_string();
    // Create worker branch w from p, set branch.w.base = refs/heads/p
    git(&["checkout", "-q", "-b", "w"]);
    git(&["config", "branch.w.base", "refs/heads/p"]);
    // diff_base should return p's tip OID
    let base = diff_base(&dir).unwrap_or_default();
    assert!(!base.is_empty(), "diff_base should resolve to p's tip");
    assert_eq!(base, p_tip, "diff_base should equal p's tip OID");
    // On clean w, the set should NOT contain the watched file (base is p)
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        !changed.iter().any(|p| p == watched),
        "clean w should exclude watched: {changed:?}"
    );
    assert!(
        !changed.iter().any(|p| p == "docs/worker.md"),
        "clean w should exclude docs/worker.md: {changed:?}"
    );
    // Commit docs/worker.md on w and assert the set contains it
    let worker_doc = dir.join("docs/worker.md");
    let _ = fs::create_dir_all(
        worker_doc
            .parent()
            .unwrap_or_else(|| std::path::Path::new("")),
    );
    let _ = fs::write(&worker_doc, "worker doc\n");
    git(&["add", "-A"]);
    commit("add worker doc");
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == "docs/worker.md"),
        "committed docs/worker.md should be included: {changed:?}"
    );
    assert!(
        !changed.iter().any(|p| p == watched),
        "adapters/agent_shim.ts should still be excluded: {changed:?}"
    );
    // Unset base -> falls back to main, so watched file IS included
    git(&["config", "--unset", "branch.w.base"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "without base config, falls back to main: {changed:?}"
    );
    // Set base to missing ref -> falls back to main
    git(&["config", "branch.w.base", "refs/heads/missing"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "missing base ref falls back to main: {changed:?}"
    );
    // Create origin/main and delete main -> falls back to origin/main
    let main_oid = git(&["rev-parse", "main"]).trim().to_string();
    git(&["branch", "-m", "main", "old-main"]);
    git(&["branch", "-m", "old-main", "main"]);
    git(&["update-ref", "refs/remotes/origin/main", &main_oid]);
    git(&["branch", "-D", "main"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "falls back to origin/main: {changed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H50:AC-2 - nested_verify_changed is false on clean worker branch, true after edit.
#[test]
fn h50_nested_verify_gate_respects_worktree_base() {
    let dir = std::env::temp_dir().join(format!("hkit-h50-nested-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let git = |args: &[&str]| {
        let (ok, out) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {:?} failed: {}", args, out);
        out
    };
    let commit = |msg: &str| {
        git(&[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            msg,
        ])
    };
    let watched = "adapters/agent_shim.ts";
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Init repo with main branch
    git(&["init", "-q"]);
    git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    git(&["add", "-A"]);
    commit("base on main");
    // Create parent branch p that commits the watched file
    git(&["checkout", "-q", "-b", "p"]);
    let _ = fs::write(&watched_abs, "changed on p\n");
    git(&["add", "-A"]);
    commit("commit on p");
    // Create worker branch w from p, set branch.w.base = refs/heads/p
    git(&["checkout", "-q", "-b", "w"]);
    git(&["config", "branch.w.base", "refs/heads/p"]);
    // Clean w with base set: nested_verify_changed should be false
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        !nested_verify_changed(&changed, Some(true)),
        "clean w with base set should not trigger nested verify: {changed:?}"
    );
    // Unset base -> falls back to main, nested_verify_changed should be true
    git(&["config", "--unset", "branch.w.base"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        nested_verify_changed(&changed, Some(true)),
        "clean w with base unset should trigger nested verify: {changed:?}"
    );
    // Restore base
    git(&["config", "branch.w.base", "refs/heads/p"]);
    // Edit watched file (uncommitted) -> nested_verify_changed should be true
    let _ = fs::write(&watched_abs, "edited on w\n");
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        nested_verify_changed(&changed, Some(true)),
        "uncommitted edit on w should trigger nested verify: {changed:?}"
    );
    // Commit the edit on w, clean tree -> nested_verify_changed should be true
    git(&["add", "-A"]);
    commit("edit on w");
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        nested_verify_changed(&changed, Some(true)),
        "committed edit on w with clean tree should trigger nested verify: {changed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// Regression tests for flag injection and invalid base refs
#[test]
fn h50_regress_invalid_base_refs_fall_back_to_main() {
    let dir = std::env::temp_dir().join(format!("hkit-h50-regress-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let git = |args: &[&str]| {
        let (ok, out) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {:?} failed: {}", args, out);
        out
    };
    let commit = |msg: &str| {
        git(&[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            msg,
        ])
    };
    let watched = "adapters/agent_shim.ts";
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Init repo with main branch
    git(&["init", "-q"]);
    git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    git(&["add", "-A"]);
    commit("base on main");
    // Create parent branch p that commits the watched file
    git(&["checkout", "-q", "-b", "p"]);
    let _ = fs::write(&watched_abs, "changed on p\n");
    git(&["add", "-A"]);
    commit("commit on p");
    // Create worker branch w from p
    git(&["checkout", "-q", "-b", "w"]);
    // Test 1a: real flag-injection via tag refs/tags/--output=<path>
    // Create a tag whose name looks like a flag, and set branch.w.base to it.
    let out = dir.join("injected.txt");
    let v = format!("--output={}", out.display());
    let (ok, tag_out) = run_cmd_in(
        &dir,
        "git",
        &["update-ref", &format!("refs/tags/{v}"), "HEAD"],
    );
    if !ok {
        eprintln!("git update-ref refs/tags/{v} HEAD failed: {}", tag_out);
    }
    assert!(ok, "git update-ref refs/tags/--output=... must succeed");
    git(&["config", "branch.w.base", &v]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "tag --output= must fall back to main: {changed:?}"
    );
    assert!(!out.exists(), "--output= tag must not create file");
    // Test 1b: real flag-injection via branch refs/heads/--output=<path>
    // Create a branch literally named with the flag, pointing to main tip.
    let out2 = dir.join("injected2.txt");
    let b = format!("--output={}", out2.display());
    let (ok, br_out) = run_cmd_in(
        &dir,
        "git",
        &["update-ref", &format!("refs/heads/{b}"), "main"],
    );
    if !ok {
        eprintln!("git update-ref refs/heads/{b} main failed: {}", br_out);
    }
    assert!(
        ok,
        "git update-ref refs/heads/--output=... main must succeed"
    );
    git(&["config", "branch.w.base", &format!("refs/heads/{b}")]);
    // This branch passes validation (refs/heads/ prefix) and resolves to main tip.
    // Since p's commit is after main, the merge base is main tip, so the set INCLUDES adapters/agent_shim.ts.
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "refs/heads/--output= must include watched (main tip merge base): {changed:?}"
    );
    // diff_base should resolve to main tip OID
    let main_tip = git(&["rev-parse", "main"]).trim().to_string();
    let base_oid = diff_base(&dir).unwrap_or_default();
    assert_eq!(base_oid, main_tip, "diff_base must equal main tip OID");
    assert!(!out2.exists(), "--output= branch must not create file");
    // Test 2: branch.w.base = HEAD
    git(&["config", "branch.w.base", "HEAD"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "HEAD should fall back to main: {changed:?}"
    );
    // Test 3: branch.w.base = refs/heads/w (self-reference)
    git(&["config", "branch.w.base", "refs/heads/w"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "self-ref should fall back to main: {changed:?}"
    );
    // Test 4: branch.w.base = HEAD^{tree} (non-commit object)
    git(&["config", "branch.w.base", "HEAD^{tree}"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "HEAD^{{tree}} should fall back to main: {changed:?}"
    );
    // Test 5: orphan commit as base
    let orphan_dir = dir.join("orphan");
    let _ = fs::create_dir_all(&orphan_dir);
    let (ok, _) = run_cmd_in(&orphan_dir, "git", &["init", "-q"]);
    assert!(ok);
    let orphan_file = orphan_dir.join("orphan.txt");
    let _ = fs::write(&orphan_file, "orphan\n");
    let (ok, _) = run_cmd_in(&orphan_dir, "git", &["add", "-A"]);
    assert!(ok);
    let (ok, _) = run_cmd_in(
        &orphan_dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "orphan",
        ],
    );
    assert!(ok);
    let (ok, orphan_oid) = run_cmd_in(&orphan_dir, "git", &["rev-parse", "HEAD"]);
    assert!(ok);
    let orphan_oid = orphan_oid.trim();
    git(&[
        "fetch",
        orphan_dir.to_str().unwrap_or(""),
        &format!("{orphan_oid}:refs/heads/orphan-base"),
    ]);
    git(&["config", "branch.w.base", "refs/heads/orphan-base"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "orphan commit should fall back to main: {changed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&orphan_dir);
}

// SPEC-H51:AC-1 — unit tests for rule_outcome_counts helper
#[test]
fn rule_outcome_counts_helper_branches() {
    // Branch 1: !ok && passed == 0 && failed == 0 -> add 1 failure
    assert_eq!(rule_outcome_counts(false, (0, 0), false, 0, 0, 2), (0, 1));
    assert_eq!(rule_outcome_counts(true, (5, 0), false, 0, 0, 3), (0, 1));

    // Branch 2: ok && stackless && passed == 0 && failed == 0 && counted_so_far == (0, 0) && n_cmds > 0 -> add n_cmds passes
    assert_eq!(rule_outcome_counts(true, (0, 0), true, 0, 0, 2), (2, 0));
    // Real counters from execute_rules should be preserved (not replaced by n_cmds)
    assert_eq!(rule_outcome_counts(true, (0, 0), true, 5, 0, 3), (5, 0));
    assert_eq!(rule_outcome_counts(true, (0, 0), true, 5, 0, 1), (5, 0));
    // Not stackless -> use passed/failed unchanged
    assert_eq!(rule_outcome_counts(false, (0, 0), true, 0, 0, 2), (0, 0));
    // Already counted something -> use passed/failed unchanged
    assert_eq!(rule_outcome_counts(true, (1, 0), true, 0, 0, 2), (0, 0));
    // n_cmds == 0 -> use passed/failed unchanged
    assert_eq!(rule_outcome_counts(true, (0, 0), true, 0, 0, 0), (0, 0));

    // Branch 3: otherwise -> use passed/failed unchanged
    assert_eq!(rule_outcome_counts(false, (0, 0), true, 3, 1, 2), (3, 1));
    assert_eq!(rule_outcome_counts(true, (5, 0), true, 2, 0, 3), (2, 0));
    assert_eq!(rule_outcome_counts(false, (0, 0), false, 2, 1, 3), (2, 1));
}

// SPEC-H51:AC-1 — stackless verify_rules with passing commands yield PASS receipt
#[test]
fn h51_stackless_rules_pass_commands_yield_pass_receipt() -> Result<(), String> {
    use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
    use crate::LayerArg;
    let dir = std::env::temp_dir().join(format!("hkit-h51-stackless-pass-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    // Only app.js, no language pack for JS -> no stacks detected
    let _ = fs::write(dir.join("app.js"), "export const x = 1;\n");
    let harness = "version: 1\nproject_name: ui-stackless\nverify_rules:\n  - paths: [\"*.js\"]\n    run: [\"true\", \"echo ok\"]\n";
    let _ = fs::write(dir.join("harness.yaml"), harness);
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    let git = |args: &[&str]| {
        let (ok, out) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {:?} failed: {}", args, out);
        out
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.email=a@b.c",
        "-c",
        "user.name=t",
        "commit",
        "-qm",
        "base",
    ]);
    let opts = VerifyOptions {
        diff: false,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    assert_eq!(
        run_verify_with(opts, &dir),
        0,
        "stackless passing rules must exit 0"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(
        receipt["verdict"], "PASS",
        "verdict must be PASS: {receipt}"
    );
    assert_eq!(
        receipt["tests_passed"].as_u64().unwrap_or(0),
        2,
        "tests_passed must be 2: {receipt}"
    );
    assert_eq!(receipt["tests_failed"], 0);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

// SPEC-H51:AC-1 — stackless verify_rules with failing command yields FAIL receipt
#[test]
fn h51_stackless_rules_fail_command_yields_fail_receipt() -> Result<(), String> {
    use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
    use crate::LayerArg;
    let dir = std::env::temp_dir().join(format!("hkit-h51-stackless-fail-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("app.js"), "export const x = 1;\n");
    let harness = "version: 1\nproject_name: ui-stackless\nverify_rules:\n  - paths: [\"*.js\"]\n    run: [\"false\"]\n";
    let _ = fs::write(dir.join("harness.yaml"), harness);
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    let git = |args: &[&str]| {
        let (ok, out) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {:?} failed: {}", args, out);
        out
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.email=a@b.c",
        "-c",
        "user.name=t",
        "commit",
        "-qm",
        "base",
    ]);
    let opts = VerifyOptions {
        diff: false,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    let exit = run_verify_with(opts, &dir);
    assert_ne!(exit, 0, "stackless failing rule must exit non-zero");
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(
        receipt["verdict"], "FAIL",
        "verdict must be FAIL: {receipt}"
    );
    assert!(
        receipt["tests_failed"].as_u64().unwrap_or(0) >= 1,
        "tests_failed must be >= 1: {receipt}"
    );
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

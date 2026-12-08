use super::*;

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

// SPEC-H50:AC-1 - diff_base resolves worktree base, then main, then origin/main.
#[test]
fn h50_diff_base_resolves_worktree_base_then_main_then_origin_main() {
    let dir = std::env::temp_dir().join(format!("hkit-h50-diff-base-{}", std::process::id()));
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
    let watched = "adapters/agent_shim.ts";
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Init repo with main branch
    let _ = git(&["init", "-q"]);
    let _ = git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("base on main").0);
    // Create parent branch p that commits the watched file
    let _ = git(&["checkout", "-q", "-b", "p"]);
    let _ = fs::write(&watched_abs, "changed on p\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("commit on p").0);
    // Create worker branch w from p, set branch.w.base = refs/heads/p
    let _ = git(&["checkout", "-q", "-b", "w"]);
    let _ = git(&["config", "branch.w.base", "refs/heads/p"]);
    // On clean w, the set should NOT contain the watched file (base is p)
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        !changed.iter().any(|p| p == watched),
        "clean w should exclude watched: {changed:?}"
    );
    // Unset base -> falls back to main, so watched file IS included
    let _ = git(&["config", "--unset", "branch.w.base"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "without base config, falls back to main: {changed:?}"
    );
    // Set base to missing ref -> falls back to main
    let _ = git(&["config", "branch.w.base", "refs/heads/missing"]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "missing base ref falls back to main: {changed:?}"
    );
    // Restore correct base
    let _ = git(&["config", "branch.w.base", "refs/heads/p"]);
    // Detached HEAD at w's tip -> falls back to main
    let (ok, head) = run_cmd_in(&dir, "git", &["rev-parse", "HEAD"]);
    assert!(ok);
    let _ = git(&["checkout", "--detach", head.trim()]);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "detached HEAD falls back to main: {changed:?}"
    );
    // Back on w with base restored
    let _ = git(&["checkout", "-q", "w"]);
    // Edit watched file (uncommitted) -> included
    let _ = fs::write(&watched_abs, "edited on w\n");
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "uncommitted edit on w includes watched: {changed:?}"
    );
    // Commit the edit on w -> included
    let _ = git(&["add", "-A"]);
    assert!(commit("edit on w").0);
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        changed.iter().any(|p| p == watched),
        "committed edit on w includes watched: {changed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H50:AC-2 - nested_verify_changed is false on clean worker branch, true after edit.
#[test]
fn h50_nested_verify_gate_respects_worktree_base() {
    let dir = std::env::temp_dir().join(format!("hkit-h50-nested-{}", std::process::id()));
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
    let watched = "adapters/agent_shim.ts";
    let watched_abs = dir.join(watched);
    if let Some(parent) = watched_abs.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Init repo with main branch
    let _ = git(&["init", "-q"]);
    let _ = git(&["checkout", "-q", "-b", "main"]);
    let _ = fs::write(&watched_abs, "base\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("base on main").0);
    // Create parent branch p that commits the watched file
    let _ = git(&["checkout", "-q", "-b", "p"]);
    let _ = fs::write(&watched_abs, "changed on p\n");
    let _ = git(&["add", "-A"]);
    assert!(commit("commit on p").0);
    // Create worker branch w from p, set branch.w.base = refs/heads/p
    let _ = git(&["checkout", "-q", "-b", "w"]);
    let _ = git(&["config", "branch.w.base", "refs/heads/p"]);
    // Clean w: nested_verify_changed should be false
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        !nested_verify_changed(&changed, Some(true)),
        "clean w should not trigger nested verify: {changed:?}"
    );
    // Edit watched file on w -> nested_verify_changed should be true
    let _ = fs::write(&watched_abs, "edited on w\n");
    let changed = changed_paths_with_branch_commits(&dir);
    assert!(
        nested_verify_changed(&changed, Some(true)),
        "edit on w should trigger nested verify: {changed:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

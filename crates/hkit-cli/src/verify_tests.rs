use super::*;
use crate::verify_span::emit_verify_span;
use crate::LayerArg;
use hkit_core::is_test_path;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-verify-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn ratchet_options() -> VerifyOptions {
    VerifyOptions {
        diff: false,
        force: false,
        ratchet: true,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    }
}

fn forced_ratchet_options() -> VerifyOptions {
    VerifyOptions {
        force: true,
        ..ratchet_options()
    }
}

// SPEC-H08:AC-9 — one predicate for built-in roots, configured roots and the contract.
#[test]
fn test_is_test_path_shared_predicate_table() {
    let cases = [
        ("web/src/app.test.tsx", true),
        ("web/src/a.spec.js", true),
        ("src/__tests__/x.ts", true),
        ("etl/x_test.py", true),
        ("crates/hkit-cli/src/verify_tests.rs", true),
        ("tests/unit/test_routing.py", true),
        ("altpay/test_client.py", true),
        ("etl/data_tests.rs", true),
        ("web/src/a.spec.tsx", true),
        ("web/src/b.test.jsx", true),
        ("web/src/c.spec.ts", true),
        ("src/testing.py", false),
        ("web/src/attest.ts", false),
        ("src/contest.ts", false),
        ("src/testing_test.ts", false),
    ];
    for (rel, expected) in cases {
        assert_eq!(is_test_path(rel), expected, "is_test_path({rel})");
    }
}

#[test]
fn test_slop_scan_scope_excludes_tests_and_bronze_adjacent_trees() {
    let dir = temp_dir("slop-scope-builtin");
    let repo = &dir;
    // Create builtin directories so the flat-root fallback does not activate.
    for d in [
        "crates/hkit-cli/src",
        "data-ml/src/hkit_data",
        "adapters",
        "src/copilot",
        "harness/scripts",
        "tests/unit",
        "data-ml/tests",
        "harness/tests",
        "docs/reports",
    ] {
        let _ = fs::create_dir_all(repo.join(d));
    }
    let _ = fs::write(
        repo.join("harness/eval.py"),
        "print('eval')
",
    );
    let builtin_roots: &[String] = &[];
    let builtin = [
        ("crates/hkit-cli/src/main.rs", true),
        ("data-ml/src/hkit_data/medallion.py", true),
        ("adapters/pi_extension.ts", true),
        ("src/copilot/app.py", true),
        ("harness/scripts/orchestrate.py", true),
        ("tests/unit/test_routing.py", false),
        ("tests/integration/test_focused_workspace.py", false),
        ("data-ml/tests/test_medallion.py", false),
        ("harness/tests/test_orchestrate.py", false),
        ("docs/reports/findings.md", false),
        ("harness/eval.py", true),
    ];
    for (p, expected) in builtin {
        assert_eq!(
            is_slop_scan_path(repo, &repo.join(p), builtin_roots),
            expected,
            "built-in roots: {p}"
        );
    }

    let configured_roots = [
        "altpay".to_string(),
        "common".to_string(),
        "etl".to_string(),
        "src".to_string(),
        "scripts".to_string(),
        "web/src".to_string(),
    ];
    let configured = [
        ("altpay/client.py", true),
        ("etl/stages.py", true),
        ("web/src/app.ts", true),
        ("web/e2e/x.spec.ts", false),
        ("tests/unit/test_x.py", false),
        ("altpay/tests/test_y.py", false),
        ("crates/hkit-cli/src/main.rs", false),
        ("web/srcx/app.ts", false),
    ];
    for (p, expected) in configured {
        assert_eq!(
            is_slop_scan_path(repo, &repo.join(p), &configured_roots),
            expected,
            "configured roots: {p}"
        );
    }
}

// SPEC-H07:AC-5
#[test]
fn test_configured_scan_roots_count_comment_slop() {
    let dir = temp_dir("scan-roots");
    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: rooted\nslop_budget:\n  scan_roots: [altpay]\n",
    );
    write_file(
        &dir,
        "altpay/x.py",
        "# ========================================\nx = 1\n",
    );
    write_file(
        &dir,
        "web/e2e/x.ts",
        "// ========================================\nexport const x = 1;\n",
    );
    let metrics = collect_slop_metrics(&dir, &[]);
    assert_eq!(
        metrics.comment_slop, 1,
        "only the configured root contributes comment slop"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_ratchet_baseline_migration_and_second_run_denies_regression() {
    let dir = temp_dir("ratchet");
    // Pack emits one synthetic passing test and self-identifies as formatting
    // so the CLI skips an unrelated `cargo fmt` check in this temp repo.
    let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/rust.json"), pack);
    let _ = fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");

    assert_eq!(
        run_verify_with(ratchet_options(), &dir),
        0,
        "first run must establish a passing v2 baseline"
    );
    let raw = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default();
    let baseline: SlopMetrics = serde_json::from_str(&raw).unwrap_or_default();
    assert_eq!(baseline.metrics_version, SLOP_METRICS_VERSION);
    let baseline_function_lines = baseline.max_function_lines;

    // Plant a function far larger than the ratified baseline.
    let mut giant = String::from("fn giant() {\n");
    for _ in 0..(baseline_function_lines + 60) {
        giant.push_str("    let value = 1;\n");
    }
    giant.push_str("}\n");
    let _ = fs::write(dir.join("src/main.rs"), giant);
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        1,
        "second run with a giant function must exit 1 (fail-closed)"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["verdict"], "FAIL");
    assert_eq!(receipt["ratchet_status"], "FAIL");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_ratchet_stale_tree_rebases_without_regression_and_denies_with_regression() {
    let dir = temp_dir("ratchet-rebase");
    let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/rust.json"), pack);
    let _ = fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");
    assert_eq!(run_verify_with(ratchet_options(), &dir), 0);
    let original: SlopMetrics = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert!(!original.tree_hash.is_empty());

    // Stale tree, no metric regression (new file shorter than the max file):
    // the baseline must re-ratify automatically instead of silently aging.
    let _ = fs::write(dir.join("src/lib.rs"), "fn helper() {\n    let y = 2;\n}\n");
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        0,
        "stale tree without regression must rebase (exit 0)"
    );
    let rebased: SlopMetrics = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_ne!(rebased.tree_hash, original.tree_hash);

    // Regression dominates staleness: exceed the baseline file-lines budget.
    let mut giant = String::from("fn giant() {\n");
    for _ in 0..(rebased.max_file_lines + 60) {
        giant.push_str("    let value = 1;\n");
    }
    giant.push_str("}\n");
    let _ = fs::write(dir.join("src/main.rs"), giant);
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        1,
        "stale tree WITH regression must still deny (fail-closed)"
    );
    let raw = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default();
    let denied: SlopMetrics = serde_json::from_str(&raw).unwrap_or_default();
    assert_eq!(denied.max_file_lines, rebased.max_file_lines);
    assert_eq!(denied.tree_hash, rebased.tree_hash);
    assert_eq!(
        run_verify_with(ratchet_options(), &dir),
        1,
        "deny must persist on rerun"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H45:AC-1
// SPEC-H45:AC-2
#[test]
fn test_ratchet_harness_scope_file_lines_cap() {
    let dir = temp_dir("ratchet-harness");
    // Pack for Python with a permissive verify command so the CLI doesn't
    // require a real test suite in the temp repo.
    let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/python.json"), pack);
    let _ = fs::write(
        dir.join("pyproject.toml"),
        "[project]
name='fixture'
version='0.1.0'
",
    );
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);

    // Create a minimal harness file under the 750-line cap to establish baseline.
    let baseline_harness = "x = 1
"
    .repeat(10);
    write_file(&dir, "harness/x.py", &baseline_harness);
    write_file(
        &dir,
        "harness/tests/test_x.py",
        "def test_x():
    assert True
",
    );
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "init"]);

    assert_eq!(
        run_verify_with(ratchet_options(), &dir),
        0,
        "first run must establish a passing v2 baseline with harness/ in scope"
    );

    // Now write a harness file with 751 lines (exceeds the 750 hard cap).
    let giant_harness = "x = 1
"
    .repeat(751);
    write_file(&dir, "harness/x.py", &giant_harness);
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        1,
        "harness/x.py with 751 lines must fail with HG-RATCHET-FILE-LINES"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["verdict"], "FAIL");
    assert_eq!(receipt["ratchet_status"], "FAIL");

    // A test file under harness/tests/ with 751 lines must NOT fail (tests excluded).
    write_file(&dir, "harness/x.py", &baseline_harness);
    let giant_test = "def test_x():
    assert True
"
    .repeat(300); // well over 750 lines
    write_file(&dir, "harness/tests/test_x.py", &giant_test);
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        0,
        "harness/tests/test_x.py with 751 lines must pass (tests excluded)"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn git(dir: &Path, args: &[&str]) {
    let _ = crate::run_cmd_in(dir, "git", args);
}

fn write_file(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

// No language manifest: stack detection stays empty, exercising the no-stack path.
fn contract_only_repo(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);
    write_file(
        &dir,
        "VISION_AND_MVP.md",
        "| Horizon | What Exists |\n| :--- | :--- |\n| **MVP-0** | first |\n| **V1** | second |\n",
    );
    write_file(
        &dir,
        "docs/specs/SPEC-T.md",
        "---\ntype: Spec\nid: SPEC-T\nhorizon: V1\nadrs: [ADR-T]\nacs:\n  AC-1: \"desc\"\n---\n\n# Spec\n",
    );
    write_file(&dir, "docs/adr/ADR-T-one.md", "# ADR\n");
    write_file(
        &dir,
        "docs/tasks/SPEC-T/T01.md",
        "---\nspec: SPEC-T\ntask: T01\nacs: [AC-1]\ntouch: [\"docs/specs/SPEC-T.md\"]\ntests_frozen: []\ndone_when: \"cargo test -p hkit-cli verify\"\n---\n\n# T01\n",
    );
    write_file(
        &dir,
        "tests/test_chain.rs",
        &format!("// {}:AC-{}\nfn probe() {{}}\n", "SPEC-T", 1),
    );
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "init"]);
    dir
}

fn contract_options(layer: LayerArg) -> VerifyOptions {
    VerifyOptions {
        diff: false,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer,
        layers: LayerInputs::default(),
    }
}

#[test]
fn test_verify_contract_layer_runs_without_code_stack() {
    // SPEC-H06:AC-6 — contract bypasses no-stack and records layers_checked=[contract].
    let dir = contract_only_repo("contract-stackless");
    assert_eq!(
        run_verify_with(contract_options(LayerArg::Contract), &dir),
        0,
        "contract layer must pass with no code stack"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["layers_checked"], serde_json::json!(["contract"]));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_verify_all_layer_fails_closed_without_code_stack() {
    // SPEC-H06:AC-6 — only contract and cli with --cli-spec bypass; all stays fail-closed.
    let dir = contract_only_repo("all-stackless");
    assert_eq!(
        run_verify_with(contract_options(LayerArg::All), &dir),
        1,
        "all layer must still fail closed with no code stack"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_verify_all_adopts_contract_only_when_task_briefs_exist() {
    // SPEC-H06:AC-1 — task briefs opt a repo into the contract layer under `all`.
    let dir = temp_dir("all-contract-adoption");
    let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/rust.json"), pack);
    write_file(
        &dir,
        "Cargo.toml",
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    write_file(&dir, "src/main.rs", "fn main() {\n    let x = 1;\n}\n");
    write_file(
        &dir,
        "VISION_AND_MVP.md",
        "| Horizon | What Exists |\n| :--- | :--- |\n| **V1** | second |\n",
    );
    write_file(
        &dir,
        "docs/specs/SPEC-X.md",
        "---\ntype: Spec\nid: SPEC-X\nhorizon: V1\nadrs: [ADR-MISSING]\nacs:\n  AC-1: \"desc\"\n---\n\n# Spec\n",
    );
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "-A"]);
    assert_eq!(run_verify_with(contract_options(LayerArg::All), &dir), 0);
    let _ = fs::create_dir_all(dir.join("docs/tasks"));
    assert_eq!(run_verify_with(contract_options(LayerArg::All), &dir), 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H06:AC-11, SPEC-H06:AC-12
#[test]
fn test_comment_slop_increase_denies_ratchet() {
    let dir = temp_dir("ratchet-comment-slop");
    let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/rust.json"), pack);
    let _ = fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    let source = "fn main() {\n    let x = 1;\n}\n";
    write_file(&dir, "src/main.rs", source);
    assert_eq!(run_verify_with(ratchet_options(), &dir), 0);
    let baseline_path = dir.join(".storage/slop-baseline.json");
    let baseline_raw = fs::read_to_string(&baseline_path).unwrap_or_default();
    let baseline: SlopMetrics = serde_json::from_str(&baseline_raw).unwrap_or_default();
    assert_eq!(baseline.comment_slop, 0);

    write_file(
        &dir,
        "src/main.rs",
        "// ========================================\nfn main() {\n    let x = 1;\n}\n",
    );
    assert_eq!(
        run_verify_with(forced_ratchet_options(), &dir),
        1,
        "one added slop comment must fail the ratchet"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["ratchet_status"], "FAIL");

    let _ = fs::write(&baseline_path, &baseline_raw);
    write_file(&dir, "src/main.rs", source);
    assert_eq!(
        run_verify_with(ratchet_options(), &dir),
        0,
        "the same repo without the new comment must pass"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn scope_repository(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
    write_file(&dir, "packs/rust.json", pack);
    write_file(
        &dir,
        "Cargo.toml",
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: scope-fixture\nslop_budget:\n  scan_roots: [a]\n",
    );
    write_file(&dir, "a/x.rs", "fn main() {\n    let x = 1;\n}\n");
    dir
}

fn scope_baseline(dir: &Path) -> SlopMetrics {
    let raw = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

fn scoped_packs(dir: &Path) -> Vec<ActivePack> {
    load_active_packs(dir).unwrap_or_default()
}

// SPEC-H08:AC-8 — a scope change re-ratifies; the next real regression still denies.
#[test]
fn test_scope_change_rebases_then_denies_real_suppression_regression() {
    let dir = scope_repository("scope-change");
    let packs = scoped_packs(&dir);
    let budget = SlopBudget::default();
    let (ok, log) = check_slop_ratchet(&dir, &packs, &budget, true, false);
    assert!(ok, "initial baseline must pass: {log}");
    let base = scope_baseline(&dir);
    assert!(!base.scope_hash.is_empty());

    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: scope-fixture\nslop_budget:\n  scan_roots: [a, b]\n",
    );
    write_file(&dir, "b/y.rs", "#[allow(dead_code)]\nfn y() {}\n");
    let (ok, log) = check_slop_ratchet(&dir, &packs, &budget, true, false);
    assert!(ok, "scope change with a new suppression must rebase: {log}");
    assert!(
        log.contains("[HG-RATCHET-REBASE] slop scan scope changed; baseline re-ratified"),
        "missing scope rebase line: {log}"
    );
    let rebased = scope_baseline(&dir);
    assert_ne!(rebased.scope_hash, base.scope_hash);
    assert_eq!(rebased.suppression_count, 1);

    write_file(
        &dir,
        "b/y.rs",
        "#[allow(dead_code)]\n#[allow(unused)]\nfn y() {}\n",
    );
    let (ok, log) = check_slop_ratchet(&dir, &packs, &budget, true, false);
    assert!(
        !ok,
        "suppression increase under the new scope must deny: {log}"
    );
    assert!(log.contains("HG-RATCHET-SUPPRESSIONS"), "log was: {log}");
    assert_eq!(
        scope_baseline(&dir).suppression_count,
        1,
        "a denied run must not rewrite the baseline"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-8 — scope change does not waive a hard SlopBudget cap.
// SPEC-H44:AC-5 — budget clause: a file over `max_file_lines` is denied by the ratchet.
#[test]
fn test_scope_change_still_denies_hard_file_lines_cap() {
    let dir = scope_repository("scope-hard-cap");
    let packs = scoped_packs(&dir);
    let budget = SlopBudget::default();
    assert!(check_slop_ratchet(&dir, &packs, &budget, true, false).0);
    let before = scope_baseline(&dir);

    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: scope-fixture\nslop_budget:\n  scan_roots: [a, b]\n",
    );
    let mut big = String::from("fn big() {\n");
    for _ in 0..(budget.max_file_lines + 20) {
        big.push_str("    let value = 1;\n");
    }
    big.push_str("}\n");
    write_file(&dir, "b/big.rs", &big);
    let (ok, log) = check_slop_ratchet(&dir, &packs, &budget, true, false);
    assert!(
        !ok,
        "hard file-line cap must deny despite scope change: {log}"
    );
    assert!(log.contains("HG-RATCHET-FILE-LINES"), "log was: {log}");
    assert!(
        !log.contains("[HG-RATCHET-REBASE]"),
        "a deny must not re-ratify: {log}"
    );
    assert_eq!(scope_baseline(&dir).scope_hash, before.scope_hash);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-10 — fail-closed on blank vision and blank scan-root entries.
#[test]
fn test_empty_config_values_fail_validation() {
    let dir = temp_dir("config-empty-values");
    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: cfg-empty\nslop_budget:\n  scan_roots: [\"\"]\n",
    );
    let err = match crate::config::load_harness_config(&dir) {
        Ok(_) => String::new(),
        Err(e) => e,
    };
    assert!(
        err.contains("scan_roots"),
        "empty scan root must fail: {err}"
    );

    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: cfg-empty\ncontract:\n  vision: \"  \"\n",
    );
    let err = match crate::config::load_harness_config(&dir) {
        Ok(_) => String::new(),
        Err(e) => e,
    };
    assert!(err.contains("vision"), "blank vision must fail: {err}");

    write_file(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: cfg-empty\ncontract:\n  vision: docs/VISION.md\nslop_budget:\n  scan_roots: [a]\n",
    );
    assert!(
        crate::config::load_harness_config(&dir).is_ok(),
        "non-empty values must still pass"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H24:AC-4
#[test]
fn test_verify_span_carries_real_verify_duration() {
    let dir = temp_dir("verify-duration");
    let trace = dir.join("trace.otlp.json");
    let traceparent = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::env::set_var("HKIT_OTEL_JSONL", &trace);
    std::env::set_var("TRACEPARENT", traceparent);
    let started = crate::now_nanos().saturating_sub(2_000_000_000);
    emit_verify_span("PASS", 1, 1, 0, "blake3:duration", started);
    std::env::remove_var("HKIT_OTEL_JSONL");
    std::env::remove_var("TRACEPARENT");
    let spans = crate::tool_spans::read_otlp_jsonl(&trace).unwrap_or_default();
    assert_eq!(spans.len(), 1, "expected one span: {spans:?}");
    let start = spans[0]["startTimeUnixNano"]
        .as_str()
        .unwrap_or_default()
        .parse::<u128>()
        .unwrap_or(0);
    let end = spans[0]["endTimeUnixNano"]
        .as_str()
        .unwrap_or_default()
        .parse::<u128>()
        .unwrap_or(0);
    assert!(
        end.saturating_sub(start) >= 2_000_000_000,
        "verify span lost its duration: end={end} start={start}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-1
#[test]
fn test_instruction_budget_counts_larger_root_file() {
    let dir = temp_dir("h30-budget");
    let packs: &[ActivePack] = &[];
    let budget = SlopBudget::default();
    write_file(&dir, "CLAUDE.md", "@AGENTS.md\n");
    write_file(&dir, "AGENTS.md", &"x\n".repeat(81));
    assert_eq!(collect_slop_metrics(&dir, packs).claude_md_lines, 81);
    let (ok, log) = check_slop_ratchet(&dir, packs, &budget, true, false);
    assert!(!ok && log.contains("HG-RATCHET-CLAUDE-MD"), "deny: {log}");
    assert!(log.contains("(largest: AGENTS.md)"), "suffix: {log}");
    write_file(&dir, "AGENTS.md", &"x\n".repeat(80));
    assert_eq!(collect_slop_metrics(&dir, packs).claude_md_lines, 80);
    assert!(check_slop_ratchet(&dir, packs, &budget, true, false).0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-2
#[test]
fn test_instruction_drift_guard_enforced_then_advisory() {
    let dir = temp_dir("h30-drift");
    let packs: &[ActivePack] = &[];
    let budget = SlopBudget::default();
    write_file(&dir, "AGENTS.md", "# rules\n");
    write_file(&dir, "CLAUDE.md", "# stale Claude-only rules\n");
    let (ok, log) = check_slop_ratchet(&dir, packs, &budget, true, false);
    assert!(
        !ok && log.contains("HG-RATCHET-INSTRUCTIONS-DRIFT"),
        "drift deny: {log}"
    );
    assert!(!dir.join(".storage/slop-baseline.json").exists());
    let (ok2, log2) = check_slop_ratchet(&dir, packs, &budget, false, false);
    assert!(
        ok2 && log2.contains("HG-RATCHET-INSTRUCTIONS-DRIFT"),
        "advisory: {log2}"
    );
    write_file(&dir, "CLAUDE.md", " @AGENTS.md\n");
    assert!(
        !check_slop_ratchet(&dir, packs, &budget, true, false).0,
        "indented @AGENTS.md is a code block, not an import"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn test_instruction_drift_symlink_accepted() {
    let dir = temp_dir("h30-symlink");
    let packs: &[ActivePack] = &[];
    let budget = SlopBudget::default();
    write_file(&dir, "AGENTS.md", "# rules\n");
    let linked = std::os::unix::fs::symlink(dir.join("AGENTS.md"), dir.join("CLAUDE.md"));
    assert!(linked.is_ok(), "symlink setup: {linked:?}");
    assert!(check_slop_ratchet(&dir, packs, &budget, true, false).0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H38:AC-4 — the profile hash is stable and sensitive to every input.
#[test]
fn h38_t04_profile_hash_stable_and_sensitive() {
    use hkit_core::features::{profile_hash, FeatureModes, Mode};
    let base = FeatureModes::default();
    let env = [("HKIT_AUTO_VERIFY", Some("1")), ("HKIT_HINTS", None)];
    let h = profile_hash(&base, &env);
    assert_eq!(h.len(), 16);
    assert!(h.chars().all(|c| c.is_ascii_hexdigit()), "{h}");
    assert_eq!(h, profile_hash(&FeatureModes::default(), &env));
    let shadow = FeatureModes {
        anti_loop: Mode::Shadow,
        ..FeatureModes::default()
    };
    assert_ne!(h, profile_hash(&shadow, &env));
    let env2 = [("HKIT_AUTO_VERIFY", Some("0")), ("HKIT_HINTS", None)];
    assert_ne!(h, profile_hash(&base, &env2));
    let env3 = [("HKIT_AUTO_VERIFY", Some("1")), ("HKIT_HINTS", Some("1"))];
    assert_ne!(h, profile_hash(&base, &env3));
}

#[test]
fn test_nested_verify_skips_verify_rules_to_prevent_recursion() {
    // While an outer verify executes commands it marks the repo; a nested verify
    // seeing the marker must not re-run verify_rules, or a rule invoking
    // `hkit verify ...` loops forever.
    let dir = temp_dir("nested-verify-guard");
    let _ = fs::create_dir_all(dir.join("packs"));
    let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo 1 passed format ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
    let _ = fs::write(dir.join("packs/python.json"), pack);
    let _ = fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname='fixture'\nversion='0.1.0'\n",
    );
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: nested\nstacks: [python]\nverify_rules:\n  - paths: [\"**\"]\n    run: [\"echo 99 passed\"]\n",
    );
    let opts = VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    // Top-level: the rule command runs.
    let code = run_verify_with(opts.clone(), &dir);
    assert_eq!(code, 0);
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert!(
        receipt["command"]
            .as_str()
            .unwrap_or_default()
            .contains("echo 99 passed"),
        "top-level verify must run verify_rules: {}",
        receipt["command"]
    );
    // Nested: the marker is owned by a live PID, so the rule command is skipped.
    let marker = dir.join(".storage/verify/.rules-running");
    let _ = fs::create_dir_all(marker.parent().unwrap_or(&dir));
    let _ = fs::write(&marker, std::process::id().to_string());
    let code = run_verify_with_mode(opts.clone(), &dir, hkit_core::OutputMode::Normal);
    let _ = fs::remove_file(&marker);
    assert_eq!(code, 0, "nested verify must pass without re-running rules");
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert!(
        !receipt["command"]
            .as_str()
            .unwrap_or_default()
            .contains("echo 99 passed"),
        "nested verify must skip verify_rules: {}",
        receipt["command"]
    );
    // Stale: the marker's PID is gone, so it must not silence the stacks/rules.
    let _ = fs::write(&marker, "999999");
    let code = run_verify_with_mode(opts, &dir, hkit_core::OutputMode::Normal);
    assert_eq!(code, 0, "stale marker must be replaced, not trusted");
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert!(
        receipt["command"]
            .as_str()
            .unwrap_or_default()
            .contains("echo 99 passed"),
        "a stale marker must not skip verify_rules: {}",
        receipt["command"]
    );
    let _ = fs::remove_file(&marker);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H75:AC-2 — a baseline regression must record a FAIL span verdict,
// not a stale PASS verdict computed before the baseline gate.
#[test]
fn test_baseline_regression_yields_fail_span_verdict() {
    let dir = temp_dir("baseline-regression-span");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);

    let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo verify ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(dir.join("packs/python.json"), pack);
    write_file(
        &dir,
        "pyproject.toml",
        "[project]\nname='fixture'\nversion='0.1.0'\n",
    );
    write_file(&dir, "bfx.py", "def add(a, b):\n    return a + b\n");
    write_file(&dir, "VISION_AND_MVP.md", "# Vision\n\nplaceholder\n");

    let opts = VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::Contract,
        layers: LayerInputs::default(),
    };

    let trace = dir.join("trace.otlp.json");
    let traceparent = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::env::set_var("HKIT_OTEL_JSONL", &trace);
    std::env::set_var("TRACEPARENT", traceparent);

    // First run: PASS and seed baseline.
    assert_eq!(
        run_verify_with_mode(opts.clone(), &dir, OutputMode::Normal),
        0,
        "first run must pass and seed baseline"
    );

    // Add slop so the baseline gate regresses on the next run.
    write_file(
        &dir,
        "bfx.py",
        "def add(a, b):\n    return a + b\n\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n# TODO: fix this\n",
    );

    // Second run: expect baseline regression -> exit 1.
    let code = run_verify_with_mode(opts, &dir, OutputMode::Normal);
    std::env::remove_var("HKIT_OTEL_JSONL");
    std::env::remove_var("TRACEPARENT");
    drop(_guard);

    assert_eq!(code, 1, "baseline regression must fail verify");

    // Check span shows FAIL verdict (the last span, from the regression run).
    let spans = crate::tool_spans::read_otlp_jsonl(&trace).unwrap_or_default();
    assert!(spans.len() >= 2, "expected at least 2 spans: {spans:?}");
    let last = &spans[spans.len() - 1];
    assert_eq!(
        hkit_core::otel::attr(last, "hkit.verdict"),
        Some("FAIL"),
        "last span verdict must be FAIL for baseline regression"
    );

    let _ = fs::remove_dir_all(&dir);
}

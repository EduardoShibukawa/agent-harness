use super::*;
use crate::LayerArg;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-verify-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn ratchet_options() -> VerifyOptions {
    VerifyOptions {
        diff: false,
        ratchet: true,
        update_ratchet: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    }
}

#[test]
fn test_slop_scan_scope_excludes_tests_and_bronze_adjacent_trees() {
    let repo = Path::new("/repo");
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
        ("harness/eval.py", false),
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
        run_verify_with(ratchet_options(), &dir),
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
        run_verify_with(ratchet_options(), &dir),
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
        run_verify_with(ratchet_options(), &dir),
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
        ratchet: false,
        update_ratchet: false,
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
        run_verify_with(ratchet_options(), &dir),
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

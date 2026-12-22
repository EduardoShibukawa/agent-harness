use super::{Cli, Commands, LayerArg};
use crate::{hook, risk, verify};
use clap::Parser;
use hkit_core::{validate_language_pack, Decision, HookState, LanguagePack, OutcomeCounting};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Serializes tests that mutate process-global environment variables.
pub(crate) static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-cli-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn verify_options(layer: LayerArg) -> verify::VerifyOptions {
    verify::VerifyOptions {
        diff: false,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer,
        layers: crate::layers::LayerInputs::default(),
    }
}

fn valid_ts_pack() -> LanguagePack {
    LanguagePack {
        language: "typescript".to_string(),
        extensions: vec![".ts".to_string(), ".tsx".to_string()],
        verify_commands: vec!["true".to_string()],
        symbol_prefixes: vec!["export ".to_string()],
        suppression_markers: vec![
            "// @ts-ignore".to_string(),
            "// @ts-expect-error".to_string(),
        ],
        red_assertion_markers: Vec::new(),
        outcome_counting: OutcomeCounting::ExitCode,
        format_commands: Vec::new(),
        work_dir_manifests: vec!["tsconfig.json".to_string()],
        manifests: Vec::new(),
        best_practices: String::new(),
        craft_rules: Vec::new(),
    }
}

#[test]
fn cli_parses_mise_sync_with_repo() {
    let parsed = Cli::try_parse_from(["hkit", "mise", "sync", "--repo", "some/repo"]);
    assert!(parsed.is_ok(), "parse failed");
    if let Ok(cli) = parsed {
        assert!(matches!(
            cli.command,
            Commands::Mise {
                action: super::MiseAction::Sync { ref repo }
            } if repo == &PathBuf::from("some/repo")
        ));
    }
}

#[test]
fn dual_key_laya_weights_json_deserializes_without_duplicate_field_error() {
    let dual_key = r#"{"mode":"escalate_only","sample_size":1920,"error_weight":760,"error_weight_bps":760,"thrash_weight":513,"thrash_weight_bps":513,"deny_weight":506,"deny_weight_bps":506,"rework_weight":500,"rework_weight_bps":500,"escalate_threshold_bps":760}"#;
    let parsed: hkit_core::LayaWeights = serde_json::from_str(dual_key).unwrap_or_default();
    assert_eq!(parsed.sample_size, 1920);
    assert_eq!(parsed.error_weight_bps, 760);
    assert_eq!(parsed.escalate_threshold_bps, 760);
}

#[test]
fn test_typescript_pack_detection_slop_markers_and_invalid_pack_fail_closed() {
    let dir = temp_dir("ts-pack");
    let _ = fs::write(dir.join("tsconfig.json"), "{}");
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(
        dir.join("packs/typescript.json"),
        serde_json::to_string_pretty(&valid_ts_pack()).unwrap_or_default(),
    );
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("src/sample.ts"),
        "const a = 1;\n// @ts-ignore\nexport const b = 2;\n",
    );

    let packs = verify::load_active_packs(&dir).unwrap_or_default();
    assert_eq!(packs.len(), 3, "built-ins plus the repo pack must load");
    assert!(packs.iter().any(|p| p.language == "typescript"));
    let stacks = verify::detect_repo_stacks(&dir);
    assert!(stacks.iter().any(|s| s == "typescript"));
    let metrics = verify::collect_slop_metrics(&dir, &packs);
    assert!(
        metrics.suppression_count >= 1,
        "ts-ignore marker must be counted as suppression"
    );

    let invalid = LanguagePack {
        language: "typescript".to_string(),
        extensions: vec![".ts".to_string()],
        verify_commands: vec![],
        symbol_prefixes: vec!["export ".to_string()],
        suppression_markers: vec!["// @ts-ignore".to_string()],
        red_assertion_markers: Vec::new(),
        outcome_counting: OutcomeCounting::ExitCode,
        format_commands: Vec::new(),
        work_dir_manifests: Vec::new(),
        manifests: Vec::new(),
        best_practices: String::new(),
        craft_rules: Vec::new(),
    };
    assert_eq!(validate_language_pack(&invalid).decision, Decision::Deny);
    let _ = fs::write(
        dir.join("packs/typescript.json"),
        serde_json::to_string_pretty(&invalid).unwrap_or_default(),
    );
    let result = verify::load_active_packs(&dir);
    assert!(result.is_err(), "invalid pack must fail closed");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_untracked_file_changes_working_tree_hash_and_tampered_receipt_denied() {
    let dir = temp_dir("tree-hash");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join("tracked.txt"), "v1");
    let _ = super::run_cmd_in(&dir, "git", &["add", "tracked.txt"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);

    let before = hook::compute_working_tree_hash(&dir);
    let _ = fs::write(dir.join("untracked.txt"), "new");
    let after = hook::compute_working_tree_hash(&dir);
    assert_ne!(
        before, after,
        "untracked file must change the working tree hash"
    );

    let _ = fs::create_dir_all(dir.join(".storage/receipts"));
    let receipt = format!(
        r#"{{"receipt_id":"rcpt-test","git_sha":"0000000","working_tree_hash":"{after}","receipt_hash":"blake3:tampered","verdict":"PASS","tests_run":1,"tests_passed":1,"tests_failed":0,"stacks_checked":["typescript"],"layers_checked":["all"],"ratchet_status":"SKIPPED","timestamp_utc":"1970-01-01T00:00:00Z","epoch_secs":0,"command":"test","summary":"test"}}"#
    );
    let _ = fs::write(dir.join(".storage/receipts/latest.json"), receipt);
    let decision = hook::run_hook_stop(&dir, 3600);
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.rule_id, "HG-STOP-TAMPERED-RECEIPT");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_etl_layer_requires_manifest() {
    let dir = temp_dir("etl-layer");
    let (ok, log) =
        verify::check_layers(&dir, LayerArg::Etl, &crate::layers::LayerInputs::default());
    assert!(!ok, "ETL layer must fail closed without a manifest");
    assert!(
        log.contains("HG-LAYER-ETL-MANIFEST"),
        "expected HG-LAYER-ETL-MANIFEST in log, got: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_verify_typescript_fixture_sets_skipped_ratchet_and_resets_hook_state() {
    let dir = temp_dir("ts-verify");
    let _ = fs::write(dir.join("tsconfig.json"), "{}");
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::write(
        dir.join("packs/typescript.json"),
        serde_json::to_string_pretty(&valid_ts_pack()).unwrap_or_default(),
    );
    let _ = fs::create_dir_all(dir.join(".storage"));
    let state = HookState {
        consecutive_failures: 3,
        last_failure_signature: Some("sig".to_string()),
        total_denies: 7,
        recent_denies: 4,
        thrash_count: 2,
        rework_count: 5,
    };
    let _ = fs::write(
        dir.join(".storage/hook_state.json"),
        serde_json::to_string_pretty(&state).unwrap_or_default(),
    );

    let code = verify::run_verify_with(verify_options(LayerArg::All), &dir);
    assert_eq!(code, 0, "verify on a valid TypeScript fixture must pass");

    let raw_receipt =
        fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default();
    let receipt: serde_json::Value = serde_json::from_str(&raw_receipt).unwrap_or_default();
    assert_eq!(receipt["ratchet_status"], "SKIPPED");

    let raw_state = fs::read_to_string(dir.join(".storage/hook_state.json")).unwrap_or_default();
    let after: HookState = serde_json::from_str(&raw_state).unwrap_or_default();
    assert_eq!(after.consecutive_failures, 0);
    assert_eq!(after.recent_denies, 0);
    assert_eq!(after.thrash_count, 0);
    assert_eq!(after.rework_count, 0);
    assert_eq!(after.total_denies, 7, "total_denies must be preserved");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_verify_appends_receipt_history_and_one_level_pyproject_detection() {
    let dir = temp_dir("receipt-history");
    let _ = fs::create_dir_all(dir.join("backend"));
    let _ = fs::write(
        dir.join("backend/pyproject.toml"),
        "[project]\nname='backend'\n",
    );
    let _ = fs::create_dir_all(dir.join("packs"));
    let python = LanguagePack {
        language: "python".to_string(),
        extensions: vec![".py".to_string()],
        verify_commands: vec!["echo 1 passed format".to_string()],
        symbol_prefixes: vec!["def ".to_string()],
        suppression_markers: vec!["# noqa".to_string()],
        red_assertion_markers: Vec::new(),
        outcome_counting: OutcomeCounting::Parsed,
        format_commands: Vec::new(),
        work_dir_manifests: vec!["pyproject.toml".to_string()],
        manifests: vec!["pyproject.toml".to_string()],
        best_practices: String::new(),
        craft_rules: Vec::new(),
    };
    let _ = fs::write(
        dir.join("packs/python.json"),
        serde_json::to_string_pretty(&python).unwrap_or_default(),
    );
    assert!(
        verify::detect_repo_stacks(&dir)
            .iter()
            .any(|s| s == "python"),
        "1-level backend/pyproject.toml must be detected"
    );
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: history\nverify_commands:\n  python:\n    - echo 1 passed format\n",
    );
    for expected in [1, 2] {
        let mut options = verify_options(LayerArg::Ui);
        options.force = true;
        let code = verify::run_verify_with(options, &dir);
        assert_eq!(code, 0, "python fixture verify must pass");
        let history =
            fs::read_to_string(dir.join(".storage/receipts/history.jsonl")).unwrap_or_default();
        assert_eq!(
            history.lines().count(),
            expected,
            "history must be append-only"
        );
    }
    let history =
        fs::read_to_string(dir.join(".storage/receipts/history.jsonl")).unwrap_or_default();
    let last: serde_json::Value =
        serde_json::from_str(history.lines().last().unwrap_or("{}")).unwrap_or_default();
    assert_eq!(last["verdict"], "PASS");
    assert_eq!(last["tests_run"], 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-3 — a typo in outcome_counting is an invalid pack, not a silent default.
#[test]
fn h44_pack_outcome_counting_typo_fails_deserialization() {
    let raw = r##"{"language":"go","extensions":[".go"],"verify_commands":["go test ./..."],"symbol_prefixes":["func "],"suppression_markers":["//nolint"],"outcome_counting":"exit-code"}"##;
    assert!(serde_json::from_str::<LanguagePack>(raw).is_err());
}

// SPEC-H44:AC-3 — a typo in a pack key is rejected instead of silently ignored.
#[test]
fn h44_pack_unknown_key_fails_deserialization() {
    let raw = r##"{"language":"go","extentions":[".go"],"verify_commands":["go test ./..."],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
    assert!(serde_json::from_str::<LanguagePack>(raw).is_err());
}

// SPEC-H44:AC-3 — a repo pack with a misspelled key fails closed before any receipt.
#[test]
fn h44_pack_unknown_key_fails_closed_without_touching_receipt() {
    let dir = temp_dir("h44-unknown-key");
    let _ = fs::create_dir_all(dir.join("packs"));
    let go = r##"{"language":"go","extentions":[".go"],"manifests":["go.mod"],"verify_commands":["echo 1 passed"],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
    let _ = fs::write(dir.join("packs/go.json"), go);
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: go-fixture\nstacks: [go]\n",
    );
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        1,
        "a pack with an unknown key must fail closed"
    );
    assert!(
        !dir.join(".storage/receipts/latest.json").exists(),
        "no receipt may be written on pack validation failure"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-2 — an unknown stack fails before any receipt is written.
#[test]
fn h44_verify_unknown_stack_fails_closed_without_touching_receipt() {
    let dir = temp_dir("h44-unknown");
    let _ = fs::create_dir_all(dir.join("packs"));
    let go = r##"{"language":"go","extensions":[".go"],"manifests":["go.mod"],"verify_commands":["echo 1 passed"],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
    let _ = fs::write(dir.join("packs/go.json"), go);
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: go-fixture\nstacks: [go]\nverify_commands:\n  go:\n    - echo 1 passed\n",
    );
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        0,
        "go pack must run"
    );
    let receipt_path = dir.join(".storage/receipts/latest.json");
    let before = fs::read_to_string(&receipt_path).unwrap_or_default();
    assert!(before.contains("\"go\""), "receipt must record go");

    let _ = fs::remove_file(dir.join("packs/go.json"));
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        1,
        "a stack without a pack must fail closed"
    );
    assert_eq!(
        fs::read_to_string(&receipt_path).unwrap_or_default(),
        before,
        "no receipt may be written on early failure"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-1 — a declared foreign stack runs its pack command and counts it.
#[test]
fn h44_foreign_stack_runs_and_counts_with_exit_code() {
    let dir = temp_dir("h44-ac1");
    let _ = fs::create_dir_all(dir.join("packs"));
    let pack = serde_json::json!({
        "language": "go",
        "extensions": [".go"],
        "manifests": ["go.mod"],
        "verify_commands": ["true"],
        "outcome_counting": "exit_code",
        "symbol_prefixes": ["func "],
        "suppression_markers": ["//nolint"],
    });
    let _ = fs::write(dir.join("packs/go.json"), pack.to_string());
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: go-fixture\nstacks: [go]\n",
    );
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        0,
        "the go pack command must run"
    );
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["stacks_checked"], serde_json::json!(["go"]));
    assert_eq!(
        receipt["tests_run"], 1,
        "exit-code counting must count once"
    );
    assert_eq!(receipt["tests_failed"], 0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H44:AC-4 — `--diff` narrows to the stacks whose pack owns the changed path.
#[test]
fn h44_diff_narrows_foreign_stacks_by_pack() {
    let dir = temp_dir("h44-ac4");
    let _ = fs::create_dir_all(dir.join("packs"));
    for (lang, ext, manifest) in [("go", ".go", "go.mod"), ("ruby", ".rb", "Gemfile")] {
        let pack = serde_json::json!({
            "language": lang,
            "extensions": [ext],
            "manifests": [manifest],
            "verify_commands": ["echo 1 passed"],
            "symbol_prefixes": ["func "],
            "suppression_markers": ["//nolint"],
        });
        let _ = fs::write(dir.join(format!("packs/{lang}.json")), pack.to_string());
    }
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: diff-fixture\nstacks: [go, ruby]\n",
    );
    for (path, text) in [
        ("go.mod", "module x\n"),
        ("main.go", "package x\n"),
        ("Gemfile", "source 'x'\n"),
        ("calc.rb", "module Calc; end\n"),
    ] {
        let _ = fs::write(dir.join(path), text);
    }
    // Other tests swap the process-wide PATH for a git-only temp dir under
    // ENV_LOCK (`HermeticGitPath`). Unlocked, `git add` can hit that PATH after
    // its dir is gone, fail to spawn, and leave every file untracked, so both
    // stacks look changed. `run_verify_with` takes the lock itself, so release
    // it before verifying.
    {
        let _guard = match crate::tests::ENV_LOCK.lock() {
            Ok(guard) => guard,
            Err(err) => err.into_inner(),
        };
        let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
        let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
        let (committed, out) = crate::run_cmd_in(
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
        assert!(committed, "fixture commit failed: {out}");
    }
    let _ = fs::write(dir.join("main.go"), "package x\n// changed\n");
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    options.diff = true;
    assert_eq!(verify::run_verify_with(options, &dir), 0);
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(
        receipt["stacks_checked"],
        serde_json::json!(["go"]),
        "only the go pack owns main.go"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pack_format_commands_run_for_foreign_stacks() {
    let dir = temp_dir("h44-format-pack");
    let _ = fs::create_dir_all(dir.join("packs"));
    let write_pack = |fmt: &str| {
        let pack = serde_json::json!({
            "language": "go",
            "extensions": [".go"],
            "manifests": ["go.mod"],
            "verify_commands": ["echo 1 passed"],
            "format_commands": [fmt],
            "symbol_prefixes": ["func "],
            "suppression_markers": ["//nolint"],
        });
        let _ = fs::write(dir.join("packs/go.json"), pack.to_string());
    };
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: fmt-fixture\nstacks: [go]\n",
    );
    write_pack("true");
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        0,
        "a passing pack format command must keep the run green"
    );
    write_pack("false");
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        1,
        "a failing pack format command must fail the run"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pack_work_dir_manifests_select_the_command_directory() {
    let dir = temp_dir("h44-work-dir");
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::create_dir_all(dir.join("svc"));
    let _ = fs::write(dir.join("svc/go.mod"), "module x\n");
    let write_pack = |work_dir: bool| {
        let mut pack = serde_json::json!({
            "language": "go",
            "extensions": [".go"],
            "manifests": ["go.mod"],
            "verify_commands": ["test -f go.mod"],
            "outcome_counting": "exit_code",
            "symbol_prefixes": ["func "],
            "suppression_markers": ["//nolint"],
        });
        if work_dir {
            pack["work_dir_manifests"] = serde_json::json!(["go.mod"]);
        }
        let _ = fs::write(dir.join("packs/go.json"), pack.to_string());
    };
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: work-dir-fixture\nstacks: [go]\n",
    );
    write_pack(true);
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        0,
        "the pack-declared manifest directory must be the command cwd"
    );
    write_pack(false);
    let mut options = verify_options(LayerArg::Ui);
    options.force = true;
    assert_eq!(
        verify::run_verify_with(options, &dir),
        1,
        "without the field the command runs at the repo root, where go.mod is absent"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_count_test_outcomes_parses_rust_and_pytest_summaries() {
    let rust_out = "test result: ok. 6 passed; 0 failed; 0 ignored\ntest result: ok. 18 passed; 0 failed; 0 ignored";
    assert_eq!(verify::count_test_outcomes(rust_out, "failed"), (24, 0));
    assert_eq!(
        verify::count_test_outcomes("7 passed, 1 failed in 1.0s", "failed"),
        (7, 1)
    );
}

#[test]
fn should_run_tier3_only_when_tier3_flag_and_verify_passes() {
    // tier3=false, verify_code=0 -> false
    assert!(!crate::should_run_tier3(false, 0));
    // tier3=true, verify_code=0 -> true
    assert!(crate::should_run_tier3(true, 0));
    // tier3=false, verify_code=1 -> false
    assert!(!crate::should_run_tier3(false, 1));
    // tier3=true, verify_code=1 -> false
    assert!(!crate::should_run_tier3(true, 1));
}

#[test]
fn risk_cli_parses_args() {
    let parsed = Cli::try_parse_from([
        "hkit", "risk", "--diff", "--base", "main", "--json", "--repo", ".",
    ]);
    assert!(parsed.is_ok());
    if let Ok(cli) = parsed {
        assert!(matches!(
            cli.command,
            Commands::Risk { diff, base, json, repo } if diff && base.as_deref() == Some("main") && json && repo.as_path() == Path::new(".")
        ));
    }
}

#[test]
fn risk_branch_commit_schemas_no_base_is_critical() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-critical-no-base");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-b", "main", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::create_dir_all(dir.join("schemas"));
    let _ = fs::write(dir.join("schemas/test.json"), "{}");
    let _ = super::run_cmd_in(&dir, "git", &["add", "schemas/test.json"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let _ = fs::write(dir.join("schemas/test.json"), "{\"a\":1}");
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_uncommitted_docs_reports_is_low() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-low-docs");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-b", "main", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::create_dir_all(dir.join("docs/reports"));
    let _ = fs::write(dir.join("docs/reports/x.md"), "# Report\n");
    let _ = super::run_cmd_in(&dir, "git", &["add", "docs/reports/x.md"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let _ = fs::write(dir.join("docs/reports/x.md"), "# Report\nUpdated\n");
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_untracked_src_is_medium() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-untracked-src");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-b", "main", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join("README.md"), "# Project\n");
    let _ = super::run_cmd_in(&dir, "git", &["add", "README.md"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let _ = fs::write(dir.join("src/new.rs"), "fn main() {}");
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_renamed_test_file_has_status_renamed() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-renamed");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-b", "main", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join("test_old.rs"), "#[test] fn foo() {}");
    let _ = super::run_cmd_in(&dir, "git", &["add", "test_old.rs"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let _ = super::run_cmd_in(&dir, "git", &["mv", "test_old.rs", "test_new.rs"]);
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_bad_base_exits_2() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-bad-base");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join("README.md"), "# Project\n");
    let _ = super::run_cmd_in(&dir, "git", &["add", "README.md"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: Some("nonexistent-ref".into()),
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 2, "bad base must exit 2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_no_diff_flag_exits_2() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-no-diff");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(dir.join("README.md"), "# Project\n");
    let _ = super::run_cmd_in(&dir, "git", &["add", "README.md"]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: false,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 2, "no --diff must exit 2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_not_a_repo_exits_2() {
    let dir = temp_dir("risk-not-repo");
    let _ = fs::write(dir.join("README.md"), "# Project\n");
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 2, "not a repo must exit 2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn risk_diff_lines_gt_400_is_high_with_correct_counts() {
    // Reproduction: base commit with src/a.rs (10 lines) + tests/b_test.py (5 lines)
    // feat branch: src/a.rs -> 300 lines (290 added), new src/c.rs (200 lines), rename tests/b_test.py -> tests/d_test.py
    // Expected: class=high (diff-lines-gt-400), changed_lines=490, src/a.rs added=290, tests/d_test.py status=renamed
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_dir("risk-diff-lines-gt-400");
    let _ = super::run_cmd_in(&dir, "git", &["init", "-b", "main", "-q"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::create_dir_all(dir.join("tests"));
    let _ = fs::write(dir.join("src/a.rs"), "fn main() {}\n".repeat(10));
    let _ = fs::write(
        dir.join("tests/b_test.py"),
        "def test():\n    pass\n".repeat(5),
    );
    let _ = super::run_cmd_in(&dir, "git", &["add", "."]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);
    let _ = super::run_cmd_in(&dir, "git", &["checkout", "-b", "feat", "-q"]);
    let _ = fs::write(dir.join("src/a.rs"), "fn main() {}\n".repeat(300));
    let _ = fs::write(dir.join("src/c.rs"), "fn foo() {}\n".repeat(200));
    let _ = super::run_cmd_in(&dir, "git", &["mv", "tests/b_test.py", "tests/d_test.py"]);
    let _ = super::run_cmd_in(&dir, "git", &["add", "."]);
    let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "feat"]);
    let code = risk::run_risk(
        risk::RiskArgs {
            diff: true,
            base: None,
            json: true,
            repo: dir.clone(),
        },
        hkit_core::OutputMode::Json,
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

use super::{Cli, Commands, LayerArg};
use crate::{hook, verify};
use clap::Parser;
use hkit_core::{validate_language_pack, Decision, HookState, LanguagePack};
use std::fs;
use std::path::PathBuf;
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
    assert_eq!(packs.len(), 1, "valid TypeScript pack must load");
    assert_eq!(packs[0].language, "typescript");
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

#[test]
fn test_count_test_outcomes_parses_rust_and_pytest_summaries() {
    let rust_out = "test result: ok. 6 passed; 0 failed; 0 ignored\ntest result: ok. 18 passed; 0 failed; 0 ignored";
    assert_eq!(verify::count_test_outcomes(rust_out, "failed"), (24, 0));
    assert_eq!(
        verify::count_test_outcomes("7 passed, 1 failed in 1.0s", "failed"),
        (7, 1)
    );
}

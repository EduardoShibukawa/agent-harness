use super::{collect_contract_findings, format_contract_findings};
use crate::layers::{check_layers_detailed, LayerInputs};
use crate::verify::{run_verify_with_mode, VerifyOptions};
use crate::{Cli, Commands, LayerArg};
use clap::Parser;
use hkit_core::contract::findings_json;
use hkit_core::OutputMode;
use std::fs;
use std::path::{Path, PathBuf};

const VISION: &str =
    "| Horizon | What Exists |\n| :--- | :--- |\n| **MVP-0** | first |\n| **V1** | second |\n";

fn git(dir: &Path, args: &[&str]) {
    let _ = crate::run_cmd_in(dir, "git", args);
}

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-contract-json-{tag}-{}", std::process::id()));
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

fn verify_options(layer: LayerArg) -> VerifyOptions {
    VerifyOptions {
        diff: false,
        force: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer,
        layers: LayerInputs::default(),
    }
}

fn mixed_repo(tag: &str) -> PathBuf {
    let dir = temp_repo(tag);
    write(&dir, "VISION_AND_MVP.md", VISION);
    write(
        &dir,
        "harness.yaml",
        "version: 1\nproject_name: legacy\ncontract:\n  legacy: [\"specs/*.md\"]\n",
    );
    write(&dir, "specs/old.md", "# WS1\n\nplain markdown\n");
    write(
        &dir,
        "docs/specs/SPEC-T.md",
        "---\ntype: Spec\nid: SPEC-T\nhorizon: V1\nadrs: [ADR-MISSING]\nacs:\n  AC-1: \"desc\"\n---\n\n# Spec\n",
    );
    commit_all(&dir);
    dir
}

#[test]
fn contract_findings_json_has_exact_fields_and_values() {
    // SPEC-H70:AC-3 — JSON exposes rule_id, path, line, hint, suggested_command, skipped, message.
    let dir = mixed_repo("fields");
    let (ok, findings) = collect_contract_findings(&dir, &LayerInputs::default());
    assert!(!ok, "non-skipped findings must fail closed");
    let raw = findings_json(&findings);
    assert_eq!(
        raw,
        findings_json(&findings),
        "ordering must be deterministic"
    );
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
    assert_eq!(parsed.len(), findings.len());
    let want_keys = [
        "rule_id",
        "path",
        "line",
        "hint",
        "suggested_command",
        "skipped",
        "message",
    ];
    for value in &parsed {
        let Some(obj) = value.as_object() else {
            continue;
        };
        assert_eq!(obj.len(), want_keys.len(), "unexpected fields: {value}");
        for key in want_keys {
            assert!(obj.contains_key(key), "missing {key}: {value}");
        }
    }

    let dangling: Vec<&serde_json::Value> = parsed
        .iter()
        .filter(|v| v["rule_id"] == serde_json::json!("HG-DOC-DANGLING"))
        .collect();
    assert_eq!(dangling.len(), 1, "{parsed:?}");
    let dangling = dangling[0];
    assert_eq!(dangling["path"], serde_json::json!("docs/specs/SPEC-T.md"));
    assert_eq!(dangling["line"], serde_json::Value::Null);
    assert_eq!(dangling["hint"], serde_json::Value::Null);
    assert_eq!(dangling["suggested_command"], serde_json::Value::Null);
    assert_eq!(dangling["skipped"], serde_json::json!(false));
    assert_eq!(
        dangling["message"],
        serde_json::json!("ADR-MISSING resolves to 0 files")
    );

    let uncovered: Vec<&serde_json::Value> = parsed
        .iter()
        .filter(|v| v["rule_id"] == serde_json::json!("HG-AC-UNCOVERED"))
        .collect();
    assert_eq!(uncovered.len(), 1, "{parsed:?}");
    let uncovered = uncovered[0];
    assert_eq!(uncovered["path"], serde_json::json!("docs/specs/SPEC-T.md"));
    assert_eq!(uncovered["line"], serde_json::Value::Null);
    assert!(
        uncovered["hint"].as_str().is_some_and(|h| !h.is_empty()),
        "{uncovered}"
    );
    assert_eq!(
        uncovered["suggested_command"],
        serde_json::json!("hkit verify --layer contract")
    );
    assert_eq!(uncovered["skipped"], serde_json::json!(false));
    assert!(
        uncovered["message"]
            .as_str()
            .is_some_and(|m| m.starts_with(concat!("SPEC", "-T:AC-1 has no"))),
        "{uncovered}"
    );

    let skipped: Vec<&serde_json::Value> = parsed
        .iter()
        .filter(|v| v["rule_id"] == serde_json::json!("HG-DOC-SKIPPED"))
        .collect();
    assert_eq!(skipped.len(), 1, "{parsed:?}");
    let skipped = skipped[0];
    assert_eq!(skipped["path"], serde_json::json!("specs/old.md"));
    assert_eq!(skipped["line"], serde_json::Value::Null);
    assert_eq!(skipped["hint"], serde_json::Value::Null);
    assert_eq!(skipped["suggested_command"], serde_json::Value::Null);
    assert_eq!(skipped["skipped"], serde_json::json!(true));
    assert!(
        skipped["message"]
            .as_str()
            .is_some_and(|m| m.contains("skipped")),
        "{skipped}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn human_contract_output_is_unchanged_without_json() {
    let dir = mixed_repo("human");
    let (_, findings) = collect_contract_findings(&dir, &LayerInputs::default());
    let log = format_contract_findings(&findings);
    assert!(
        log.contains(
            "[hkit HG-DOC-DANGLING] ADR-MISSING resolves to 0 files (docs/specs/SPEC-T.md)\n"
        ),
        "{log}"
    );
    assert!(
        log.contains(" | hint: ") && log.contains(" | run: hkit verify --layer contract\n"),
        "{log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn json_mode_keeps_fail_closed_and_skipped_informational_exit_codes() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let failing = mixed_repo("json-fail");
    let outcome = check_layers_detailed(&failing, LayerArg::Contract, &LayerInputs::default());
    assert!(!outcome.ok, "non-skipped finding must fail closed");
    assert!(!outcome.contract_findings.is_empty());
    assert_eq!(
        run_verify_with_mode(
            verify_options(LayerArg::Contract),
            &failing,
            OutputMode::Json,
        ),
        1,
        "JSON mode must keep non-skipped failure exit code"
    );
    let _ = fs::remove_dir_all(&failing);

    let skipped_only = temp_repo("json-skip");
    write(&skipped_only, "VISION_AND_MVP.md", VISION);
    write(
        &skipped_only,
        "harness.yaml",
        "version: 1\nproject_name: legacy\ncontract:\n  legacy: [\"specs/*.md\"]\n",
    );
    write(&skipped_only, "specs/old.md", "# WS1\n\nplain markdown\n");
    commit_all(&skipped_only);
    let (ok, findings) = collect_contract_findings(&skipped_only, &LayerInputs::default());
    assert!(ok, "skipped notes must stay informational: {findings:?}");
    assert!(!findings.is_empty());
    assert!(findings.iter().all(|f| f.skipped));
    assert_eq!(
        run_verify_with_mode(
            verify_options(LayerArg::Contract),
            &skipped_only,
            OutputMode::Json,
        ),
        0,
        "skipped-only JSON run must pass"
    );
    let _ = fs::remove_dir_all(&skipped_only);
}

#[test]
fn verify_json_flag_parses_with_layer_contract() {
    let parsed = Cli::try_parse_from([
        "hkit", "verify", "--layer", "contract", "--json", "--repo", ".",
    ]);
    let mut saw = false;
    if let Ok(cli) = parsed {
        if let Commands::Verify { json, layer, .. } = cli.command {
            saw = true;
            assert!(json, "--json must set the JSON flag");
            assert!(layer == LayerArg::Contract, "layer must parse as contract");
        }
    }
    assert!(saw, "verify --layer contract --json must parse");
}

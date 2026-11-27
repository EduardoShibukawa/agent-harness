use super::*;
use crate::{hook, verify};
use serde_json::Value;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-cfg-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn test_doctor_dream_plugin_compatibility_and_absent_safe() {
    let report = crate::dream_plugin_report;
    let mismatch = crate::dream_plugin_mismatch;
    let major = hkit_core::DREAM_CONTRACT_MAJOR;
    let ok = report(Some("path"), Some(major));
    assert_eq!(ok["present"], true);
    assert_eq!(ok["compatible"], true);
    assert_eq!(ok["contract_version"], major);
    assert!(!mismatch(&ok));
    assert!(mismatch(&report(Some("sibling"), Some(major + 1))));
    // A present plugin without a parseable version is incompatible, not absent.
    assert!(mismatch(&report(Some("data_ml_dir"), None)));
    let absent = report(None, None);
    assert_eq!(absent["present"], false);
    assert!(!mismatch(&absent), "absent plugin must not warn");

    // With no resolvable `data-ml` or installed tool, `doctor` still succeeds.
    let repo = temp_dir("dream-absent-repo");
    let home = temp_dir("dream-absent-home");
    let old_path = std::env::var_os("PATH");
    let old_dml = std::env::var_os("HKIT_DATA_ML_DIR");
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::env::set_var("PATH", "/usr/bin:/bin");
    std::env::remove_var("HKIT_DATA_ML_DIR");
    let code = run_doctor_with(&repo, Some(&home));
    match old_path {
        Some(value) => std::env::set_var("PATH", value),
        None => std::env::remove_var("PATH"),
    }
    match old_dml {
        Some(value) => std::env::set_var("HKIT_DATA_ML_DIR", value),
        None => std::env::remove_var("HKIT_DATA_ML_DIR"),
    }
    drop(_guard);
    assert_eq!(code, 0, "absent hkit-dream must not fail doctor");
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
}

// SPEC-H24:AC-2
#[test]
fn doctor_install_reports_build_sha_and_data_ml_source() {
    let repo = temp_dir("install-harness-repo");
    let home = temp_dir("install-home");
    let other = temp_dir("install-plain-repo");
    let _ = fs::create_dir_all(repo.join("crates/hkit-cli"));
    let _ = fs::create_dir_all(repo.join("data-ml"));
    let _ = fs::write(
        repo.join("crates/hkit-cli/Cargo.toml"),
        "[package]\nname='hkit-cli'\n",
    );
    let _ = fs::write(
        repo.join("data-ml/pyproject.toml"),
        "[project]\nname='hkit-data'\n",
    );
    let _ = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status();
    let _ = std::process::Command::new("git")
        .args(["add", "."])
        .current_dir(&repo)
        .status();
    let _ = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=hkit",
            "-c",
            "user.email=hkit@example.invalid",
            "commit",
            "-q",
            "-m",
            "init",
        ])
        .current_dir(&repo)
        .status();

    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old_path = std::env::var_os("PATH");
    let old_dml = std::env::var_os("HKIT_DATA_ML_DIR");
    std::env::set_var("PATH", "/usr/bin:/bin");
    std::env::remove_var("HKIT_DATA_ML_DIR");
    let install = doctor_install(&repo);
    let code = run_doctor_with(&repo, Some(&home));
    let plain = doctor_install(&other);
    match old_path {
        Some(v) => std::env::set_var("PATH", v),
        None => std::env::remove_var("PATH"),
    }
    match old_dml {
        Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
        None => std::env::remove_var("HKIT_DATA_ML_DIR"),
    }
    drop(_guard);

    assert_eq!(code, 0, "install must not change doctor's exit code");
    assert_eq!(install["data_ml_source"], "repo");
    assert_eq!(install["build_sha"], crate::cli::BUILD_SHA);
    if crate::cli::BUILD_SHA == "unknown" {
        assert!(install["stale"].is_null());
    } else {
        assert!(install["stale"].is_boolean());
    }
    assert!(plain["data_ml_source"].is_null());
    assert!(plain["stale"].is_null());
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&other);
}

#[test]
fn test_harness_yaml_attach_preserve_doctor_and_protected_paths_hook() {
    let dir = temp_dir("flow");
    let home = temp_dir("flow-home");
    let yaml = "version: 1\nproject_name: smoke-proj\nprotected_paths:\n  - data/\nstacks: [python]\nquota_threshold_pct: 88\n";
    let _ = fs::write(dir.join("harness.yaml"), yaml);
    let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='smoke'\n");
    let _ = fs::create_dir_all(dir.join(".agents"));
    let _ = fs::write(
        dir.join(".agents/hooks.json"),
        r#"{"orca-status": {"Stop": []}}"#,
    );

    let _ = fs::create_dir_all(dir.join(".claude"));
    let _ = fs::write(
        dir.join(".claude/settings.local.json"),
        r#"{"permissions": {"allow": ["Bash(ls)"]}, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "user-stop.sh"}]}]}}"#,
    );

    assert_eq!(run_attach_with_home(&dir, Some(&home)), 0);
    let claude: Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".claude/settings.local.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(claude["permissions"]["allow"][0], "Bash(ls)");
    assert_eq!(
        claude["hooks"]["Stop"][0]["hooks"][0]["command"],
        "user-stop.sh"
    );
    assert!(claude["hooks"]["Stop"][1]["hooks"][0]["command"]
        .as_str()
        .is_some_and(|c| c.starts_with("hkit hook stop")));
    let agents: Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".agents/hooks.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(agents["orca-status"]["Stop"], serde_json::json!([]));
    assert!(agents.get("hkit").is_some());
    assert!(dir.join(".opencode/plugins/hkit.ts").exists());
    assert_eq!(
        fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default(),
        yaml,
        "attach must never overwrite harness.yaml"
    );
    assert_eq!(run_doctor(&dir), 0);

    let deny_write = hook::run_hook_pre(
        None,
        Some("Write".to_string()),
        Some("data/raw.csv".to_string()),
        &dir,
    );
    assert_eq!(deny_write.decision, Decision::Deny);
    assert_eq!(deny_write.exit_code, 2);

    let allow_other = hook::run_hook_pre(
        Some("git status".to_string()),
        Some("Bash".to_string()),
        None,
        &dir,
    );
    assert_eq!(allow_other.decision, Decision::Allow);

    assert_eq!(run_detach(&dir), 0);
    assert!(
        dir.join("harness.yaml").exists(),
        "detach must keep harness.yaml"
    );
    let claude: Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".claude/settings.local.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(
        claude["permissions"]["allow"][0], "Bash(ls)",
        "detach keeps user config"
    );
    assert_eq!(claude["hooks"]["Stop"].as_array().map(Vec::len), Some(1));
    assert!(!dir.join(".opencode/plugins/hkit.ts").exists());
    let agents: Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".agents/hooks.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert!(agents.get("hkit").is_none(), "detach must drop hkit");
    assert!(
        agents.get("orca-status").is_some(),
        "detach must keep user keys"
    );
    assert!(!dir.join(".storage").exists());

    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 9\nproject_name: bad\nunknown: 1\n",
    );
    assert_eq!(
        run_attach_with_home(&dir, Some(&home)),
        1,
        "invalid harness.yaml must fail attach"
    );
    assert_eq!(run_doctor(&dir), 1, "invalid harness.yaml must fail doctor");
    assert_eq!(
        verify::run_verify_with(
            verify::VerifyOptions {
                diff: false,
                force: false,
                ratchet: false,
                update_ratchet: false,
                layer: crate::LayerArg::All,
                layers: crate::layers::LayerInputs::default(),
            },
            &dir,
        ),
        1,
        "invalid harness.yaml must fail verify"
    );
    // SPEC-H08:AC-1 — invalid config denies mutations but allows recovery commands.
    let deny_hook = hook::run_hook_pre(
        Some("touch x".to_string()),
        Some("Bash".to_string()),
        None,
        &dir,
    );
    assert_eq!(deny_hook.rule_id, "HG-CONFIG-INVALID");
    assert_eq!(deny_hook.exit_code, 2);
    let recovery_hook = hook::run_hook_pre(
        Some("git status".to_string()),
        Some("Bash".to_string()),
        None,
        &dir,
    );
    assert_eq!(recovery_hook.rule_id, "HG-CONFIG-RECOVERY");
    assert_eq!(recovery_hook.decision, Decision::Allow);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_attach_skips_hosts_installed_at_user_level_and_doctor_flags_duplicates() {
    let dir = temp_dir("dedup-repo");
    let home = temp_dir("dedup-home");
    let _ = fs::create_dir_all(home.join(".claude"));
    let _ = fs::create_dir_all(home.join(".pi"));
    assert_eq!(crate::user_adapters::run_install_user(Some(&home)), 0);

    assert_eq!(run_attach_with_home(&dir, Some(&home)), 0);
    for rel in [
        ".claude/settings.local.json",
        ".opencode/plugins/hkit.ts",
        ".pi/extensions/hkit.ts",
        ".agents/hooks.json",
    ] {
        assert!(!dir.join(rel).exists(), "{rel} would double-fire");
    }
    let adapters = doctor_adapters(&dir, Some(&home));
    assert_eq!(adapters["duplicates"], serde_json::json!([]));

    // A stale repo-local copy written before user-level install is reported, not hidden.
    let _ = fs::create_dir_all(dir.join(".opencode/plugins"));
    let _ = fs::write(dir.join(".opencode/plugins/hkit.ts"), "// stale");
    let adapters = doctor_adapters(&dir, Some(&home));
    assert_eq!(adapters["duplicates"], serde_json::json!(["opencode"]));
    assert!(adapter_warnings(&adapters)
        .iter()
        .any(|w| w.starts_with("opencode: hkit hooks active both")));
    assert_eq!(
        run_doctor_with(&dir, Some(&home)),
        0,
        "warnings never fail doctor"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_require_harness_yaml_fast_noop_when_absent() {
    let dir = temp_dir("no-harness");
    let payload = serde_json::json!({"hookEventName": "PreToolUse", "cwd": dir.to_string_lossy()});
    let repo = Path::new(".");
    let host = crate::HookHost::Antigravity;
    assert_eq!(
        hook::dispatch_pre((None, None, None), repo, host, true, Some(&payload)),
        0
    );
    assert_eq!(
        hook::dispatch_post(None, false, repo, host, true, Some(&payload)),
        0
    );
    assert_eq!(
        hook::dispatch_stop(repo, 3600, host, true, None, Some(&payload)),
        0
    );
    assert!(!dir.join(".storage/hook_state.json").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_run_init_generates_valid_harness_yaml_and_fails_closed_without_force() {
    let dir = temp_dir("init");
    let _ = fs::write(dir.join("Cargo.toml"), "[package]\nname='mini'\n");
    let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='mini'\n");

    assert_eq!(run_init(&dir, false), 0);
    let raw = fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default();
    let cfg = parse_harness_config(&raw);
    assert!(cfg.is_ok(), "generated harness.yaml must validate: {cfg:?}");
    assert!(raw.contains("stacks:"), "detected stacks must be written");
    assert_eq!(run_init(&dir, false), 1, "second run must fail closed");
    assert_eq!(run_init(&dir, true), 0, "--force must overwrite");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H15:AC-1
#[test]
fn cargo_test_env_has_no_agent_trace_sink() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    for key in ["HKIT_OTEL_JSONL", "TRACEPARENT", "TRACESTATE"] {
        let value = std::env::var(key).unwrap_or_default();
        assert!(
            value.trim().is_empty(),
            "{key} leaked into cargo test: {value}"
        );
    }
}

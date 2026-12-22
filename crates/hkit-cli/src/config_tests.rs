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
                update_baseline: false,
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

    assert_eq!(run_init(&dir, false, None), 0);
    let raw = fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default();
    let cfg = parse_harness_config(&raw);
    assert!(cfg.is_ok(), "generated harness.yaml must validate: {cfg:?}");
    assert!(raw.contains("stacks:"), "detected stacks must be written");
    assert_eq!(
        run_init(&dir, false, None),
        1,
        "second run must fail closed"
    );
    assert_eq!(run_init(&dir, true, None), 0, "--force must overwrite");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-4 — typed defaults, bounds, and fail-closed parsing.
#[test]
// SPEC-H31:AC-4 — typed context_map defaults, bounds and fail-closed parsing.
fn context_map_typed_defaults_bounds_and_unknown_fields() {
    let base = "version: 1\nproject_name: h31\ncontext_map:\n";
    let parsed = parse_harness_config(&format!("{base}  {{}}\n"));
    assert!(parsed.is_ok(), "typed defaults must parse: {parsed:?}");
    if let Ok(cfg) = parsed {
        let map = cfg.context_map.as_ref();
        assert!(map.is_some(), "context_map must be present");
        if let Some(map) = map {
            assert!(!map.enabled);
            assert_eq!(map.max_files, 12);
            assert_eq!(map.max_chars, 4000);
            assert_eq!(map.instruction_path, ".storage/h30_map.md");
        }
    }
    for bad in [
        "  max_files: 0\n",
        "  max_chars: 199\n",
        "  instruction_path: '   '\n",
        "  surprise: true\n",
    ] {
        let raw = format!("{base}{bad}");
        assert!(
            parse_harness_config(&raw).is_err(),
            "must fail closed: {bad}"
        );
    }
}

fn h31_cfg(enabled: bool) -> HarnessConfig {
    HarnessConfig {
        version: 1,
        project_name: "h31".into(),
        protected_paths: Vec::new(),
        stacks: None,
        verify_commands: std::collections::BTreeMap::new(),
        verify_rules: Vec::new(),
        post_checks: Vec::new(),
        slop_budget: hkit_core::SlopBudget::default(),
        quota_threshold_pct: 90,
        routing_overrides: hkit_core::RoutingOverrides::default(),
        self_improvement: serde_json::Value::Null,
        contract: hkit_core::ContractConfig::default(),
        profile: None,
        model_tier: None,
        intent: None,
        references: Vec::new(),
        non_goals: Vec::new(),
        context_budget: None,
        context_map: Some(hkit_core::ContextMapConfig {
            enabled,
            ..hkit_core::ContextMapConfig::default()
        }),
        features: Default::default(),
        completion_proof_auto_verify: Default::default(),
    }
}

// SPEC-H31:AC-5 — disabled config is a complete no-op.
#[test]
// SPEC-H31:AC-5 — the setup hook writes only when enabled and merges fail closed.
fn symbol_map_setup_disabled_is_a_complete_noop() {
    let dir = temp_dir("symbol-map-off");
    let _ = fs::write(dir.join("a.rs"), "pub fn alpha() {}\n");
    assert_eq!(run_symbol_map_setup(&dir, &h31_cfg(false)), 0);
    assert!(!dir.join(".storage/h30_map.md").exists());
    assert!(!dir.join(".opencode/opencode.json").exists());
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-5 — generate the map and merge a deduped absolute path.
#[test]
fn symbol_map_setup_writes_and_merges_absolute_deduped_path() {
    let dir = temp_dir("symbol-map-on");
    let _ = fs::write(dir.join("a.rs"), "pub fn alpha() {}\n");
    let abs = canonical_repo(&dir)
        .join(".storage/h30_map.md")
        .to_string_lossy()
        .to_string();
    let _ = fs::create_dir_all(dir.join(".opencode"));
    let _ = fs::write(
        dir.join(".opencode/opencode.json"),
        format!("{{\"model\":\"x\",\"instructions\":[\"{abs}\"]}}"),
    );
    assert_eq!(run_symbol_map_setup(&dir, &h31_cfg(true)), 0);
    assert!(dir.join(".storage/h30_map.md").exists());
    let raw = fs::read_to_string(dir.join(".opencode/opencode.json")).unwrap_or_default();
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let list = value["instructions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(list.len(), 1, "instruction path must be deduped");
    assert_eq!(list[0].as_str(), Some(abs.as_str()));
    assert_eq!(value["model"].as_str(), Some("x"), "other keys preserved");
    assert!(raw.contains("\n  \"instructions\""), "2-space indent");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-5 — malformed opencode.json fails closed without overwriting.
#[test]
fn symbol_map_setup_fails_closed_on_malformed_json() {
    for bad in [
        "[]",
        "{\"instructions\":\"nope\"}",
        "{\"instructions\":[1]}",
        "not json",
    ] {
        let dir = temp_dir("symbol-map-bad");
        let _ = fs::write(dir.join("a.rs"), "pub fn alpha() {}\n");
        let _ = fs::create_dir_all(dir.join(".opencode"));
        let path = dir.join(".opencode/opencode.json");
        let _ = fs::write(&path, bad);
        assert_eq!(run_symbol_map_setup(&dir, &h31_cfg(true)), 1);
        assert_eq!(
            fs::read_to_string(&path).unwrap_or_default(),
            bad,
            "must not overwrite: {bad}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

// SPEC-H31:AC-5 — doctor reports symbol_map inside a serializable JSON payload.
#[test]
fn doctor_symbol_map_payload_has_enabled_path_and_chars() {
    let dir = temp_dir("symbol-map-doctor");
    let report = doctor_symbol_map(&canonical_repo(&dir), Some(&h31_cfg(true)));
    assert_eq!(report["enabled"], true);
    assert_eq!(report["chars"], 4000);
    let path = report["path"].as_str().unwrap_or("");
    assert_eq!(
        path,
        canonical_repo(&dir)
            .join(".storage/h30_map.md")
            .to_string_lossy()
    );
    assert!(
        serde_json::to_string(&report).is_ok(),
        "must stay valid JSON"
    );
    let absent = doctor_symbol_map(&dir, None);
    assert_eq!(absent["enabled"], false);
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

// SPEC-H38:AC-1 — the five groups parse, safety/routing/offline_tools and bad modes fail closed.
#[test]
fn spec_h38_ac1_feature_modes_parse_and_fail_closed() -> Result<(), String> {
    let yaml = "version: 1\nproject_name: f\nfeatures:\n  completion_proof: deny\n  anti_loop: shadow\n  sdlc_discipline: deny\n  code_quality: deny\n  context_economy: off\n";
    let cfg = parse_harness_config(yaml).map_err(|e| format!("must parse: {e}"))?;
    assert_eq!(
        cfg.features.completion_proof,
        hkit_core::features::Mode::Deny
    );
    assert_eq!(cfg.features.anti_loop, hkit_core::features::Mode::Shadow);
    assert_eq!(
        cfg.features.sdlc_discipline,
        hkit_core::features::Mode::Deny
    );
    assert_eq!(cfg.features.code_quality, hkit_core::features::Mode::Deny);
    assert_eq!(cfg.features.context_economy, hkit_core::features::Mode::Off);

    for bad in [
        "features:\n  safety: off\n",
        "features:\n  routing: off\n",
        "features:\n  offline_tools: deny\n",
        "features:\n  made_up: off\n",
        "features:\n  anti_loop: warn\n",
    ] {
        let doc = format!("version: 1\nproject_name: bad\n{}", bad);
        assert!(parse_harness_config(&doc).is_err(), "must fail: {doc}");
    }

    let none = parse_harness_config("version: 1\nproject_name: n\n")
        .map_err(|e| format!("default config: {e}"))?;
    assert_eq!(none.features, hkit_core::FeatureModes::default());
    Ok(())
}

// SPEC-H38:AC-1 — `hkit doctor` prints the effective modes and the env overrides.
#[test]
fn doctor_json_reports_features_and_env() -> Result<(), String> {
    let dir = temp_dir("doc-json");
    let home = temp_dir("doc-json-home");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: smoke\nfeatures:\n  anti_loop: shadow\n",
    );
    let report = doctor_payload(&dir, Some(&home));
    let f = &report["harness_yaml"]["features"];
    assert!(f.is_object(), "features must be object");
    for k in [
        "completion_proof",
        "anti_loop",
        "sdlc_discipline",
        "code_quality",
        "context_economy",
    ] {
        assert!(f.get(k).is_some(), "missing group {k}");
    }
    assert_eq!(f["anti_loop"], "shadow");
    let env = &report["feature_env"];
    assert!(env.is_object(), "feature_env must be object");
    for k in ["HKIT_LOOP_SHELL", "HKIT_HINTS", "HKIT_AUTO_VERIFY"] {
        assert!(env.get(k).is_some(), "missing env {k}");
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&home);
    Ok(())
}

// SPEC-H42:AC-1 SPEC-H42:AC-3 — every host reports its foreign-repo layer and its store
// layer (`lexical-only`, since no host ships a native store layer), plus shim integrity,
// `sandbox_exec`, `nested` and the roots the profile covers.
#[test]
fn doctor_reports_bronze_os_with_temp_home_and_path() -> Result<(), String> {
    let dir = temp_dir("doc-bos");
    let home = temp_dir("doc-bos-home");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    fs::create_dir_all(home.join(".claude")).map_err(|e| e.to_string())?;
    fs::write(
        bin.join("claude"),
        "#!/bin/sh\nHKIT_AGENT_SHIM=claude\necho hi\n",
    )
    .map_err(|e| e.to_string())?;
    fs::write(
        home.join(".claude/settings.json"),
        "{\"sandbox\":{\"enabled\":true}}",
    )
    .map_err(|e| e.to_string())?;
    fs::write(dir.join("harness.yaml"), "version: 1\nproject_name: t\n")
        .map_err(|e| e.to_string())?;

    let path = format!("{}:/usr/bin:/bin", bin.to_string_lossy());
    let b = crate::bronze_os::doctor_object_with(
        &dir,
        Some(&home),
        false,
        std::ffi::OsStr::new(&path),
        false,
    );
    assert!(b["hosts"].is_object());
    assert_eq!(
        b["hosts"]["antigravity"]["stores"].as_str(),
        Some("lexical-only")
    );
    assert!(b["hosts"]["antigravity"]["foreign_repos"]
        .as_str()
        .is_some());
    assert_eq!(b["claude_sandbox_conflict"].as_bool(), Some(true));
    assert!(b["sandbox_exec"].as_str().is_some());
    assert!(matches!(
        b["layer"].as_str(),
        Some("on" | "off" | "unavailable")
    ));
    assert!(matches!(
        b["nested"].as_str(),
        Some("true" | "false" | "unknown")
    ));
    assert!(b["roots"].is_array());
    assert_eq!(
        b["path_shims"]["claude"]["is_our_shim"].as_bool(),
        Some(true)
    );
    assert_eq!(
        b["path_shims"]["claude"]["agent_real_set"].as_bool(),
        Some(false)
    );

    let b2 = crate::bronze_os::doctor_object_with(
        &dir,
        Some(&home),
        true,
        std::ffi::OsStr::new(&path),
        true,
    );
    assert_eq!(
        b2["path_shims"]["claude"]["agent_real_set"].as_bool(),
        Some(true)
    );
    assert_eq!(b2["layer"].as_str(), Some("off"));
    assert!(doctor_payload(&dir, Some(&home))["bronze_os"].is_object());

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&home);
    Ok(())
}

#[test]
fn doctor_bronze_os_warns_on_agent_real_and_sandbox_conflict() {
    let payload = serde_json::json!({
        "layer": "on",
        "path_shims": {
            "claude": {"is_our_shim": true, "agent_real_set": true},
            "codex": {"is_our_shim": true, "agent_real_set": false}
        },
        "claude_sandbox_conflict": true
    });
    assert_eq!(
        bronze_os_warnings(&payload),
        vec![
            "bronze_os: HKIT_AGENT_REAL is set for claude".to_string(),
            "bronze_os: Claude sandbox.enabled is true; every Bash call fails under the Bronze profile (exit 71)".to_string(),
        ]
    );
    let clean =
        serde_json::json!({"layer": "on", "path_shims": {}, "claude_sandbox_conflict": false});
    assert!(bronze_os_warnings(&clean).is_empty());
    for layer in ["off", "unavailable"] {
        let payload = serde_json::json!({
            "layer": layer,
            "path_shims": {},
            "claude_sandbox_conflict": false
        });
        assert_eq!(
            bronze_os_warnings(&payload),
            vec![format!(
                "bronze_os: layer {layer}; foreign repos are lexical-only for every host"
            )]
        );
    }
}

#[test]
fn test_run_init_detects_layer_surfaces_but_wires_only_on_explicit_layers() {
    let dir = temp_dir("init-layers");
    let _ = fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname='mini'\ndependencies=[\"fastapi\"]\n[project.scripts]\nlb = \"main:main\"\n",
    );
    let _ = fs::write(dir.join("main.py"), "import argparse\n");
    let _ = fs::write(
        dir.join("server.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n",
    );
    let _ = fs::write(dir.join("index.html"), "<html></html>\n");
    let _ = fs::write(dir.join("app.js"), "console.log(1)\n");
    let _ = fs::write(
        dir.join("spec.md"),
        "# Spec\n\n## Design\n\n```yaml probes\n- argv: [python, main.py]\n```\n",
    );

    assert_eq!(run_init(&dir, false, None), 0);
    let raw = fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default();
    assert!(
        !raw.contains("verify_rules:"),
        "default init must not auto-wire layer rules: {raw}"
    );
    let detected = detect_repo_layers(&dir);
    assert!(
        detected.contains(&"cli") && detected.contains(&"ui") && detected.contains(&"api"),
        "cli/ui/api must be detected: {detected:?}"
    );
    assert!(
        !detected.contains(&"etl"),
        "no etl surface here: {detected:?}"
    );
    assert_eq!(
        find_cli_spec(&dir)
            .and_then(|p| p.to_str().map(str::to_string))
            .as_deref(),
        Some("spec.md")
    );

    assert_eq!(
        run_init(&dir, true, Some("bogus")),
        1,
        "unknown layer fails closed"
    );
    assert_eq!(run_init(&dir, true, Some("cli,ui")), 0);
    let raw = fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default();
    let cfg = parse_harness_config(&raw);
    assert!(cfg.is_ok(), "generated harness.yaml must validate: {cfg:?}");
    assert!(raw.contains("hkit verify --layer ui --repo ."), "{raw}");
    assert!(
        raw.contains("hkit verify --layer cli --cli-spec spec.md --repo ."),
        "{raw}"
    );
    assert!(!raw.contains(".venv"), "rules must use hkit on PATH: {raw}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
// SPEC-H72:AC-2 SPEC-H72:AC-3
fn harness_config_resolves_dot_harness_root_and_app_override() {
    let root = temp_dir("dot-harness");
    let app = root.join("apps/foo");
    let _ = fs::create_dir_all(root.join(".harness/apps/foo"));
    let _ = fs::create_dir_all(&app);
    let _ = fs::write(
        root.join(".harness/config.yaml"),
        "version: 1\nproject_name: root-app\n",
    );
    let _ = fs::write(
        root.join(".harness/apps/foo/config.yaml"),
        "version: 1\nproject_name: foo-app\n",
    );
    let root_cfg = load_harness_config(&root).ok().flatten();
    let app_cfg = load_harness_config(&app).ok().flatten();
    assert_eq!(
        root_cfg.map(|c| c.project_name),
        Some("root-app".to_string())
    );
    assert_eq!(app_cfg.map(|c| c.project_name), Some("foo-app".to_string()));
    let _ = fs::remove_dir_all(&root);
}

#[test]
// SPEC-H72:AC-1
fn harness_config_legacy_harness_yaml_still_loads() {
    let dir = temp_dir("legacy-yaml");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: legacy\n",
    );
    let cfg = load_harness_config(&dir).ok().flatten();
    assert_eq!(cfg.map(|c| c.project_name), Some("legacy".to_string()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
// SPEC-H72:AC-2
fn harness_config_merge_overrides_app_craft_and_keeps_root_only_fields() {
    let root = temp_dir("merge-craft");
    let app = root.join("apps/foo");
    let _ = fs::create_dir_all(root.join(".harness/apps/foo"));
    let _ = fs::create_dir_all(&app);
    let _ = fs::write(
        root.join(".harness/config.yaml"),
        "version: 1\nproject_name: root-app\nprofile: middle\nstacks: [rust]\nquota_threshold_pct: 85\nslop_budget:\n  scan_roots: [src]\nrouting_overrides:\n  prefer_providers: [cent-ai]\n",
    );
    let _ = fs::write(
        root.join(".harness/apps/foo/config.yaml"),
        "project_name: foo-app\nprofile: local\nstacks: [python]\nverify_commands:\n  python: [\"uv run pytest -q\"]\n",
    );
    let loaded = load_harness_config(&app);
    assert!(loaded.is_ok(), "merged config must load: {loaded:?}");
    let cfg = loaded.ok().flatten();
    assert!(cfg.is_some(), "merged config must be present");
    let Some(cfg) = cfg else {
        return;
    };
    assert_eq!(
        cfg.project_name, "foo-app",
        "app project_name overrides root"
    );
    assert_eq!(cfg.stacks, Some(vec!["python".to_string()]));
    assert_eq!(cfg.profile.as_deref(), Some("local"));
    assert_eq!(cfg.verify_commands.get("python").map(Vec::len), Some(1));
    assert_eq!(cfg.quota_threshold_pct, 85, "root-only field must survive");
    assert_eq!(cfg.slop_budget.scan_roots, vec!["src".to_string()]);
    assert_eq!(
        cfg.routing_overrides.prefer_providers,
        vec!["cent-ai".to_string()]
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
// SPEC-H72:AC-5
fn harness_config_merge_unions_protected_paths_and_contract_legacy() {
    let root = temp_dir("merge-floor");
    let app = root.join("apps/foo");
    let root_cfg = root.join(".harness/config.yaml");
    let app_cfg = root.join(".harness/apps/foo/config.yaml");
    let _ = fs::create_dir_all(root.join(".harness/apps/foo"));
    let _ = fs::create_dir_all(&app);
    let _ = fs::write(
        &root_cfg,
        "version: 1\nproject_name: root-app\nprotected_paths: [opencode.db, .claude/projects]\ncontract:\n  legacy: [SPEC-H01, SPEC-H02]\n  vision: docs/VISION.md\n",
    );
    let _ = fs::write(
        &app_cfg,
        "project_name: foo-app\nprotected_paths: [.claude/projects, packages/foo/native.db]\ncontract:\n  legacy: [SPEC-H02, SPEC-H03]\n",
    );
    let loaded = load_harness_config(&app);
    assert!(loaded.is_ok(), "merged config must load: {loaded:?}");
    let cfg = loaded.ok().flatten();
    assert!(cfg.is_some(), "merged config must be present");
    let Some(cfg) = cfg else {
        return;
    };
    assert_eq!(
        cfg.protected_paths,
        vec![
            "opencode.db".to_string(),
            ".claude/projects".to_string(),
            "packages/foo/native.db".to_string(),
        ],
        "root protected paths first, deduped, app cannot remove them"
    );
    assert_eq!(
        cfg.contract.legacy,
        vec![
            "SPEC-H01".to_string(),
            "SPEC-H02".to_string(),
            "SPEC-H03".to_string(),
        ],
        "contract.legacy must be unioned"
    );
    assert_eq!(cfg.contract.vision.as_deref(), Some("docs/VISION.md"));

    // Without `legacy` in the app contract, the root legacy exemptions stay.
    let _ = fs::write(
        &app_cfg,
        "project_name: foo-app\ncontract:\n  vision: docs/APP_VISION.md\n",
    );
    let cfg = load_harness_config(&app).ok().flatten();
    assert_eq!(
        cfg.as_ref().map(|c| c.contract.legacy.clone()),
        Some(vec!["SPEC-H01".to_string(), "SPEC-H02".to_string()])
    );
    assert_eq!(
        cfg.and_then(|c| c.contract.vision),
        Some("docs/APP_VISION.md".to_string())
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
// SPEC-H72:AC-4
fn harness_config_merge_invalid_app_fails_closed() {
    let root = temp_dir("merge-invalid");
    let app = root.join("apps/foo");
    let _ = fs::create_dir_all(root.join(".harness/apps/foo"));
    let _ = fs::create_dir_all(&app);
    let _ = fs::write(
        root.join(".harness/config.yaml"),
        "version: 1\nproject_name: root-app\n",
    );
    let app_cfg = root.join(".harness/apps/foo/config.yaml");
    for bad in [
        "project_name: foo-app\nquota_threshold_pct: 0\n",
        "project_name: foo-app\nunknown_field: true\n",
        "project_name: foo-app\nstacks: [Go]\n",
        "project_name: foo-app\nverify_commands:\n  python: []\n",
        "project_name: [unterminated\n",
    ] {
        let _ = fs::write(&app_cfg, bad);
        let result = load_harness_config(&app);
        assert!(
            result.is_err(),
            "invalid app config must fail closed: {bad}"
        );
    }
    let _ = fs::write(&app_cfg, "project_name: foo-app\nquota_threshold_pct: 0\n");
    let err = match load_harness_config(&app) {
        Ok(_) => String::new(),
        Err(e) => e,
    };
    assert!(
        err.contains("merged") && err.contains("quota_threshold_pct"),
        "error must be clear: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}

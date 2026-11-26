use super::*;
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-ua-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn test_install_user_preserves_orca_status_and_uninstall_removes_only_hkit() {
    let home = temp_dir("user-home");
    let hooks = home.join(".gemini/config/hooks.json");
    let _ = fs::create_dir_all(home.join(".gemini/config"));
    let _ = fs::write(&hooks, r#"{"orca-status": {"Stop": []}}"#);
    let _ = fs::create_dir_all(home.join(".opencode/bin"));
    let _ = fs::write(
        home.join(".opencode/bin/opencode"),
        "#!/bin/sh\necho FAKE \"$@\"\n",
    );

    assert_eq!(run_install_user(Some(&home)), 0);
    let value: Value =
        serde_json::from_str(&fs::read_to_string(&hooks).unwrap_or_default()).unwrap_or_default();
    assert_eq!(value["orca-status"]["Stop"], serde_json::json!([]));
    assert!(
        value.get("hkit").is_some(),
        "install must merge the hkit key"
    );
    assert!(home.join(".config/opencode/plugins/hkit.ts").exists());
    assert!(home.join(".pi/agent/extensions/hkit.ts").exists());

    assert_eq!(run_uninstall_user(Some(&home)), 0);
    let value: Value =
        serde_json::from_str(&fs::read_to_string(&hooks).unwrap_or_default()).unwrap_or_default();
    assert!(value.get("hkit").is_none());
    assert!(value.get("orca-status").is_some(), "user keys must survive");
    assert!(!home.join(".config/opencode/plugins/hkit.ts").exists());
    assert!(!home.join(".pi/agent/extensions/hkit.ts").exists());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_install_user_fails_closed_on_corrupt_hooks_json() {
    let home = temp_dir("corrupt-home");
    let hooks = home.join(".gemini/config/hooks.json");
    let _ = fs::create_dir_all(home.join(".gemini/config"));
    let _ = fs::create_dir_all(home.join(".opencode/bin"));
    let _ = fs::write(home.join(".opencode/bin/opencode"), "#!/bin/sh\n");
    let _ = fs::write(&hooks, "{not json");
    assert_eq!(run_install_user(Some(&home)), 1);
    assert!(!home.join(".config/opencode/plugins/hkit.ts").exists());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_doctor_adapters_reports_false_without_local_or_user_adapters() {
    let repo = temp_dir("doctor-missing-repo");
    let home = temp_dir("doctor-missing-home");
    let adapters = doctor_adapters(&repo, Some(&home));
    for key in ["opencode", "pi", "user_hooks", "opencode_shim"] {
        assert_eq!(
            adapters[key],
            serde_json::json!(false),
            "{key} must be false"
        );
    }
    assert_eq!(
        crate::config::run_doctor_with(&repo, Some(&home)),
        0,
        "missing adapters must not fail doctor"
    );
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_doctor_adapters_detects_user_level_installs_and_succeeds() {
    let repo = temp_dir("doctor-user-repo");
    let home = temp_dir("doctor-user-home");
    let _ = fs::create_dir_all(home.join(".opencode/bin"));
    let _ = fs::write(
        home.join(".opencode/bin/opencode"),
        "#!/bin/sh\necho FAKE \"$@\"\n",
    );
    assert_eq!(run_install_user(Some(&home)), 0);
    assert!(
        home.join(".opencode/bin/opencode.real").exists(),
        "install must rename the real opencode binary"
    );

    let adapters = doctor_adapters(&repo, Some(&home));
    for key in ["opencode", "pi", "user_hooks", "opencode_shim"] {
        assert_eq!(adapters[key], serde_json::json!(true), "{key} must be true");
    }
    assert_eq!(crate::config::run_doctor_with(&repo, Some(&home)), 0);
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap_or_default()).unwrap_or_default()
}

const ORCA_CODEX: &str = r#"{"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": ": orca-agent-hook-form=2"}]}], "Stop": [{"hooks": [{"type": "command", "command": ": orca-stop"}]}]}}"#;

#[test]
fn test_claude_merge_appends_preserves_foreign_and_is_idempotent_with_one_backup() {
    let home = temp_dir("claude-merge");
    let settings = home.join(".claude/settings.json");
    let _ = fs::create_dir_all(home.join(".claude"));
    let original = r#"{"permissions": {"allow": ["Bash(ls)"]}, "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "orca-pre.sh"}]}, {"matcher": "Bash", "hooks": [{"type": "command", "command": "hkit hook pre"}]}]}}"#;
    let _ = fs::write(&settings, original);

    assert!(merge_hkit_hooks(&settings, CLAUDE_SETTINGS_TEMPLATE, true).is_ok());
    let first = fs::read_to_string(&settings).unwrap_or_default();
    let value = read_json(&settings);
    assert_eq!(value["permissions"]["allow"][0], "Bash(ls)");
    let pre = value["hooks"]["PreToolUse"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        pre.len(),
        3,
        "legacy hkit group is replaced in place; the AskUserQuestion group is appended"
    );
    assert_eq!(pre[2]["matcher"], "AskUserQuestion");
    assert_eq!(
        pre[0]["hooks"][0]["command"], "orca-pre.sh",
        "foreign group keeps index 0"
    );
    assert_eq!(
        pre[1]["hooks"][0]["command"],
        "hkit hook pre --host claude --require-harness-yaml"
    );
    assert_eq!(
        read_signature(&settings),
        signature(&parse_object(CLAUDE_SETTINGS_TEMPLATE).unwrap_or_default())
    );

    assert!(merge_hkit_hooks(&settings, CLAUDE_SETTINGS_TEMPLATE, true).is_ok());
    assert_eq!(
        fs::read_to_string(&settings).unwrap_or_default(),
        first,
        "idempotent"
    );
    assert_eq!(
        fs::read_to_string(home.join(".claude/settings.json.hkit.bak")).unwrap_or_default(),
        original,
        "backup keeps the pre-hkit content and is written once"
    );

    assert!(remove_hkit_hooks(&settings, true).is_ok());
    let value = read_json(&settings);
    assert_eq!(value["permissions"]["allow"][0], "Bash(ls)");
    assert_eq!(
        value["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "orca-pre.sh"
    );
    assert_eq!(
        value["hooks"]["PreToolUse"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(
        value["hooks"].get("Stop").is_none(),
        "events hkit emptied are pruned"
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_merge_fails_closed_on_invalid_json_and_leaves_file_untouched() {
    let home = temp_dir("claude-invalid");
    let settings = home.join(".claude/settings.json");
    let _ = fs::create_dir_all(home.join(".claude"));
    let _ = fs::write(&settings, "{broken");
    assert!(merge_hkit_hooks(&settings, CLAUDE_SETTINGS_TEMPLATE, true).is_err());
    assert!(remove_hkit_hooks(&settings, true).is_err());
    assert_eq!(fs::read_to_string(&settings).unwrap_or_default(), "{broken");
    assert!(!home.join(".claude/settings.json.hkit.bak").exists());
    let _ = fs::write(&settings, r#"{"hooks": []}"#);
    assert!(merge_hkit_hooks(&settings, CLAUDE_SETTINGS_TEMPLATE, true).is_err());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_uninstall_deletes_hook_file_only_when_nothing_else_remains() {
    let home = temp_dir("claude-empty");
    let settings = home.join(".claude/settings.json");
    assert!(merge_hkit_hooks(&settings, CLAUDE_SETTINGS_TEMPLATE, true).is_ok());
    assert!(settings.exists());
    assert!(remove_hkit_hooks(&settings, true).is_ok());
    assert!(
        !settings.exists(),
        "file hkit created is removed once empty"
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_codex_install_appends_after_orca_and_never_touches_trust_state() {
    let home = temp_dir("codex-append");
    let codex = home.join(".codex");
    let _ = fs::create_dir_all(&codex);
    let _ = fs::write(codex.join("hooks.json"), ORCA_CODEX);
    let config = "[hooks.state.\"X:pre_tool_use:0:0\"]\ntrusted_hash = \"abc\"\n";
    let _ = fs::write(codex.join("config.toml"), config);

    assert_eq!(run_install_user(Some(&home)), 0);
    let value = read_json(&codex.join("hooks.json"));
    let pre = value["hooks"]["PreToolUse"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(pre.len(), 2);
    assert_eq!(
        pre[0]["hooks"][0]["command"], ": orca-agent-hook-form=2",
        "Orca stays at :0:0"
    );
    assert_eq!(
        pre[1]["hooks"][0]["command"],
        "hkit hook pre --host codex --require-harness-yaml"
    );
    assert_eq!(
        value["hooks"]["Stop"][0]["hooks"][0]["command"],
        ": orca-stop"
    );
    assert_eq!(
        value["hooks"]["PostCompact"][0]["hooks"][0]["command"],
        "hkit hook post --host codex --require-harness-yaml"
    );
    assert_eq!(
        fs::read_to_string(codex.join("config.toml")).unwrap_or_default(),
        config,
        "config.toml (trusted_hash / bypass_hook_trust) is never modified"
    );
    assert!(codex.join("hooks.json.hkit.bak").exists());

    assert_eq!(run_uninstall_user(Some(&home)), 0);
    assert_eq!(
        read_json(&codex.join("hooks.json")),
        read_json_str(ORCA_CODEX)
    );
    let _ = fs::remove_dir_all(&home);
}

fn read_json_str(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_default()
}

#[test]
fn test_codex_trust_audit_reports_absent_untrusted_and_trusted() {
    let home = temp_dir("codex-trust");
    let codex = home.join(".codex");
    assert_eq!(codex_trust(&home), "absent", "no hooks.json");
    let _ = fs::create_dir_all(&codex);
    let _ = fs::write(codex.join("hooks.json"), ORCA_CODEX);
    assert_eq!(codex_trust(&home), "absent", "only foreign hooks");

    assert!(merge_hkit_hooks(&codex.join("hooks.json"), CODEX_HOOKS_TEMPLATE, true).is_ok());
    assert_eq!(codex_trust(&home), "untrusted", "no state sections yet");
    let adapters = doctor_adapters(&home, Some(&home));
    assert_eq!(adapters["codex_hooks"], "untrusted");
    assert!(adapter_warnings(&adapters)
        .iter()
        .any(|w| w.contains("run `codex` once")));

    let path = codex.join("hooks.json").display().to_string();
    let mut config = String::new();
    // hkit groups were appended at index 1 (after Orca) for Pre/Stop and index 0 for the rest.
    for (event, group) in [
        ("pre_tool_use", 1),
        ("post_tool_use", 0),
        ("post_compact", 0),
        ("stop", 1),
    ] {
        config.push_str(&format!(
            "[hooks.state.\"{path}:{event}:{group}:0\"]\ntrusted_hash = \"h\"\n\n"
        ));
    }
    let _ = fs::write(codex.join("config.toml"), &config);
    assert_eq!(codex_trust(&home), "trusted");

    // A state section without trusted_hash must not count.
    let _ = fs::write(
        codex.join("config.toml"),
        config.replace(
            "trusted_hash = \"h\"\n\n[hooks.state.\"",
            "other = 1\n\n[hooks.state.\"",
        ),
    );
    assert_eq!(codex_trust(&home), "untrusted");
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn test_doctor_reports_drift_and_missing_claude_user_hooks() {
    let repo = temp_dir("drift-repo");
    let home = temp_dir("drift-home");
    let _ = fs::create_dir_all(home.join(".claude"));
    assert_eq!(run_install_user(Some(&home)), 0);
    let adapters = doctor_adapters(&repo, Some(&home));
    assert_eq!(adapters["claude_user"], true);
    assert_eq!(adapters["drift"], serde_json::json!([]));

    let _ = fs::write(home.join(PI_USER_REL), "// edited");
    let settings = home.join(".claude/settings.json");
    let drifted = fs::read_to_string(&settings)
        .unwrap_or_default()
        .replace("--host claude", "--host old");
    let _ = fs::write(&settings, drifted);
    let adapters = doctor_adapters(&repo, Some(&home));
    assert_eq!(adapters["drift"], serde_json::json!(["claude", "pi"]));
    assert!(adapter_warnings(&adapters)
        .iter()
        .any(|w| w.starts_with("claude: user-level adapter drifted")));
    assert_eq!(doctor_adapters(&repo, None)["claude_user"], false);
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&home);
}

#[cfg(unix)]
#[test]
fn test_merge_preserves_file_mode_and_symlinked_dotfile() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let home = temp_dir("mode-symlink");
    let real = home.join("dotfiles/settings.json");
    let link = home.join(".claude/settings.json");
    let _ = fs::create_dir_all(home.join("dotfiles"));
    let _ = fs::create_dir_all(home.join(".claude"));
    let _ = fs::write(&real, r#"{"permissions": {"allow": []}}"#);
    let _ = fs::set_permissions(&real, fs::Permissions::from_mode(0o600));
    let _ = symlink(&real, &link);

    assert!(merge_hkit_hooks(&link, CLAUDE_SETTINGS_TEMPLATE, true).is_ok());
    assert!(
        fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()),
        "link kept"
    );
    assert!(
        !read_signature(&real).is_empty(),
        "write lands on the link target"
    );
    let mode = fs::metadata(&real)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0);
    assert_eq!(mode, 0o600, "private settings must not be loosened");
    assert!(home.join("dotfiles/settings.json.hkit.bak").exists());
    let _ = fs::remove_dir_all(&home);
}

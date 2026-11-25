//! Thin imperative CLI shell for `harness.yaml`, `attach`/`detach`, and `doctor`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::skills::{install_skills, uninstall_skills};
use crate::{canonical_repo, run_cmd_in};
use hkit_core::{parse_harness_config, parse_orca_account_list_json, Decision, HarnessConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CLAUDE_SETTINGS_TEMPLATE: &str = include_str!("../../../adapters/claude_settings.json");
const OPENCODE_PLUGIN_TEMPLATE: &str = include_str!("../../../adapters/opencode_plugin.ts");
const PI_EXTENSION_TEMPLATE: &str = include_str!("../../../adapters/pi_extension.ts");
const ANTIGRAVITY_HOOKS_TEMPLATE: &str = include_str!("../../../adapters/antigravity_hooks.json");
#[derive(Serialize, Deserialize)]
struct AttachManifest {
    existed_storage_before: bool,
    installed_files: Vec<String>,
}

/// Load and fail-closed validate `harness.yaml` from `repo`, returning `Ok(None)` when absent.
pub(crate) fn load_harness_config(repo: &Path) -> Result<Option<HarnessConfig>, String> {
    let path = repo.join("harness.yaml");
    if !path.exists() {
        return Ok(None);
    }
    let raw =
        fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    parse_harness_config(&raw).map(Some)
}

/// Install host adapters and `.storage/` in `repo_path`, validating `harness.yaml` if present
/// without ever overwriting user config.
pub(crate) fn run_attach(repo_path: &Path) -> u8 {
    if !repo_path.exists() {
        eprintln!("target repo path does not exist: {}", repo_path.display());
        return 1;
    }
    let repo_abs = canonical_repo(repo_path);
    let config_state = match load_harness_config(&repo_abs) {
        Ok(Some(cfg)) => format!("valid ({})", cfg.project_name),
        Ok(None) => "absent (using defaults)".to_string(),
        Err(err) => {
            eprintln!("FAIL [HG-CONFIG-INVALID] {err}");
            return 1;
        }
    };
    let storage_dir = repo_abs.join(".storage");
    let existed_storage_before = storage_dir.exists();
    for sub in ["receipts", "reports"] {
        if let Err(e) = fs::create_dir_all(storage_dir.join(sub)) {
            eprintln!("failed to create .storage/{sub}: {e}");
            return 1;
        }
    }
    let targets = [
        (".claude/settings.local.json", CLAUDE_SETTINGS_TEMPLATE),
        (".opencode/plugins/hkit.ts", OPENCODE_PLUGIN_TEMPLATE),
        (".pi/extensions/hkit.ts", PI_EXTENSION_TEMPLATE),
    ];
    let mut installed_files = Vec::new();
    for (rel, content) in targets {
        let dest = repo_abs.join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("failed to create {}: {e}", parent.display());
                return 1;
            }
        }
        if let Err(e) = fs::write(&dest, content) {
            eprintln!("failed to write {}: {e}", dest.display());
            return 1;
        }
        installed_files.push(rel.to_string());
    }
    if let Err(e) = merge_json_keys(
        &repo_abs.join(".agents/hooks.json"),
        ANTIGRAVITY_HOOKS_TEMPLATE,
    ) {
        eprintln!("failed to merge .agents/hooks.json: {e}");
        return 1;
    }
    installed_files.push(".agents/hooks.json".to_string());
    let manifest = AttachManifest {
        existed_storage_before,
        installed_files,
    };
    if let Ok(json) = serde_json::to_string_pretty(&manifest) {
        let _ = fs::write(storage_dir.join("attached.json"), json);
    }
    // Best-effort: when the repo uses mise, keep hkit-managed tasks in sync.
    if repo_abs.join("mise.toml").is_file() {
        let _ = crate::mise::run_mise_sync(&repo_abs);
    }
    println!(
        "attached hkit adapters and .storage/ to {} (harness.yaml: {config_state})",
        repo_path.display()
    );
    0
}

/// Remove installed host adapters (and `.storage/` when created by attach). Never touches `harness.yaml`.
pub(crate) fn run_detach(repo_path: &Path) -> u8 {
    let storage_dir = repo_path.join(".storage");
    let manifest_path = storage_dir.join("attached.json");
    let manifest = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str::<AttachManifest>(&s).ok());
    let files_to_remove: Vec<String> = manifest
        .as_ref()
        .map(|m| m.installed_files.clone())
        .unwrap_or_else(|| {
            vec![
                ".claude/settings.local.json".to_string(),
                ".opencode/plugins/hkit.ts".to_string(),
                ".pi/extensions/hkit.ts".to_string(),
                ".agents/hooks.json".to_string(),
            ]
        });
    for rel in files_to_remove {
        if rel == ".agents/hooks.json" {
            continue;
        }
        let path = repo_path.join(&rel);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    let legacy_plugin = repo_path.join(".opencode/plugin/hkit.ts");
    if legacy_plugin.exists() {
        let _ = fs::remove_file(&legacy_plugin);
    }
    let hooks_path = repo_path.join(".agents/hooks.json");
    if hooks_path.exists() {
        if let Err(e) = remove_json_key(&hooks_path, "hkit") {
            eprintln!("warning: failed to detach .agents/hooks.json: {e}");
        }
    }
    for dir in [
        ".opencode/plugins",
        ".opencode/plugin",
        ".opencode",
        ".pi/extensions",
        ".pi",
        ".agents",
        ".claude",
    ] {
        let d = repo_path.join(dir);
        if d.exists() {
            let _ = fs::remove_dir(&d);
        }
    }
    if let Some(m) = manifest {
        let _ = fs::remove_file(&manifest_path);
        if !m.existed_storage_before && storage_dir.exists() {
            let _ = fs::remove_dir_all(&storage_dir);
        }
    }
    println!("detached hkit adapters from {}", repo_path.display());
    0
}

#[cfg(test)]
pub(crate) fn run_doctor(repo: &Path) -> u8 {
    run_doctor_with(repo, None)
}

/// Doctor variant that checks user-level adapters under `home_override` (default `Normal` output).
#[cfg(test)]
pub(crate) fn run_doctor_with(repo: &Path, home_override: Option<&Path>) -> u8 {
    run_doctor_with_mode(repo, home_override, hkit_core::OutputMode::Normal)
}

/// Doctor variant parameterized by `OutputMode`.
pub(crate) fn run_doctor_with_mode(
    repo: &Path,
    home_override: Option<&Path>,
    mode: hkit_core::OutputMode,
) -> u8 {
    let repo_abs = canonical_repo(repo);
    if !repo_abs.exists() {
        crate::output::emit_early_fail(
            mode,
            "doctor",
            &format!("target repo does not exist: {}", repo_abs.display()),
        );
        return 1;
    }
    let (cfg_ok, cfg_err, cfg_report) = match load_harness_config(&repo_abs) {
        Ok(Some(cfg)) => (
            true,
            None,
            serde_json::json!({
                "present": true,
                "valid": true,
                "project_name": cfg.project_name,
                "quota_threshold_pct": cfg.quota_threshold_pct,
                "protected_paths": cfg.protected_paths,
                "stacks": cfg.stacks,
            }),
        ),
        Ok(None) => (
            true,
            None,
            serde_json::json!({"present": false, "valid": true}),
        ),
        Err(err) => (
            false,
            Some(err.clone()),
            serde_json::json!({"present": true, "valid": false, "error": err}),
        ),
    };
    let (packs_ok, pack_names) = match crate::verify::load_active_packs(&repo_abs) {
        Ok(packs) => (
            true,
            packs.into_iter().map(|p| p.language).collect::<Vec<_>>(),
        ),
        Err(invalid) => (false, invalid),
    };
    let home = resolve_home(home_override);
    let adapters = doctor_adapters(&repo_abs, home.as_deref());
    let dream_plugin = crate::probe_dream_plugin(&repo_abs);
    let dream_warning = crate::dream_plugin_warning(&dream_plugin);
    let (orca_ok, orca_out) = run_cmd_in(&repo_abs, "orca", &["account", "list", "--json"]);
    let quota_probe = if orca_ok {
        match parse_orca_account_list_json(&orca_out, crate::now_epoch_secs(), "orca") {
            Ok(snap) => serde_json::json!({"available": true, "providers": snap.providers.len()}),
            Err(e) => serde_json::json!({"available": false, "error": e}),
        }
    } else {
        serde_json::json!({"available": false, "error": "orca CLI unavailable"})
    };
    let overall_ok = cfg_ok && packs_ok;
    let payload = serde_json::json!({
        "status": if overall_ok { "ok" } else { "fail" },
        "repo": repo_abs.to_string_lossy(),
        "harness_yaml": cfg_report,
        "packs": {"valid": packs_ok, "items": pack_names},
        "adapters": adapters,
        "dream_plugin": dream_plugin,
        "orca_quotas": quota_probe,
        "decision": if overall_ok { Decision::Allow } else { Decision::Deny },
    });
    crate::output::emit_doctor_result(
        mode,
        overall_ok,
        &payload,
        cfg_err.as_deref(),
        packs_ok,
        &pack_names,
    );
    if let Some(warning) = dream_warning {
        eprintln!("WARN [doctor] {warning}; upgrade hkit-dream to match hkit");
    }
    if overall_ok {
        0
    } else {
        1
    }
}

/// Build the `adapters` doctor report: repo-local paths plus user-level installs under `home`.
/// A `None` home makes every user-level check `false` by design (never fails `doctor`).
fn doctor_adapters(repo: &Path, home: Option<&Path>) -> Value {
    let user_file = |rel: &str| -> bool { home.is_some_and(|h| h.join(rel).is_file()) };
    let user_hooks = home.is_some_and(|h| {
        read_json_object(&h.join(".gemini/config/hooks.json"))
            .is_ok_and(|hooks| hooks.contains_key("hkit"))
    });
    let opencode_shim = home.is_some_and(|h| h.join(".opencode/bin/opencode.real").exists());
    serde_json::json!({
        "claude": repo.join(".claude/settings.local.json").exists(),
        "opencode": repo.join(".opencode/plugins/hkit.ts").exists()
            || user_file(".config/opencode/plugins/hkit.ts"),
        "pi": repo.join(".pi/extensions/hkit.ts").exists()
            || user_file(".pi/agent/extensions/hkit.ts"),
        "agents_hooks": repo.join(".agents/hooks.json").exists(),
        "storage": repo.join(".storage").exists(),
        "user_hooks": user_hooks,
        "opencode_shim": opencode_shim,
    })
}

/// Merge every top-level key from `source` into the JSON object at `path`, preserving others.
fn merge_json_keys(path: &Path, source: &str) -> Result<(), String> {
    let mut root = read_json_object(path)?;
    let Value::Object(incoming) = serde_json::from_str::<Value>(source)
        .map_err(|e| format!("invalid bundled hooks JSON: {e}"))?
    else {
        return Err("bundled hooks JSON must be an object".to_string());
    };
    for (key, value) in incoming {
        root.insert(key, value);
    }
    write_json_object(path, &root)
}

/// Remove one top-level key, deleting the file only when no user keys remain.
fn remove_json_key(path: &Path, key: &str) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut root = read_json_object(path)?;
    root.remove(key);
    if root.is_empty() {
        return fs::remove_file(path)
            .map_err(|e| format!("failed to remove {}: {e}", path.display()));
    }
    write_json_object(path, &root)
}

fn read_json_object(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(format!("{} must contain a JSON object", path.display())),
    }
}

fn write_json_object(path: &Path, object: &Map<String, Value>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(object)
        .map_err(|e| format!("failed to serialize {}: {e}", path.display()))?;
    fs::write(path, text).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn resolve_home(home_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(home) = home_override {
        return Some(home.to_path_buf());
    }
    match std::env::var("HOME") {
        Ok(home) if !home.trim().is_empty() => Some(PathBuf::from(home)),
        _ => {
            eprintln!("FAIL HOME is not set and no home override was provided");
            None
        }
    }
}

fn write_adapter(home: &Path, rel: &str, content: &str) -> Result<(), String> {
    let dest = home.join(rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(&dest, content).map_err(|e| format!("failed to write {}: {e}", dest.display()))
}

/// Install user-level host adapters: Antigravity hooks, OpenCode plugin, and Pi extension.
pub(crate) fn run_install_user(home_override: Option<&Path>) -> u8 {
    let Some(home) = resolve_home(home_override) else {
        return 1;
    };
    let hooks_path = home.join(".gemini/config/hooks.json");
    if let Err(e) = merge_json_keys(&hooks_path, ANTIGRAVITY_HOOKS_TEMPLATE) {
        eprintln!("FAIL [HG-INSTALL-USER] {e}");
        return 1;
    }
    for (rel, content) in [
        (".config/opencode/plugins/hkit.ts", OPENCODE_PLUGIN_TEMPLATE),
        (".pi/agent/extensions/hkit.ts", PI_EXTENSION_TEMPLATE),
    ] {
        if let Err(e) = write_adapter(&home, rel, content) {
            eprintln!("FAIL [HG-INSTALL-USER] {e}");
            return 1;
        }
    }
    if let Err(e) = crate::agent_shim::install_agent_shims(&home) {
        eprintln!("FAIL [HG-INSTALL-USER] {e}");
        return 1;
    }
    match install_skills(&home) {
        Ok(paths) => println!(
            "installed {} hkit skills under {}",
            paths.len(),
            home.display()
        ),
        Err(e) => {
            eprintln!("FAIL [HG-INSTALL-USER] {e}");
            return 1;
        }
    }
    println!("installed hkit user adapters under {}", home.display());
    0
}

/// Remove only the `hkit` user hook key and the two user-level plugin files.
pub(crate) fn run_uninstall_user(home_override: Option<&Path>) -> u8 {
    let Some(home) = resolve_home(home_override) else {
        return 1;
    };
    let hooks_path = home.join(".gemini/config/hooks.json");
    if let Err(e) = remove_json_key(&hooks_path, "hkit") {
        eprintln!("FAIL [HG-UNINSTALL-USER] {e}");
        return 1;
    }
    for rel in [
        ".config/opencode/plugins/hkit.ts",
        ".pi/agent/extensions/hkit.ts",
    ] {
        let path = home.join(rel);
        if path.exists() {
            if let Err(e) = fs::remove_file(&path) {
                eprintln!(
                    "FAIL [HG-UNINSTALL-USER] failed to remove {}: {e}",
                    path.display()
                );
                return 1;
            }
        }
    }
    match uninstall_skills(&home) {
        Ok(n) => println!("removed {n} hkit skills from {}", home.display()),
        Err(e) => {
            eprintln!("FAIL [HG-UNINSTALL-USER] {e}");
            return 1;
        }
    }
    println!("uninstalled hkit user adapters from {}", home.display());
    0
}

/// Generate a minimal valid `harness.yaml` from detected stacks, fail-closed without `--force`.
pub(crate) fn run_init(repo: &Path, force: bool) -> u8 {
    let repo_abs = canonical_repo(repo);
    if !repo_abs.exists() {
        eprintln!("FAIL target repo does not exist: {}", repo_abs.display());
        return 1;
    }
    let path = repo_abs.join("harness.yaml");
    if path.exists() && !force {
        eprintln!(
            "FAIL {} already exists; rerun with --force to overwrite",
            path.display()
        );
        return 1;
    }
    let project = repo_abs
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("hkit-project");
    let mut text = format!("version: 1\nproject_name: {project}\n");
    let stacks = crate::verify::detect_repo_stacks(&repo_abs);
    if !stacks.is_empty() {
        text.push_str("stacks:\n");
        for stack in stacks {
            text.push_str(&format!("  - {stack}\n"));
        }
    }
    text.push_str("quota_threshold_pct: 90\n");
    if let Err(err) = parse_harness_config(&text) {
        eprintln!("FAIL [HG-INIT-INVALID] {err}");
        return 1;
    }
    if let Err(e) = fs::write(&path, text) {
        eprintln!("FAIL failed to write {}: {e}", path.display());
        return 1;
    }
    if repo_abs.join("mise.toml").is_file() {
        let _ = crate::mise::run_mise_sync(&repo_abs);
    }
    println!("wrote {}", path.display());
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hook, verify};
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

        // With no resolvable `data-ml`, `doctor` still succeeds (spec §6.5).
        let repo = temp_dir("dream-absent-repo");
        let home = temp_dir("dream-absent-home");
        let empty = repo.join("empty-data-ml");
        let _ = fs::create_dir_all(&empty);
        let old = std::env::var_os("HKIT_DATA_ML_DIR");
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("HKIT_DATA_ML_DIR", &empty);
        let code = run_doctor_with(&repo, Some(&home));
        match old {
            Some(value) => std::env::set_var("HKIT_DATA_ML_DIR", value),
            None => std::env::remove_var("HKIT_DATA_ML_DIR"),
        }
        drop(_guard);
        assert_eq!(code, 0, "absent hkit-dream must not fail doctor");
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_harness_yaml_attach_preserve_doctor_and_protected_paths_hook() {
        let dir = temp_dir("flow");
        let yaml = "version: 1\nproject_name: smoke-proj\nprotected_paths:\n  - data/\nstacks: [python]\nquota_threshold_pct: 88\n";
        let _ = fs::write(dir.join("harness.yaml"), yaml);
        let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='smoke'\n");
        let _ = fs::create_dir_all(dir.join(".agents"));
        let _ = fs::write(
            dir.join(".agents/hooks.json"),
            r#"{"orca-status": {"Stop": []}}"#,
        );

        assert_eq!(run_attach(&dir), 0);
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
        assert_eq!(run_attach(&dir), 1, "invalid harness.yaml must fail attach");
        assert_eq!(run_doctor(&dir), 1, "invalid harness.yaml must fail doctor");
        assert_eq!(
            verify::run_verify_with(
                verify::VerifyOptions {
                    diff: false,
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
        let deny_hook = hook::run_hook_pre(
            Some("git status".to_string()),
            Some("Bash".to_string()),
            None,
            &dir,
        );
        assert_eq!(deny_hook.rule_id, "HG-CONFIG-INVALID");
        assert_eq!(deny_hook.exit_code, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_require_harness_yaml_fast_noop_when_absent() {
        let dir = temp_dir("no-harness");
        let payload =
            serde_json::json!({"hookEventName": "PreToolUse", "cwd": dir.to_string_lossy()});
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
        let value: Value = serde_json::from_str(&fs::read_to_string(&hooks).unwrap_or_default())
            .unwrap_or_default();
        assert_eq!(value["orca-status"]["Stop"], serde_json::json!([]));
        assert!(
            value.get("hkit").is_some(),
            "install must merge the hkit key"
        );
        assert!(home.join(".config/opencode/plugins/hkit.ts").exists());
        assert!(home.join(".pi/agent/extensions/hkit.ts").exists());

        assert_eq!(run_uninstall_user(Some(&home)), 0);
        let value: Value = serde_json::from_str(&fs::read_to_string(&hooks).unwrap_or_default())
            .unwrap_or_default();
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
            run_doctor_with(&repo, Some(&home)),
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
        assert_eq!(run_doctor_with(&repo, Some(&home)), 0);
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&home);
    }
}

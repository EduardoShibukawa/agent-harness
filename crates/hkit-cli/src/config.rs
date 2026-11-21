//! Thin imperative CLI shell for `harness.yaml`, `attach`/`detach`, and `doctor`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{canonical_repo, run_cmd_in};
use hkit_core::{parse_harness_config, parse_orca_account_list_json, Decision, HarnessConfig};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const CLAUDE_SETTINGS_TEMPLATE: &str = include_str!("../../../adapters/claude_settings.json");
const OPENCODE_PLUGIN_TEMPLATE: &str = include_str!("../../../adapters/opencode_plugin.ts");
const PI_EXTENSION_TEMPLATE: &str = include_str!("../../../adapters/pi_extension.ts");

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
        (".opencode/plugin/hkit.ts", OPENCODE_PLUGIN_TEMPLATE),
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
    let manifest = AttachManifest {
        existed_storage_before,
        installed_files,
    };
    if let Ok(json) = serde_json::to_string_pretty(&manifest) {
        let _ = fs::write(storage_dir.join("attached.json"), json);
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
                ".opencode/plugin/hkit.ts".to_string(),
                ".pi/extensions/hkit.ts".to_string(),
            ]
        });
    for rel in files_to_remove {
        let path = repo_path.join(&rel);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    for dir in [
        ".opencode/plugin",
        ".opencode",
        ".pi/extensions",
        ".pi",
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

/// Diagnose repo portability readiness: validate `harness.yaml`, `packs/*.json`, adapters,
/// `.storage/`, and Orca quota visibility without mutating repo files.
pub(crate) fn run_doctor(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    if !repo_abs.exists() {
        eprintln!("FAIL target repo does not exist: {}", repo_abs.display());
        return 1;
    }
    let (cfg_ok, cfg_report) = match load_harness_config(&repo_abs) {
        Ok(Some(cfg)) => (
            true,
            serde_json::json!({
                "present": true,
                "valid": true,
                "project_name": cfg.project_name,
                "quota_threshold_pct": cfg.quota_threshold_pct,
                "protected_paths": cfg.protected_paths,
                "stacks": cfg.stacks,
            }),
        ),
        Ok(None) => (true, serde_json::json!({"present": false, "valid": true})),
        Err(err) => (
            false,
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
    let adapters = serde_json::json!({
        "claude": repo_abs.join(".claude/settings.local.json").exists(),
        "opencode": repo_abs.join(".opencode/plugin/hkit.ts").exists(),
        "pi": repo_abs.join(".pi/extensions/hkit.ts").exists(),
        "storage": repo_abs.join(".storage").exists(),
    });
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
        "orca_quotas": quota_probe,
        "decision": if overall_ok { Decision::Allow } else { Decision::Deny },
    });
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        println!("{json}");
    }
    if overall_ok {
        0
    } else {
        1
    }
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
    fn test_harness_yaml_attach_preserve_doctor_and_protected_paths_hook() {
        let dir = temp_dir("flow");
        let yaml = "version: 1\nproject_name: smoke-proj\nprotected_paths:\n  - data/\nstacks: [python]\nquota_threshold_pct: 88\n";
        let _ = fs::write(dir.join("harness.yaml"), yaml);
        let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='smoke'\n");

        assert_eq!(run_attach(&dir), 0);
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
        assert!(!dir.join(".storage").exists());

        let _ = fs::write(
            dir.join("harness.yaml"),
            "version: 9\nproject_name: bad\nunknown: 1\n",
        );
        assert_eq!(run_attach(&dir), 1, "invalid harness.yaml must fail attach");
        assert_eq!(run_doctor(&dir), 1, "invalid harness.yaml must fail doctor");
        assert_eq!(
            verify::run_verify(false, false, false, crate::LayerArg::All, &dir),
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
}

//! Thin imperative CLI shell for `harness.yaml`, `attach`/`detach`, and `doctor`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::user_adapters::{
    adapter_warnings, doctor_adapters, merge_hkit_hooks, merge_json_keys, remove_hkit_hooks,
    remove_json_key, resolve_home, user_level_installed, ANTIGRAVITY_HOOKS_TEMPLATE,
    CLAUDE_SETTINGS_TEMPLATE, OPENCODE_PLUGIN_TEMPLATE, PI_EXTENSION_TEMPLATE,
};
use crate::{canonical_repo, run_cmd_in};
use hkit_core::{parse_harness_config, parse_orca_account_list_json, Decision, HarnessConfig};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct AttachManifest {
    existed_storage_before: bool,
    installed_files: Vec<String>,
}

/// Load and fail-closed validate the active harness config for `repo`.
/// A per-app `.harness/` config is merged over root `.harness/config.yaml`; legacy `harness.yaml` remains the fallback.
pub(crate) fn load_harness_config(repo: &Path) -> Result<Option<HarnessConfig>, String> {
    let Some((root_path, path)) = crate::util::harness_config_paths(repo) else {
        return Ok(None);
    };
    let raw =
        fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let Some(root_path) = root_path else {
        return parse_harness_config(&raw).map(Some);
    };
    let root_raw = fs::read_to_string(&root_path)
        .map_err(|e| format!("failed to read {}: {e}", root_path.display()))?;
    hkit_core::merge_harness_config(&root_raw, &raw)
        .map(Some)
        .map_err(|e| format!("failed to merge {}: {e}", path.display()))
}

/// Install host adapters and `.storage/` in `repo_path`, validating `harness.yaml` if present
/// without ever overwriting user config. Hosts already wired at user level are skipped.
pub(crate) fn run_attach(repo_path: &Path) -> u8 {
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(PathBuf::from);
    run_attach_with_home(repo_path, home.as_deref())
}

pub(crate) fn run_attach_with_home(repo_path: &Path, home: Option<&Path>) -> u8 {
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
    let mut installed_files = Vec::new();
    let skip = |host: &str| {
        let installed = user_level_installed(home, host);
        if installed {
            println!(
                "attach: skipping repo-local {host} adapter (user-level hkit already installed)"
            );
        }
        installed
    };
    if !skip("claude") {
        let dest = repo_abs.join(".claude/settings.local.json");
        if let Err(e) = merge_hkit_hooks(&dest, CLAUDE_SETTINGS_TEMPLATE, false) {
            eprintln!("failed to merge .claude/settings.local.json: {e}");
            return 1;
        }
        installed_files.push(".claude/settings.local.json".to_string());
    }
    for (host, rel, content) in [
        (
            "opencode",
            ".opencode/plugins/hkit.ts",
            OPENCODE_PLUGIN_TEMPLATE,
        ),
        ("pi", ".pi/extensions/hkit.ts", PI_EXTENSION_TEMPLATE),
    ] {
        if skip(host) {
            continue;
        }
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
    if !skip("agy") {
        if let Err(e) = merge_json_keys(
            &repo_abs.join(".agents/hooks.json"),
            ANTIGRAVITY_HOOKS_TEMPLATE,
            false,
        ) {
            eprintln!("failed to merge .agents/hooks.json: {e}");
            return 1;
        }
        installed_files.push(".agents/hooks.json".to_string());
    }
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
        // Shared JSON files are edited in place below, never deleted wholesale.
        if rel == ".agents/hooks.json" || rel == ".claude/settings.local.json" {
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
        if let Err(e) = remove_json_key(&hooks_path, "hkit", false) {
            eprintln!("warning: failed to detach .agents/hooks.json: {e}");
        }
    }
    if let Err(e) = remove_hkit_hooks(&repo_path.join(".claude/settings.local.json"), false) {
        eprintln!("warning: failed to detach .claude/settings.local.json: {e}");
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

/// Advisory install metadata for doctor; never affects status or the verdict.
fn doctor_install(repo: &Path) -> serde_json::Value {
    let data_ml_source = if repo.join("data-ml/pyproject.toml").is_file() {
        Some("repo")
    } else if crate::data_ml_dir(repo).is_some() {
        Some("env")
    } else if crate::util::installed_py_tool("hkit-medallion").is_some() {
        Some("installed")
    } else {
        None
    };
    let build_sha = crate::cli::BUILD_SHA;
    let checkout = repo.join("crates/hkit-cli/Cargo.toml").is_file()
        && repo.join("data-ml/pyproject.toml").is_file();
    let stale = if checkout && build_sha != "unknown" {
        let (ok, out) = crate::run_cmd_unwrapped_in(
            repo,
            "git",
            &["describe", "--always", "--dirty", "--abbrev=12"],
        );
        ok.then(|| serde_json::json!(build_sha != out.trim()))
    } else {
        None
    };
    serde_json::json!({
        "build_sha": build_sha,
        "data_ml_source": data_ml_source,
        "stale": stale,
    })
}

/// Build the doctor JSON payload without printing (testable).
pub(crate) fn doctor_payload(repo: &Path, home_override: Option<&Path>) -> serde_json::Value {
    let repo_abs = canonical_repo(repo);
    if !repo_abs.exists() {
        return serde_json::json!({"present": false, "valid": false, "error": "target repo does not exist"});
    }
    crate::state_store::gc(&repo_abs, crate::state_store::DEFAULT_MAX_AGE_SECS);
    let loaded_cfg = load_harness_config(&repo_abs);
    let symbol_map = match &loaded_cfg {
        Ok(Some(cfg)) => doctor_symbol_map(&repo_abs, Some(cfg)),
        _ => doctor_symbol_map(&repo_abs, None),
    };
    let cfg_report = match &loaded_cfg {
        Ok(Some(cfg)) => serde_json::json!({
            "present": true,
            "valid": true,
            "project_name": cfg.project_name,
            "quota_threshold_pct": cfg.quota_threshold_pct,
            "protected_paths": cfg.protected_paths,
            "stacks": cfg.stacks,
            "features": hkit_core::features::effective(&cfg.features),
        }),
        Ok(None) => serde_json::json!({
            "present": false,
            "valid": true,
            "features": hkit_core::features::effective(&hkit_core::FeatureModes::default()),
        }),
        Err(err) => serde_json::json!({"present": true, "valid": false, "error": err}),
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
    let (orca_ok, orca_out) = run_cmd_in(&repo_abs, "orca", &["account", "list", "--json"]);
    let quota_probe = if orca_ok {
        match parse_orca_account_list_json(&orca_out, crate::now_epoch_secs(), "orca") {
            Ok(snap) => serde_json::json!({"available": true, "providers": snap.providers.len()}),
            Err(e) => serde_json::json!({"available": false, "error": e}),
        }
    } else {
        serde_json::json!({"available": false, "error": "orca CLI unavailable"})
    };
    let overall_ok = loaded_cfg.is_ok() && packs_ok;
    serde_json::json!({
        "status": if overall_ok { "ok" } else { "fail" },
        "repo": repo_abs.to_string_lossy(),
        "harness_yaml": cfg_report,
        "feature_env": serde_json::json!({
            "HKIT_LOOP_SHELL": std::env::var("HKIT_LOOP_SHELL").ok(),
            "HKIT_HINTS": std::env::var("HKIT_HINTS").ok(),
            "HKIT_AUTO_VERIFY": std::env::var("HKIT_AUTO_VERIFY").ok(),
        }),
        "symbol_map": symbol_map,
        "packs": {"valid": packs_ok, "items": pack_names},
        "adapters": adapters,
        "bronze_os": crate::bronze_os::doctor_object(&repo_abs, home.as_deref()),
        "dream_plugin": dream_plugin,
        "orca_quotas": quota_probe,
        "install": doctor_install(&repo_abs),
        "decision": if overall_ok { Decision::Allow } else { Decision::Deny },
    })
}

/// Stderr `WARN [doctor]` bodies derived from the `bronze_os` payload.
fn bronze_os_warnings(bronze_os: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(shims) = bronze_os.get("path_shims").and_then(|v| v.as_object()) {
        for (agent, v) in shims {
            if v.get("agent_real_set").and_then(|x| x.as_bool()) == Some(true) {
                out.push(format!("bronze_os: HKIT_AGENT_REAL is set for {agent}"));
            }
        }
    }
    if bronze_os.get("layer").and_then(|v| v.as_str()) != Some("on") {
        let layer = bronze_os
            .get("layer")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        out.push(format!(
            "bronze_os: layer {layer}; foreign repos are lexical-only for every host"
        ));
    }
    if bronze_os
        .get("claude_sandbox_conflict")
        .and_then(|v| v.as_bool())
        == Some(true)
    {
        out.push(
            "bronze_os: Claude sandbox.enabled is true; every Bash call fails under the Bronze profile (exit 71)"
                .to_string(),
        );
    }
    out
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
    let payload = doctor_payload(repo, home_override);
    let overall_ok = payload.get("status").and_then(|v| v.as_str()) == Some("ok");
    let cfg_err = payload
        .get("harness_yaml")
        .and_then(|h| h.get("error"))
        .and_then(|e| e.as_str())
        .map(str::to_string);
    let packs_ok = payload
        .get("packs")
        .and_then(|p| p.get("valid"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pack_names: Vec<String> = payload
        .get("packs")
        .and_then(|p| p.get("items"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let dream_plugin = payload
        .get("dream_plugin")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let dream_warning = crate::dream_plugin_warning(&dream_plugin);
    let adapters = payload
        .get("adapters")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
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
    for warning in adapter_warnings(&adapters) {
        eprintln!("WARN [doctor] {warning}");
    }
    let bronze_os = payload
        .get("bronze_os")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    for warning in bronze_os_warnings(&bronze_os) {
        eprintln!("WARN [doctor] {warning}");
    }
    if overall_ok {
        0
    } else {
        1
    }
}

/// All layer surfaces `hkit init` knows how to point at.
const KNOWN_LAYERS: [&str; 4] = ["cli", "ui", "api", "etl"];

/// Detect LiveBench-style layer surfaces: `cli` (console entrypoint), `ui`
/// (index.html/app.js), `api` (HTTP server code or OpenAPI spec), `etl`
/// (pipeline deps or dirs). Informational: init never wires them automatically.
pub(crate) fn detect_repo_layers(repo: &Path) -> Vec<&'static str> {
    let pyproject = fs::read_to_string(repo.join("pyproject.toml")).unwrap_or_default();
    let root_names: Vec<String> = fs::read_dir(repo)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let root_has = |names: &[&str]| names.iter().any(|n| root_names.iter().any(|r| r == n));
    let cli = pyproject.contains("[project.scripts]")
        || ["main.py", "cli.py", "app.py"].iter().any(|n| {
            fs::read_to_string(repo.join(n))
                .map(|src| {
                    ["argparse", "click", "typer", "Fire("]
                        .iter()
                        .any(|m| src.contains(m))
                })
                .unwrap_or(false)
        });
    let ui = root_has(&["index.html", "app.js", "app.ts", "main.js", "main.ts"])
        || ["static", "public", "templates", "www", "web"]
            .iter()
            .any(|d| {
                fs::read_dir(repo.join(d))
                    .map(|rd| {
                        rd.flatten().any(|e| {
                            let n = e.file_name().to_string_lossy().into_owned();
                            n.ends_with(".html") || n.ends_with("app.js")
                        })
                    })
                    .unwrap_or(false)
            });
    let api = root_has(&["openapi.json", "openapi.yaml", "swagger.json"])
        || root_names.iter().filter(|n| n.ends_with(".py")).any(|n| {
            fs::read_to_string(repo.join(n))
                .map(|src| {
                    [
                        "FastAPI(",
                        "Flask(",
                        "@app.route",
                        "@app.get(",
                        "APIRouter(",
                        "http.server",
                    ]
                    .iter()
                    .any(|m| src.contains(m))
                })
                .unwrap_or(false)
        });
    let etl = ["duckdb", "pandas", "pyarrow", "polars", "dask"]
        .iter()
        .any(|d| pyproject.contains(d))
        || root_names.iter().any(|n| {
            matches!(n.as_str(), "etl" | "pipelines" | "transforms") && repo.join(n).is_dir()
        })
        || root_has(&["pipeline.py", "etl.py"]);
    KNOWN_LAYERS
        .into_iter()
        .filter(|l| match *l {
            "cli" => cli,
            "ui" => ui,
            "api" => api,
            _ => etl,
        })
        .collect()
}

/// Find a CLI spec (markdown carrying a `yaml probes` block) at common spots.
pub(crate) fn find_cli_spec(repo: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = [
        "spec.md",
        "SPEC.md",
        "cli-spec.md",
        "docs/spec.md",
        "docs/cli-spec.md",
    ]
    .iter()
    .map(|p| repo.join(p))
    .collect();
    if let Ok(rd) = fs::read_dir(repo.join("docs")) {
        let mut md: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .collect();
        md.sort();
        candidates.extend(md.into_iter().take(20));
    }
    candidates
        .into_iter()
        .find(|p| {
            fs::read_to_string(p)
                .map(|s| s.contains("yaml probes"))
                .unwrap_or(false)
        })
        .and_then(|p| p.strip_prefix(repo).ok().map(|r| r.to_path_buf()))
}

/// The `hkit verify --layer <l>` command for a layer, using `hkit` resolved on
/// PATH (never a project `.venv/bin` shim). `cli` gains `--cli-spec` when found.
fn layer_rule_command(repo: &Path, layer: &str) -> String {
    if layer == "cli" {
        if let Some(spec) = find_cli_spec(repo) {
            return format!(
                "hkit verify --layer cli --cli-spec {} --repo .",
                spec.to_string_lossy()
            );
        }
    }
    format!("hkit verify --layer {layer} --repo .")
}

/// Generate a minimal valid `harness.yaml` from detected stacks, fail-closed without `--force`.
/// Layer checks are never wired automatically: init prints them so the user
/// chooses; `--layers cli,ui,...` is the explicit opt-in that writes them.
pub(crate) fn run_init(repo: &Path, force: bool, layers: Option<&str>) -> u8 {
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
    let chosen: Vec<&str> = match layers {
        Some(arg) => {
            let parsed: Vec<&str> = arg
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if let Some(bad) = parsed.iter().find(|l| !KNOWN_LAYERS.contains(l)) {
                eprintln!(
                    "FAIL unknown layer '{bad}'; choose from {}",
                    KNOWN_LAYERS.join(", ")
                );
                return 1;
            }
            parsed
        }
        None => Vec::new(),
    };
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
    if !chosen.is_empty() {
        text.push_str("verify_rules:\n  - paths: [\"**\"]\n    run:\n");
        for layer in &chosen {
            let cmd = layer_rule_command(&repo_abs, layer);
            text.push_str(&format!("      - {cmd}\n"));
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
    if chosen.is_empty() {
        let detected = detect_repo_layers(&repo_abs);
        if !detected.is_empty() {
            let rules: String = detected
                .iter()
                .map(|l| format!("        - {}\n", layer_rule_command(&repo_abs, l)))
                .collect();
            println!(
                "detected layer surfaces: {}\nchoose which layer checks to enforce in harness.yaml verify_rules, e.g.:\n  verify_rules:\n    - paths: [\"**\"]\n      run:\n{rules}or wire them now with: hkit init --force --layers {}",
                detected.join(", "),
                detected.join(",")
            );
        }
    }
    0
}

/// Doctor JSON shape for the symbol-map hook; emitted inside the payload only.
fn doctor_symbol_map(repo: &Path, cfg: Option<&HarnessConfig>) -> serde_json::Value {
    let (enabled, path, chars) = match cfg.and_then(|c| c.context_map.as_ref()) {
        Some(m) => (m.enabled, m.instruction_path.clone(), m.max_chars),
        None => (false, ".storage/h30_map.md".to_string(), 4000),
    };
    let abs = if Path::new(&path).is_absolute() {
        PathBuf::from(path)
    } else {
        repo.join(path)
    };
    serde_json::json!({
        "enabled": enabled,
        "path": abs.to_string_lossy(),
        "chars": chars,
    })
}

/// Per-worktree symbol-map setup: generate the map and merge its absolute path
/// into `.opencode/opencode.json`. A disabled or absent config is a no-op.
pub(crate) fn run_symbol_map_setup(repo: &Path, cfg: &HarnessConfig) -> u8 {
    let Some(map) = cfg.context_map.as_ref().filter(|m| m.enabled) else {
        return 0;
    };
    let repo_abs = canonical_repo(repo);
    let out = repo_abs.join(&map.instruction_path);
    let code = crate::intel::run_symbol_map(
        &repo_abs,
        &out,
        map.max_files as usize,
        map.max_chars as usize,
    );
    if code != 0 {
        return code;
    }
    merge_instruction_path(&repo_abs, &out)
}

/// Merge `path` into the repo-local opencode instructions, fail-closed on
/// malformed input. Other keys keep their values; key order may change.
fn merge_instruction_path(repo_abs: &Path, path: &Path) -> u8 {
    let cfg_path = repo_abs.join(".opencode/opencode.json");
    let entry = path.to_string_lossy().to_string();
    let mut value: serde_json::Value = if cfg_path.exists() {
        let raw = match fs::read_to_string(&cfg_path) {
            Ok(raw) => raw,
            Err(e) => {
                eprintln!("WARN [symbol-map] cannot read {}: {e}", cfg_path.display());
                return 1;
            }
        };
        match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(e) => {
                eprintln!(
                    "WARN [symbol-map] invalid JSON in {}: {e}",
                    cfg_path.display()
                );
                return 1;
            }
        }
    } else {
        serde_json::json!({})
    };
    let Some(obj) = value.as_object_mut() else {
        eprintln!(
            "WARN [symbol-map] {} is not a JSON object",
            cfg_path.display()
        );
        return 1;
    };
    if !obj.contains_key("instructions") {
        obj.insert("instructions".to_string(), serde_json::json!([]));
    }
    let Some(instructions) = obj.get_mut("instructions") else {
        return 1;
    };
    let Some(list) = instructions.as_array_mut() else {
        eprintln!(
            "WARN [symbol-map] instructions in {} is not an array",
            cfg_path.display()
        );
        return 1;
    };
    if list.iter().any(|item| !item.is_string()) {
        eprintln!(
            "WARN [symbol-map] instructions in {} must be strings",
            cfg_path.display()
        );
        return 1;
    }
    if !list
        .iter()
        .any(|item| item.as_str() == Some(entry.as_str()))
    {
        list.push(serde_json::Value::String(entry));
    }
    let rendered = match serde_json::to_string_pretty(&value) {
        Ok(text) => format!("{text}\n"),
        Err(e) => {
            eprintln!(
                "WARN [symbol-map] cannot render {}: {e}",
                cfg_path.display()
            );
            return 1;
        }
    };
    if let Some(parent) = cfg_path.parent() {
        if fs::create_dir_all(parent).is_err() {
            eprintln!("WARN [symbol-map] cannot create {}", parent.display());
            return 1;
        }
    }
    if let Err(e) = fs::write(&cfg_path, rendered) {
        eprintln!("WARN [symbol-map] cannot write {}: {e}", cfg_path.display());
        return 1;
    }
    0
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

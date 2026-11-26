//! User-level host adapter installation, uninstallation, and doctor helpers.
//!
//! Hook files shared with other tools (`~/.claude/settings.json`, `~/.codex/hooks.json`,
//! `.claude/settings.local.json`) are edited append-only: hkit owns only hooks whose command
//! starts with `"hkit hook "`; every other group keeps its position (Codex trust is positional).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::skills::{install_skills, uninstall_skills};
use serde_json::{Map, Value};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const OPENCODE_PLUGIN_TEMPLATE: &str =
    include_str!("../../../adapters/opencode_plugin.ts");
pub(crate) const PI_EXTENSION_TEMPLATE: &str = include_str!("../../../adapters/pi_extension.ts");
pub(crate) const ANTIGRAVITY_HOOKS_TEMPLATE: &str =
    include_str!("../../../adapters/antigravity_hooks.json");
pub(crate) const CLAUDE_SETTINGS_TEMPLATE: &str =
    include_str!("../../../adapters/claude_settings.json");
pub(crate) const CODEX_HOOKS_TEMPLATE: &str = include_str!("../../../adapters/codex_hooks.json");

/// Command prefix that marks a hook entry as owned by hkit.
const HKIT_HOOK_PREFIX: &str = "hkit hook ";
const OPENCODE_USER_REL: &str = ".config/opencode/plugins/hkit.ts";
const PI_USER_REL: &str = ".pi/agent/extensions/hkit.ts";
const AGY_USER_REL: &str = ".gemini/config/hooks.json";
const CLAUDE_USER_REL: &str = ".claude/settings.json";
const CODEX_USER_REL: &str = ".codex/hooks.json";
const HOSTS: [&str; 5] = ["claude", "codex", "agy", "opencode", "pi"];

/// Is `host` already wired at user level (so a repo-local copy would double-fire)?
pub(crate) fn user_level_installed(home: Option<&Path>, host: &str) -> bool {
    let Some(h) = home else {
        return false;
    };
    match host {
        "claude" => !read_signature(&h.join(CLAUDE_USER_REL)).is_empty(),
        "codex" => !read_signature(&h.join(CODEX_USER_REL)).is_empty(),
        "agy" => read_json_object(&h.join(AGY_USER_REL)).is_ok_and(|o| o.contains_key("hkit")),
        "opencode" => h.join(OPENCODE_USER_REL).is_file(),
        "pi" => h.join(PI_USER_REL).is_file(),
        _ => false,
    }
}

fn repo_local_installed(repo: &Path, host: &str) -> bool {
    match host {
        "claude" => !read_signature(&repo.join(".claude/settings.local.json")).is_empty(),
        "agy" => {
            read_json_object(&repo.join(".agents/hooks.json")).is_ok_and(|o| o.contains_key("hkit"))
        }
        "opencode" => repo.join(".opencode/plugins/hkit.ts").exists(),
        "pi" => repo.join(".pi/extensions/hkit.ts").exists(),
        _ => false,
    }
}

/// Hosts whose user-level install differs from the bundled template.
fn drift_hosts(home: &Path) -> Vec<&'static str> {
    let template_sig = |t: &str| signature(&parse_object(t).unwrap_or_default());
    let text_differs =
        |rel: &str, t: &str| fs::read_to_string(home.join(rel)).ok().as_deref() != Some(t);
    let agy_template = parse_object(ANTIGRAVITY_HOOKS_TEMPLATE).unwrap_or_default();
    let mut drift = Vec::new();
    for (host, differs) in [
        (
            "claude",
            read_signature(&home.join(CLAUDE_USER_REL)) != template_sig(CLAUDE_SETTINGS_TEMPLATE),
        ),
        (
            "codex",
            read_signature(&home.join(CODEX_USER_REL)) != template_sig(CODEX_HOOKS_TEMPLATE),
        ),
        (
            "agy",
            read_json_object(&home.join(AGY_USER_REL))
                .ok()
                .and_then(|o| o.get("hkit").cloned())
                != agy_template.get("hkit").cloned(),
        ),
        (
            "opencode",
            text_differs(OPENCODE_USER_REL, OPENCODE_PLUGIN_TEMPLATE),
        ),
        ("pi", text_differs(PI_USER_REL, PI_EXTENSION_TEMPLATE)),
    ] {
        if user_level_installed(Some(home), host) && differs {
            drift.push(host);
        }
    }
    drift
}

/// `"trusted" | "untrusted" | "absent"` for hkit's entries in `~/.codex/hooks.json`, judged by
/// `[hooks.state."<hooks.json>:<event>:<group>:<idx>"]` + `trusted_hash` in `config.toml`.
/// Read-only: hkit never writes trust state. `trusted` means every hkit hook has a state entry with
/// a `trusted_hash`; the hash itself is Codex-internal and not recomputed here.
fn codex_trust(home: &Path) -> &'static str {
    let hooks_path = home.join(CODEX_USER_REL);
    let root = read_json_object(&hooks_path).unwrap_or_default();
    let mut keys = Vec::new();
    for (event, groups) in root
        .get("hooks")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        for (g, group) in groups.as_array().into_iter().flatten().enumerate() {
            for (i, hook) in group["hooks"].as_array().into_iter().flatten().enumerate() {
                if is_hkit_hook(hook) {
                    keys.push(format!(
                        "{}:{}:{g}:{i}",
                        hooks_path.display(),
                        snake_case(event)
                    ));
                }
            }
        }
    }
    if keys.is_empty() {
        return "absent";
    }
    let config = fs::read_to_string(home.join(".codex/config.toml")).unwrap_or_default();
    let trusted = |key: &str| {
        let header = format!("[hooks.state.\"{key}\"]");
        config.split_once(header.as_str()).is_some_and(|(_, rest)| {
            rest.lines()
                .skip(1)
                .take_while(|l| !l.trim_start().starts_with('['))
                .any(|l| l.trim_start().starts_with("trusted_hash"))
        })
    };
    if keys.iter().all(|k| trusted(k)) {
        "trusted"
    } else {
        "untrusted"
    }
}

fn snake_case(event: &str) -> String {
    let mut out = String::new();
    for (i, c) in event.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Build the `adapters` doctor report: repo-local paths plus user-level installs under `home`.
/// A `None` home makes every user-level check `false` by design (never fails `doctor`).
pub(crate) fn doctor_adapters(repo: &Path, home: Option<&Path>) -> Value {
    let user = |host: &str| user_level_installed(home, host);
    let duplicates: Vec<&str> = HOSTS
        .iter()
        .copied()
        .filter(|h| user(h) && repo_local_installed(repo, h))
        .collect();
    let shims: Map<String, Value> = home
        .map(crate::agent_shim::check_shim_integrity)
        .unwrap_or_default()
        .into_iter()
        .map(|(name, status)| (name.to_string(), Value::from(status)))
        .collect();
    serde_json::json!({
        "claude": repo.join(".claude/settings.local.json").exists() || user("claude"),
        "claude_user": user("claude"),
        "opencode": repo.join(".opencode/plugins/hkit.ts").exists() || user("opencode"),
        "pi": repo.join(".pi/extensions/hkit.ts").exists() || user("pi"),
        "agents_hooks": repo.join(".agents/hooks.json").exists(),
        "storage": repo.join(".storage").exists(),
        "user_hooks": user("agy"),
        "opencode_shim": home.is_some_and(|h| h.join(".opencode/bin/opencode.real").exists()),
        "codex_hooks": home.map_or("absent", codex_trust),
        "duplicates": duplicates,
        "drift": home.map(drift_hosts).unwrap_or_default(),
        "shims": shims,
    })
}

/// Human-readable doctor warnings derived from `doctor_adapters` (never fatal).
pub(crate) fn adapter_warnings(adapters: &Value) -> Vec<String> {
    let list = |key: &str| -> Vec<String> {
        adapters[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    };
    let mut out = Vec::new();
    for host in list("duplicates") {
        out.push(format!(
            "{host}: hkit hooks active both repo-local and user-level (double-fires); run `hkit detach` for this repo"
        ));
    }
    for host in list("drift") {
        out.push(format!(
            "{host}: user-level adapter drifted from bundled template; run `hkit install-user`"
        ));
    }
    for (name, status) in adapters["shims"].as_object().into_iter().flatten() {
        if matches!(status.as_str(), Some("overwritten" | "broken")) {
            out.push(format!(
                "shim {name}: {} (brew/npm upgrade?); run `hkit install-user`",
                status.as_str().unwrap_or("")
            ));
        }
    }
    if adapters["codex_hooks"] == "untrusted" {
        out.push("codex hooks untrusted: run `codex` once interactively and approve the new hkit hooks (hkit never edits config.toml trust)".to_string());
    }
    out
}

fn is_hkit_hook(hook: &Value) -> bool {
    hook["command"]
        .as_str()
        .is_some_and(|c| c.starts_with(HKIT_HOOK_PREFIX))
}

/// Drop hkit hooks from one group; `None` means the group held only hkit hooks.
fn strip_group(group: &Value) -> Option<Value> {
    let hooks = group["hooks"].as_array()?;
    let kept: Vec<Value> = hooks.iter().filter(|h| !is_hkit_hook(h)).cloned().collect();
    if kept.len() == hooks.len() {
        return Some(group.clone());
    }
    if kept.is_empty() {
        return None;
    }
    let mut stripped = group.clone();
    stripped["hooks"] = Value::Array(kept);
    Some(stripped)
}

/// Sorted `event|matcher|command|timeout` of every hkit hook in a Claude-format hooks object.
fn signature(root: &Map<String, Value>) -> Vec<String> {
    let mut sig = Vec::new();
    for (event, groups) in root
        .get("hooks")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        for group in groups.as_array().into_iter().flatten() {
            let matcher = group["matcher"].as_str().unwrap_or("");
            for hook in group["hooks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|h| is_hkit_hook(h))
            {
                let command = hook["command"].as_str().unwrap_or("");
                sig.push(format!("{event}|{matcher}|{command}|{}", hook["timeout"]));
            }
        }
    }
    sig.sort();
    sig
}

fn read_signature(path: &Path) -> Vec<String> {
    signature(&read_json_object(path).unwrap_or_default())
}

/// Merge the hkit hook groups of `template` into `path`: existing hkit groups are replaced in
/// place, new ones are appended after every foreign group, foreign hooks are never touched.
pub(crate) fn merge_hkit_hooks(path: &Path, template: &str, backup: bool) -> Result<(), String> {
    let mut root = read_json_object(path)?;
    let incoming = parse_object(template)?;
    let Some(Value::Object(incoming)) = incoming.get("hooks") else {
        return Err("bundled hooks template must contain a \"hooks\" object".to_string());
    };
    let Value::Object(hooks) = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
    else {
        return Err(format!("{}: \"hooks\" must be an object", path.display()));
    };
    for (event, groups) in incoming {
        let existing = match hooks.get(event) {
            None => Vec::new(),
            Some(Value::Array(groups)) => groups.clone(),
            Some(_) => {
                return Err(format!(
                    "{}: hooks.{event} must be an array",
                    path.display()
                ))
            }
        };
        let mut pending: VecDeque<Value> = groups.as_array().cloned().unwrap_or_default().into();
        let mut merged = Vec::with_capacity(existing.len() + pending.len());
        for group in &existing {
            match strip_group(group) {
                Some(kept) => merged.push(kept),
                None => merged.extend(pending.pop_front()),
            }
        }
        merged.extend(pending);
        hooks.insert(event.clone(), Value::Array(merged));
    }
    write_json_object(path, &root, backup)
}

/// Remove only hkit hook entries, pruning containers hkit emptied and deleting the file when
/// nothing else remains.
pub(crate) fn remove_hkit_hooks(path: &Path, backup: bool) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut root = read_json_object(path)?;
    if let Some(Value::Object(hooks)) = root.get_mut("hooks") {
        let mut emptied = Vec::new();
        for (event, groups) in hooks.iter_mut() {
            if let Value::Array(list) = groups {
                let before = list.len();
                *list = list.iter().filter_map(strip_group).collect();
                if list.is_empty() && before > 0 {
                    emptied.push(event.clone());
                }
            }
        }
        for event in emptied {
            hooks.remove(&event);
        }
        if hooks.is_empty() {
            root.remove("hooks");
        }
    }
    if root.is_empty() {
        return fs::remove_file(path)
            .map_err(|e| format!("failed to remove {}: {e}", path.display()));
    }
    write_json_object(path, &root, backup)
}

/// Merge every top-level key from `source` into the JSON object at `path`, preserving others.
pub(crate) fn merge_json_keys(path: &Path, source: &str, backup: bool) -> Result<(), String> {
    let mut root = read_json_object(path)?;
    for (key, value) in parse_object(source)? {
        root.insert(key, value);
    }
    write_json_object(path, &root, backup)
}

/// Remove one top-level key, deleting the file only when no user keys remain.
pub(crate) fn remove_json_key(path: &Path, key: &str, backup: bool) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut root = read_json_object(path)?;
    root.remove(key);
    if root.is_empty() {
        return fs::remove_file(path)
            .map_err(|e| format!("failed to remove {}: {e}", path.display()));
    }
    write_json_object(path, &root, backup)
}

fn parse_object(source: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str::<Value>(source) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err("bundled hooks JSON must be an object".to_string()),
        Err(e) => Err(format!("invalid bundled hooks JSON: {e}")),
    }
}

/// Read a JSON object, fail-closed on invalid content; a missing file is an empty object.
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

fn write_json_object(path: &Path, object: &Map<String, Value>, backup: bool) -> Result<(), String> {
    let text = serde_json::to_string_pretty(object)
        .map_err(|e| format!("failed to serialize {}: {e}", path.display()))?
        + "\n";
    if fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    atomic_write(path, &text, backup)
}

/// `tmp + rename` in the same directory; with `backup`, keep a one-time `<file>.hkit.bak` of the
/// pre-hkit content before the first modification. A symlinked dotfile is written through to its
/// target, and the existing file mode (e.g. `0600`) is applied at creation of the temp file.
fn atomic_write(path: &Path, content: &str, backup: bool) -> Result<(), String> {
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if backup && path.is_file() {
        let bak = parent.join(format!("{name}.hkit.bak"));
        if !bak.exists() {
            fs::copy(path, &bak)
                .map_err(|e| format!("failed to back up {}: {e}", path.display()))?;
        }
    }
    let tmp = parent.join(format!(".{name}.hkit-tmp.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        if let Ok(meta) = fs::metadata(path) {
            options.mode(meta.permissions().mode() & 0o7777);
        }
    }
    options
        .open(&tmp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, content.as_bytes()))
        .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("failed to replace {}: {e}", path.display())
    })
}

pub(crate) fn resolve_home(home_override: Option<&Path>) -> Option<PathBuf> {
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

/// Install user-level host adapters: Antigravity, Claude and Codex hooks, OpenCode plugin, Pi
/// extension, PATH shims and skills. Claude/Codex are only wired when their home dir exists.
pub(crate) fn run_install_user(home_override: Option<&Path>) -> u8 {
    let Some(home) = resolve_home(home_override) else {
        return 1;
    };
    match install_user_files(&home) {
        Ok(()) => {}
        Err(e) => {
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

fn install_user_files(home: &Path) -> Result<(), String> {
    merge_json_keys(&home.join(AGY_USER_REL), ANTIGRAVITY_HOOKS_TEMPLATE, true)?;
    for (dir, rel, template) in [
        (".claude", CLAUDE_USER_REL, CLAUDE_SETTINGS_TEMPLATE),
        (".codex", CODEX_USER_REL, CODEX_HOOKS_TEMPLATE),
    ] {
        if home.join(dir).is_dir() {
            merge_hkit_hooks(&home.join(rel), template, true)?;
        } else {
            println!("{dir}: skipped (not installed)");
        }
    }
    for (rel, content) in [
        (OPENCODE_USER_REL, OPENCODE_PLUGIN_TEMPLATE),
        (PI_USER_REL, PI_EXTENSION_TEMPLATE),
    ] {
        atomic_write(&home.join(rel), content, false)?;
    }
    Ok(())
}

/// Remove only hkit hook entries (agy key, Claude/Codex `"hkit hook "` hooks) and the two
/// user-level plugin files.
pub(crate) fn run_uninstall_user(home_override: Option<&Path>) -> u8 {
    let Some(home) = resolve_home(home_override) else {
        return 1;
    };
    let removal = remove_json_key(&home.join(AGY_USER_REL), "hkit", true)
        .and_then(|()| remove_hkit_hooks(&home.join(CLAUDE_USER_REL), true))
        .and_then(|()| remove_hkit_hooks(&home.join(CODEX_USER_REL), true));
    if let Err(e) = removal {
        eprintln!("FAIL [HG-UNINSTALL-USER] {e}");
        return 1;
    }
    for rel in [OPENCODE_USER_REL, PI_USER_REL] {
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

#[cfg(test)]
#[path = "user_adapters_tests.rs"]
mod tests;

//! Install of host-level trace shims for PATH agents (opencode, claude, codex, pi, dsh)
//! from the single parameterized TypeScript template `adapters/agent_shim.ts`.
//! Install context is fail-closed; each shim itself is fail-open at runtime.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};

const AGENT_SHIM_TEMPLATE: &str = include_str!("../../../adapters/agent_shim.ts");
/// Homebrew bin dirs probed in order for agents installed outside `$HOME` (pi, dsh).
const BREW_BIN_CANDIDATES: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
/// Env override for the brew bin dir (custom prefixes / sandboxed smoke tests).
const BREW_BIN_DIR_ENV: &str = "HKIT_BREW_BIN_DIR";
/// Override for the bun runtime used in the installed shim shebang. A concrete
/// path is baked in because `env bun` resolves to a mise shim that fails outside
/// a mise-pinned cwd, which would break the shim's fail-open contract.
const BUN_BIN_ENV: &str = "HKIT_BUN_BIN";

/// One agent to shim: `name` is the PATH binary name; `bin_rel` is the dir under
/// `$HOME` holding the real binary, or `brew_bin` for a homebrew-managed name.
/// `legacy_markers` are older shim headers so refresh stays idempotent across upgrades.
struct AgentShim {
    name: &'static str,
    bin_rel: &'static str,
    brew_bin: Option<&'static str>,
    legacy_markers: &'static [&'static str],
}

const AGENTS: [AgentShim; 5] = [
    AgentShim {
        name: "opencode",
        bin_rel: ".opencode/bin",
        brew_bin: None,
        legacy_markers: &[
            // Versioned shim superseded by `agent_shim.sh`, plus the unversioned one.
            "HKIT_OPENCODE_SHIM=1",
            "Host-level trace wrapper (hkit fix)",
        ],
    },
    AgentShim {
        name: "claude",
        bin_rel: ".local/bin",
        brew_bin: None,
        legacy_markers: &[],
    },
    AgentShim {
        name: "codex",
        bin_rel: ".local/bin",
        brew_bin: None,
        legacy_markers: &[],
    },
    AgentShim {
        name: "pi",
        bin_rel: "",
        brew_bin: Some("pi"),
        legacy_markers: &[],
    },
    AgentShim {
        name: "dsh",
        bin_rel: "",
        brew_bin: Some("dsh"),
        legacy_markers: &[],
    },
];

fn is_our_shim(content: &str, agent: &AgentShim) -> bool {
    content.contains(&format!("HKIT_AGENT_SHIM={}", agent.name))
        || agent.legacy_markers.iter().any(|m| content.contains(m))
}

/// Doctor's `path_shims`: for each agent, is the first PATH hit our shim, and is
/// `HKIT_AGENT_REAL` set (a warning: the real binary is being launched directly)?
/// Tests pass a temp PATH and `HKIT_AGENT_REAL` state, never the real ones.
pub(crate) fn doctor_path_shims_with(
    path: &std::ffi::OsStr,
    agent_real_set: bool,
) -> serde_json::Map<String, serde_json::Value> {
    AGENTS
        .iter()
        .map(|agent| {
            let first = std::env::split_paths(&path)
                .map(|dir| dir.join(agent.name))
                .find(|p| p.is_file());
            let shim = first
                .and_then(|p| {
                    let mut file = fs::File::open(p).ok()?;
                    let mut buf = [0u8; 4096];
                    let n = std::io::Read::read(&mut file, &mut buf).ok()?;
                    std::str::from_utf8(&buf[..n])
                        .ok()
                        .map(|head| is_our_shim(head, agent))
                })
                .unwrap_or(false);
            (
                agent.name.to_string(),
                serde_json::json!({"is_our_shim": shim, "agent_real_set": agent_real_set}),
            )
        })
        .collect()
}

/// Resolve a concrete bun executable for the shebang. `env bun` can resolve to
/// a mise shim that errors outside a mise-pinned cwd; baking a real path keeps
/// the shim fail-open everywhere Orca might launch an agent.
fn resolve_bun() -> PathBuf {
    if let Ok(bin) = std::env::var(BUN_BIN_ENV) {
        if !bin.trim().is_empty() {
            return PathBuf::from(bin);
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mut candidates = vec![
        PathBuf::from("/opt/homebrew/bin/bun"),
        PathBuf::from("/usr/local/bin/bun"),
        PathBuf::from(format!("{home}/.bun/bin/bun")),
    ];
    // Newest-first under a mise install layout.
    if let Ok(entries) = fs::read_dir(format!("{home}/.local/share/mise/installs/bun")) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path().join("bin/bun"))
            .filter(|p| p.is_file())
            .collect();
        versions.sort_by(|a, b| b.cmp(a));
        candidates.extend(versions);
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("bun"))
}

fn render_shim(agent: &AgentShim, real_path: &Path, bun: &Path) -> String {
    AGENT_SHIM_TEMPLATE
        .replace("@AGENT_NAME@", agent.name)
        .replace("@REAL_PATH@", &real_path.display().to_string())
        .replace("#!/usr/bin/env bun", &format!("#!{}", bun.display()))
}

fn default_brew_bin_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var(BREW_BIN_DIR_ENV) {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir));
        }
    }
    if cfg!(test) {
        return None;
    }
    BREW_BIN_CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|dir| dir.is_dir())
}

/// Install trace shims for all known agents. Skip-if-absent agents are reported and
/// never fail the install; a refused foreign binary (fail-closed) still lets the
/// remaining agents install but makes the whole command exit non-zero.
pub(crate) fn install_agent_shims(home: &Path) -> Result<(), String> {
    let bun = resolve_bun();
    install_agent_shims_in(home, default_brew_bin_dir().as_deref(), &bun)
}

fn install_agent_shims_in(
    home: &Path,
    brew_bin_dir: Option<&Path>,
    bun: &Path,
) -> Result<(), String> {
    println!("agent antigravity: not shimmable (not on PATH; Orca launches internally)");
    let mut refusals = Vec::new();
    for agent in &AGENTS {
        let dir = match agent.brew_bin {
            Some(_) => match brew_bin_dir {
                Some(dir) => dir.to_path_buf(),
                None => {
                    println!("agent {}: skipped (no homebrew bin dir found)", agent.name);
                    continue;
                }
            },
            None => home.join(agent.bin_rel),
        };
        match install_agent_shim(&dir, agent, bun) {
            Ok(None) => {}
            Ok(Some(msg)) => println!("agent {msg}"),
            Err(e) => {
                eprintln!("FAIL [HG-INSTALL-USER] {e}");
                refusals.push(e);
            }
        }
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} agent shim(s) refused installation",
            refusals.len()
        ))
    }
}

/// Per-agent install: `Ok(Some(msg))` = skipped with reason, `Ok(None)` = installed.
fn install_agent_shim(dir: &Path, agent: &AgentShim, bun: &Path) -> Result<Option<String>, String> {
    let shim_path = dir.join(agent.name);
    let real_path = dir.join(format!("{}.real", agent.name));
    if shim_path.exists() {
        let content = match fs::read(&shim_path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                return Err(format!("failed to read {}: {e}", shim_path.display()));
            }
        };
        if !is_our_shim(&content, agent) {
            if real_path.exists() {
                return Err(format!(
                    "refusing to shim {}: {} is not the hkit shim and {} already exists; \
                     remove one manually to proceed",
                    agent.name,
                    shim_path.display(),
                    real_path.display()
                ));
            }
            fs::rename(&shim_path, &real_path)
                .map_err(|e| format!("failed to rename existing {} binary: {e}", agent.name))?;
        }
    } else if !real_path.exists() {
        return Ok(Some(format!(
            "{}: skipped (missing binary: neither {} nor {} exists)",
            agent.name,
            shim_path.display(),
            real_path.display()
        )));
    }
    fs::create_dir_all(dir).map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
    fs::write(&shim_path, render_shim(agent, &real_path, bun))
        .map_err(|e| format!("failed to write {}: {e}", shim_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shim_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("failed to chmod {}: {e}", shim_path.display()))?;
    }
    println!(
        "agent {}: shimmed {} -> {}",
        agent.name,
        shim_path.display(),
        real_path.display()
    );
    Ok(None)
}

/// Doctor probe: `(agent, status)` with status `ok` (shim + `.real`), `absent` (agent not
/// installed), `unshimmed` (real binary at the PATH name, never shimmed), `overwritten` (a
/// `brew upgrade`/`npm i -g` replaced our shim while a stale `.real` remains) or `broken`
/// (our shim without its `.real`, or `.real` without a shim).
pub(crate) fn check_shim_integrity(home: &Path) -> Vec<(&'static str, &'static str)> {
    check_shim_integrity_in(home, default_brew_bin_dir().as_deref())
}

fn check_shim_integrity_in(
    home: &Path,
    brew_bin_dir: Option<&Path>,
) -> Vec<(&'static str, &'static str)> {
    AGENTS
        .iter()
        .map(|agent| {
            let dir = match (agent.brew_bin, brew_bin_dir) {
                (None, _) => home.join(agent.bin_rel),
                (Some(_), Some(dir)) => dir.to_path_buf(),
                (Some(_), None) => return (agent.name, "absent"),
            };
            let real = dir.join(format!("{}.real", agent.name)).exists();
            let status = match fs::read(dir.join(agent.name)) {
                Err(_) if real => "broken",
                Err(_) => "absent",
                Ok(bytes) if is_our_shim(&String::from_utf8_lossy(&bytes), agent) => {
                    if real {
                        "ok"
                    } else {
                        "broken"
                    }
                }
                Ok(_) if real => "overwritten",
                Ok(_) => "unshimmed",
            };
            (agent.name, status)
        })
        .collect()
}

#[cfg(test)]
#[path = "agent_shim_tests.rs"]
mod tests;

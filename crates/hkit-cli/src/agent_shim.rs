//! Install of host-level trace shims for PATH agents (opencode, claude, codex, pi, dsh)
//! from the single parameterized template `adapters/agent_shim.sh`.
//! Install context is fail-closed; each shim itself is fail-open at runtime.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};

const AGENT_SHIM_TEMPLATE: &str = include_str!("../../../adapters/agent_shim.sh");
/// Homebrew bin dirs probed in order for agents installed outside `$HOME` (pi, dsh).
const BREW_BIN_CANDIDATES: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
/// Env override for the brew bin dir (custom prefixes / sandboxed smoke tests).
const BREW_BIN_DIR_ENV: &str = "HKIT_BREW_BIN_DIR";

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

fn render_shim(agent: &AgentShim, real_path: &Path) -> String {
    AGENT_SHIM_TEMPLATE
        .replace("@AGENT_NAME@", agent.name)
        .replace("@REAL_PATH@", &real_path.display().to_string())
}

fn default_brew_bin_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var(BREW_BIN_DIR_ENV) {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir));
        }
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
    install_agent_shims_in(home, default_brew_bin_dir().as_deref())
}

fn install_agent_shims_in(home: &Path, brew_bin_dir: Option<&Path>) -> Result<(), String> {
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
        match install_agent_shim(&dir, agent) {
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
fn install_agent_shim(dir: &Path, agent: &AgentShim) -> Result<Option<String>, String> {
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
    fs::write(&shim_path, render_shim(agent, &real_path))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-agshim-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn seed_real(home: &Path, bin_rel: &str, name: &str) {
        let bin = home.join(bin_rel);
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join(name), "#!/bin/sh\necho FAKE_REAL \"$@\"\n");
    }

    fn shim_of(home: &Path, bin_rel: &str, name: &str) -> String {
        fs::read_to_string(home.join(bin_rel).join(name)).unwrap_or_default()
    }

    fn real_of(home: &Path, bin_rel: &str, name: &str) -> String {
        fs::read_to_string(home.join(bin_rel).join(format!("{name}.real"))).unwrap_or_default()
    }

    #[test]
    fn test_install_renames_real_is_idempotent_and_never_clobbers_real() {
        let home = temp_dir("flow");
        seed_real(&home, ".opencode/bin", "opencode");
        seed_real(&home, ".local/bin", "claude");
        seed_real(&home, ".local/bin", "codex");
        let brew = temp_dir("brew");
        seed_real(&brew, "", "pi");
        seed_real(&brew, "", "dsh");
        assert_eq!(install_agent_shims_in(&home, Some(&brew)), Ok(()));
        for (rel, name) in [
            (".opencode/bin", "opencode"),
            (".local/bin", "claude"),
            (".local/bin", "codex"),
        ] {
            assert_eq!(
                real_of(&home, rel, name),
                "#!/bin/sh\necho FAKE_REAL \"$@\"\n"
            );
            let shim = shim_of(&home, rel, name);
            assert!(shim.contains(&format!("HKIT_AGENT_SHIM={name}")));
            assert!(
                shim.contains(&format!("/{}.real", name)),
                "REAL default baked in"
            );
        }
        for name in ["pi", "dsh"] {
            let shim = fs::read_to_string(brew.join(name)).unwrap_or_default();
            assert!(shim.contains(&format!("HKIT_AGENT_SHIM={name}")));
            assert!(shim.contains(&format!("{name}.real")));
        }
        // Idempotence: second run must not touch any .real.
        assert_eq!(install_agent_shims_in(&home, Some(&brew)), Ok(()));
        assert_eq!(
            real_of(&home, ".opencode/bin", "opencode"),
            "#!/bin/sh\necho FAKE_REAL \"$@\"\n"
        );
        assert_eq!(
            real_of(&home, ".local/bin", "claude"),
            "#!/bin/sh\necho FAKE_REAL \"$@\"\n"
        );
        assert_eq!(
            fs::read_to_string(brew.join("pi.real")).unwrap_or_default(),
            "#!/bin/sh\necho FAKE_REAL \"$@\"\n"
        );
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&brew);
    }

    #[test]
    fn test_legacy_opencode_shim_is_refreshed_not_refused() {
        let home = temp_dir("legacy");
        let bin = home.join(".opencode/bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join("opencode"), "#!/bin/sh\nHKIT_OPENCODE_SHIM=1\n");
        let _ = fs::write(bin.join("opencode.real"), "REAL");
        assert_eq!(install_agent_shims_in(&home, None), Ok(()));
        assert!(shim_of(&home, ".opencode/bin", "opencode").contains("HKIT_AGENT_SHIM=opencode"));
        assert_eq!(real_of(&home, ".opencode/bin", "opencode"), "REAL");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_native_binary_at_shim_path_is_renamed_not_refused() {
        // claude/codex on this machine are native Mach-O launchers (symlinked),
        // not UTF-8 scripts: reading them must degrade to lossy text, treat the
        // file as a foreign real binary, and rename it to .real (no .real yet).
        let home = temp_dir("native");
        let bin = home.join(".local/bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(
            bin.join("claude"),
            [0xCF, 0xFA, 0xED, 0xFE, 0x00, 0xFF, 0x01],
        );
        assert_eq!(install_agent_shims_in(&home, None), Ok(()));
        assert!(shim_of(&home, ".local/bin", "claude").contains("HKIT_AGENT_SHIM=claude"));
        let real = fs::read(bin.join("claude.real")).unwrap_or_default();
        assert_eq!(&real[..4], &[0xCF, 0xFA, 0xED, 0xFE], "Mach-O preserved");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_missing_agents_are_skipped_and_never_fail_the_install() {
        let home = temp_dir("skip");
        let brew = temp_dir("brew-skip");
        seed_real(&home, ".local/bin", "claude");
        assert_eq!(install_agent_shims_in(&home, Some(&brew)), Ok(()));
        assert!(shim_of(&home, ".local/bin", "claude").contains("HKIT_AGENT_SHIM=claude"));
        for rel in [".opencode/bin", ".local/bin"] {
            assert!(!home.join(rel).join("opencode").exists());
            assert!(!home.join(rel).join("codex").exists());
        }
        assert!(!brew.join("pi").exists());
        assert!(!brew.join("dsh").exists());
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&brew);
    }

    #[test]
    fn test_refuse_path_is_fail_closed_but_does_not_block_other_agents() {
        let home = temp_dir("refuse");
        let brew = temp_dir("brew-refuse");
        let bin = home.join(".local/bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join("claude"), "#!/bin/sh\necho FOREIGN \"$@\"\n");
        let _ = fs::write(bin.join("claude.real"), "OTHER");
        seed_real(&home, ".local/bin", "codex");
        assert!(
            install_agent_shims_in(&home, Some(&brew))
                .err()
                .unwrap_or_default()
                .contains("refused"),
            "refusal must fail the install closed"
        );
        assert_eq!(
            fs::read_to_string(bin.join("claude")).unwrap_or_default(),
            "#!/bin/sh\necho FOREIGN \"$@\"\n",
            "refuse path must not modify the foreign file"
        );
        assert_eq!(
            fs::read_to_string(bin.join("claude.real")).unwrap_or_default(),
            "OTHER",
            "refuse path must never clobber the real binary"
        );
        assert!(
            shim_of(&home, ".local/bin", "codex").contains("HKIT_AGENT_SHIM=codex"),
            "other agents must still install despite one refusal"
        );
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&brew);
    }
}

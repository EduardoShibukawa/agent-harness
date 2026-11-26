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

    /// A concrete bun path used in tests so the rendered shim is executable.
    fn test_bun() -> PathBuf {
        std::env::var("HKIT_BUN_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|_| resolve_bun())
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
        assert_eq!(
            install_agent_shims_in(&home, Some(&brew), &test_bun()),
            Ok(())
        );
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
        assert_eq!(
            install_agent_shims_in(&home, Some(&brew), &test_bun()),
            Ok(())
        );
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
        assert_eq!(install_agent_shims_in(&home, None, &test_bun()), Ok(()));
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
        assert_eq!(install_agent_shims_in(&home, None, &test_bun()), Ok(()));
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
        assert_eq!(
            install_agent_shims_in(&home, Some(&brew), &test_bun()),
            Ok(())
        );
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
    fn test_shim_skips_utility_subcommands_but_wraps_agent_sessions() {
        // Render a shim with a fake `hkit` and fake real binary, then assert
        // utility invocations bypass `run wrap` while a session call is wrapped.
        let dir = temp_dir("utility-skip");
        let hkit = dir.join("hkit");
        let real = dir.join("opencode.real");
        let shim = dir.join("opencode");
        fs::write(
            &hkit,
            "#!/bin/sh\nprintf '%s\\n' \"WRAPPER:$*\" >&2\necho wrapper-out\n",
        )
        .unwrap_or_default();
        fs::write(&real, "#!/bin/sh\necho REAL \"$@\"\n").unwrap_or_default();
        let rendered = render_shim(
            &AgentShim {
                name: "opencode",
                bin_rel: ".opencode/bin",
                brew_bin: None,
                legacy_markers: &[],
            },
            &real,
            &test_bun(),
        );
        fs::write(&shim, rendered).unwrap_or_default();
        use std::os::unix::fs::PermissionsExt;
        for p in [&hkit, &real, &shim] {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
        }
        let run = |args: &[&str]| -> String {
            let Ok(out) = std::process::Command::new(&shim)
                .args(args)
                .env("HKIT_BIN", &hkit)
                .env("ORCA_AGENT_SESSION_ID", "sess-42")
                .env_remove("HKIT_NO_WRAP")
                .current_dir(&dir)
                .output()
            else {
                return String::new();
            };
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        };
        // Utility subcommands must reach the real binary with no wrapper marker.
        for utility in [
            "models",
            "--help",
            "-h",
            "--version",
            "-V",
            "help",
            "auth",
            "mcp",
        ] {
            let output = run(&[utility]);
            assert!(
                output.starts_with("REAL"),
                "expected real binary for `{utility}`, got: {output}"
            );
            assert!(
                !output.contains("WRAPPER:"),
                "utility `{utility}` was wrapped: {output}"
            );
        }
        // A real agent session (with harness.yaml in cwd) must be wrapped.
        fs::write(dir.join("harness.yaml"), "version: 1\n").unwrap_or_default();
        let output = run(&["run", "something"]);
        assert!(
            output.contains("WRAPPER:"),
            "session call was not wrapped: {output}"
        );
        let _ = fs::remove_dir_all(&dir);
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
            install_agent_shims_in(&home, Some(&brew), &test_bun())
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

    #[test]
    fn test_check_shim_integrity_flags_overwritten_and_broken_shims() {
        let home = temp_dir("integrity-home");
        let brew = temp_dir("integrity-brew");
        seed_real(&home, ".local/bin", "claude");
        seed_real(&home, ".local/bin", "codex");
        assert!(install_agent_shims_in(&home, Some(&brew), &test_bun()).is_ok());
        let status = |name: &str| {
            check_shim_integrity_in(&home, Some(&brew))
                .into_iter()
                .find(|(n, _)| *n == name)
                .map(|(_, s)| s)
        };
        assert_eq!(status("claude"), Some("ok"));
        assert_eq!(
            status("pi"),
            Some("absent"),
            "agents never installed are absent"
        );

        // `npm i -g` / `brew upgrade` replaces the shim with a fresh binary; `.real` goes stale.
        let bin = home.join(".local/bin");
        let _ = fs::write(
            bin.join("claude"),
            "#!/bin/sh
echo NEW\n",
        );
        assert_eq!(status("claude"), Some("overwritten"));
        // Our shim whose `.real` vanished can no longer exec the agent.
        let _ = fs::remove_file(bin.join("codex.real"));
        assert_eq!(status("codex"), Some("broken"));
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&brew);
    }
}

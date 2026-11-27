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

// SPEC-H24:AC-3
#[test]
fn test_shim_skips_utility_subcommands_but_wraps_agent_sessions() {
    // Render a shim with a fake `hkit` and fake real binary, then assert
    // utility invocations bypass `run wrap` while a session call passes the
    // shim's own agent even when ORCA_AGENT names another one.
    let dir = temp_dir("utility-skip");
    let hkit = dir.join("hkit");
    let real = dir.join("claude.real");
    let shim = dir.join("claude");
    fs::write(
        &hkit,
        "#!/bin/sh\nprintf '%s\\n' \"WRAPPER:$*\" >&2\necho wrapper-out\n",
    )
    .unwrap_or_default();
    fs::write(&real, "#!/bin/sh\necho REAL \"$@\"\n").unwrap_or_default();
    let rendered = render_shim(
        &AgentShim {
            name: "claude",
            bin_rel: ".local/bin",
            brew_bin: None,
            legacy_markers: &[],
        },
        &real,
        &test_bun(),
    );
    assert!(
        !rendered.contains("@AGENT_NAME@"),
        "rendered shim still has an unsubstituted agent placeholder"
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
            .env("ORCA_AGENT", "opencode")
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
        output.contains("WRAPPER:run wrap --agent claude --"),
        "session call did not pass the shim's agent: {output}"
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

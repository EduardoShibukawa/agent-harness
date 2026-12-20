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
            .env("HKIT_OS_BRONZE", "off")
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

// SPEC-H42 T02c: OS profile layer in the shim.
const SBX: &str = "/usr/bin/sandbox-exec";

fn test_nested() -> bool {
    std::process::Command::new(SBX)
        .args([
            "-p",
            crate::bronze_os::NESTED_PROBE_PROFILE,
            "/usr/bin/true",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map(|o| o.status.code() == Some(71))
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn skip_nested() -> bool {
    let nested = test_nested();
    if nested {
        println!("skipped: HG-BRONZE-OS-NESTED (run unsandboxed)");
    }
    nested
}

/// Render `name`'s shim next to a fake `hkit` and fake real binary; returns (dir, shim, hkit).
fn os_fixture(
    tag: &str,
    name: &'static str,
    hkit: &str,
    real: &str,
) -> (PathBuf, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir(tag);
    let (hk, rl, shim) = (
        dir.join("hkit"),
        dir.join(format!("{name}.real")),
        dir.join(name),
    );
    let rendered = render_shim(
        &AgentShim {
            name,
            bin_rel: ".local/bin",
            brew_bin: None,
            legacy_markers: &[],
        },
        &rl,
        &test_bun(),
    );
    for (p, body) in [(&hk, hkit), (&rl, real), (&shim, rendered.as_str())] {
        fs::write(p, body).unwrap_or_default();
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
    }
    (dir, shim, hk)
}

/// Fake hkit: `bronze-profile` prints a profile denying writes under `$STAND_IN`; `run wrap -- X` execs X.
fn fake_hkit(profile_ok: bool) -> String {
    let profile = if profile_ok {
        "printf '(version 1)(allow default)(deny file-write* (subpath \"%s\"))\\n' \"$STAND_IN\"; exit 0"
    } else {
        "echo 'HG-BRONZE-OS-UNAVAILABLE: fake failure' >&2; exit 1"
    };
    format!(
        "#!/bin/sh\nif [ \"$1\" = bronze-profile ]; then {profile}; fi\n\
         if [ \"$1\" = run ]; then while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\"; fi\nexit 9\n"
    )
}

fn run3(c: &mut std::process::Command) -> (String, String, Option<i32>) {
    c.output().map_or_else(
        |_| (String::new(), String::new(), None),
        |o| {
            (
                String::from_utf8_lossy(&o.stdout).into_owned(),
                String::from_utf8_lossy(&o.stderr).into_owned(),
                o.status.code(),
            )
        },
    )
}

fn shim_cmd(shim: &Path, hkit: &Path, args: &[&str]) -> std::process::Command {
    let mut c = std::process::Command::new(shim);
    c.args(args)
        .env("HKIT_BIN", hkit)
        .env_remove("HKIT_NO_WRAP")
        .env_remove("HKIT_OS_BRONZE")
        .env_remove("ORCA_AGENT_SESSION_ID");
    c
}

#[test]
fn test_os_layer_off_runs_real_and_logs_off() {
    let (dir, shim, hkit) = os_fixture(
        "os-off",
        "claude",
        &fake_hkit(true),
        "#!/bin/sh\necho REAL \"$@\"\n",
    );
    let (so, se, _) = run3(shim_cmd(&shim, &hkit, &["a"]).env("HKIT_OS_BRONZE", "off"));
    assert_eq!(so, "REAL a\n");
    assert!(se.contains("HG-BRONZE-OS-OFF"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_os_layer_profile_failure_runs_real_and_passes_exit_code() {
    let (dir, shim, hkit) = os_fixture(
        "os-unavail",
        "claude",
        &fake_hkit(false),
        "#!/bin/sh\necho REAL\nexit 7\n",
    );
    let (so, se, code) = run3(&mut shim_cmd(&shim, &hkit, &[]));
    assert_eq!(so, "REAL\n");
    assert_eq!(code, Some(7));
    // Inside a sandboxed tree the shim's nested probe exits 71 and the shim returns before
    // calling `hkit bronze-profile`, by design (silent; the outer profile binds the tree), so the
    // profile-failure path is reachable only unsandboxed. Assert the behaviour each case owes.
    if test_nested() {
        assert!(
            !se.contains("HG-BRONZE-OS"),
            "nested start must stay silent: {se}"
        );
    } else {
        assert!(se.contains("HG-BRONZE-OS-UNAVAILABLE"), "stderr: {se}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn test_os_layer_applied_blocks_write_and_keeps_stdout_clean() {
    if skip_nested() {
        return;
    }
    let root = temp_dir("os-applied-root")
        .canonicalize()
        .unwrap_or_default();
    let real = "#!/bin/sh\nprintf '{\"k\":1}\\n'\ntouch \"$STAND_IN/x\" 2>&2\n";
    let (dir, shim, hkit) = os_fixture("os-applied", "claude", &fake_hkit(true), real);
    // Plain CLI, HKIT_NO_WRAP=1 and a missing harness.yaml all still get the profile.
    for no_wrap in [false, true] {
        let mut c = shim_cmd(&shim, &hkit, &[]);
        c.env("STAND_IN", &root).current_dir(&dir);
        if no_wrap {
            c.env("HKIT_NO_WRAP", "1");
        }
        let (so, se, _) = run3(&mut c);
        assert_eq!(so, "{\"k\":1}\n");
        assert!(se.contains("Operation not permitted"));
        assert!(!root.join("x").exists());
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&root);
}

#[cfg(target_os = "macos")]
#[test]
fn test_os_layer_nested_runs_real_silently() {
    if skip_nested() {
        return;
    }
    let (dir, shim, hkit) = os_fixture(
        "os-nested",
        "claude",
        &fake_hkit(true),
        "#!/bin/sh\nprintf '{\"k\":1}\\n'\n",
    );
    let mut outer = std::process::Command::new(SBX);
    outer
        // A deny rule makes the outer profile restrictive, so any nested apply exits 71.
        .args([
            "-p",
            "(version 1)(allow default)(deny file-write* (subpath \"/private/tmp/h42-none\"))",
        ])
        .arg(&shim)
        .env("HKIT_BIN", &hkit)
        .env("STAND_IN", &dir)
        .env_remove("HKIT_OS_BRONZE");
    let (so, se, code) = run3(&mut outer);
    assert_eq!(so, "{\"k\":1}\n", "{se}");
    assert_eq!(code, Some(0));
    assert!(!se.contains("HG-BRONZE-OS"));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn test_os_layer_codex_gets_inner_sandbox_off_only_when_profile_applied() {
    let real = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$ARGV_OUT\"\n";
    let (dir, shim, hkit) = os_fixture("os-codex", "codex", &fake_hkit(true), real);
    let (argv, root) = (
        dir.join("argv.txt"),
        temp_dir("os-codex-root").canonicalize().unwrap_or_default(),
    );
    let run = |off: bool, session: bool| -> String {
        let _ = fs::remove_file(&argv);
        let mut c = shim_cmd(&shim, &hkit, &["run", "x"]);
        c.env("ARGV_OUT", &argv)
            .env("STAND_IN", &root)
            .current_dir(&dir);
        if off {
            c.env("HKIT_OS_BRONZE", "off");
        }
        if session {
            c.env("ORCA_AGENT_SESSION_ID", "s1");
        }
        let _ = c.output();
        fs::read_to_string(&argv).unwrap_or_default()
    };
    fs::write(dir.join("harness.yaml"), "version: 1\n").unwrap_or_default();
    assert_eq!(run(true, false), "run\nx\n");
    assert_eq!(run(true, true), "run\nx\n");
    if !skip_nested() {
        let want = "-c\nsandbox_mode=\"danger-full-access\"\nrun\nx\n";
        assert_eq!(run(false, false), want, "unwrapped form");
        assert_eq!(run(false, true), want, "hkit run wrap form");
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&root);
}

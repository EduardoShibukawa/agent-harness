use super::*;
use std::fs;
use std::process::Output;

fn temp_dir(tag: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("hkit-bos-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::canonicalize(&dir).map_err(|e| e.to_string())
}

fn s(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

#[test]
fn profile_has_lexical_real_and_ancestor_literals() -> Result<(), String> {
    let base = temp_dir("shape")?;
    let real = base.join("real-root");
    fs::create_dir_all(&real).map_err(|e| e.to_string())?;
    let link = base.join("link-root");
    std::os::unix::fs::symlink(&real, &link).map_err(|e| e.to_string())?;
    let p = profile_for(&[s(&link)])?;
    assert!(p.starts_with("(version 1)\n(allow default)\n"));
    assert!(p.contains(&format!("(deny file-write* (subpath \"{}\"))", s(&link))));
    assert!(p.contains(&format!("(deny file-write* (subpath \"{}\"))", s(&real))));
    assert!(p.contains(&format!(
        "(deny file-write-unlink (literal \"{}\"))",
        s(&base)
    )));
    assert!(!p.contains("(literal \"/\")"));
    let lits: Vec<&str> = p.lines().filter(|l| l.contains("(literal")).collect();
    let mut sorted = lits.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(lits, sorted, "ancestors sorted and deduplicated");
    let _ = fs::remove_dir_all(&base);
    Ok(())
}

#[test]
fn missing_root_keeps_realpath_of_deepest_existing_ancestor() -> Result<(), String> {
    let base = temp_dir("missing")?;
    let p = profile_for(&[s(&base.join("a/b"))])?;
    assert!(p.contains(&format!("(subpath \"{}\")", s(&base.join("a/b")))));
    Ok(())
}

#[test]
fn quote_backslash_and_control_chars_are_rejected() {
    for bad in ["/tmp/a\"b", "/tmp/a\\b", "/tmp/a\nb"] {
        assert!(profile_for(&[bad.to_string()]).is_err(), "{bad:?}");
    }
}

#[test]
fn roots_use_absolute_config_entries_plus_builtins_only() -> Result<(), String> {
    let base = temp_dir("roots")?;
    let sub = base.join("x/y");
    fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
    let none = roots(&sub);
    assert_eq!(
        none.len(),
        hkit_core::DEFAULT_PROTECTED_PATHS
            .iter()
            .filter(|p| p.starts_with('/'))
            .count()
    );
    let yaml = format!(
        "version: 1\nproject_name: t\nprotected_paths:\n  - {}/standin/\n  - rel/store\n",
        s(&base)
    );
    fs::write(base.join("harness.yaml"), yaml).map_err(|e| e.to_string())?;
    let got = roots(&sub);
    assert!(got.contains(&format!("{}/standin", s(&base))));
    assert!(!got.iter().any(|p| p.contains("rel/store")));
    assert!(got.iter().all(|p| p.starts_with('/')));
    assert_eq!(got.len(), none.len() + 1);
    fs::write(base.join("harness.yaml"), "not: [valid").map_err(|e| e.to_string())?;
    assert_eq!(roots(&sub), none, "invalid harness.yaml: built-ins only");
    let _ = fs::remove_dir_all(&base);
    Ok(())
}

fn sandboxed(profile: &str, script: &str) -> Result<Output, String> {
    Command::new(SANDBOX_EXEC)
        .args(["-p", profile, "sh", "-c", script])
        .output()
        .map_err(|e| e.to_string())
}

fn denied(profile: &str, script: &str) -> Result<(), String> {
    let out = sandboxed(profile, script)?;
    let err = String::from_utf8_lossy(&out.stderr);
    if out.status.success() || !err.contains("Operation not permitted") {
        return Err(format!("not denied: {script}: {:?} {err}", out.status));
    }
    Ok(())
}

#[test]
fn seatbelt_denies_writes_in_root_and_allows_elsewhere() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    if nested_sandbox() == Some(true) {
        println!("skipped: HG-BRONZE-OS-NESTED (run unsandboxed)");
        return Ok(());
    }
    let base = temp_dir("behaviour")?;
    let root = base.join("standin");
    let other = base.join("other");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    fs::create_dir_all(&other).map_err(|e| e.to_string())?;
    fs::write(root.join("f"), "data").map_err(|e| e.to_string())?;
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .map_err(|e| e.to_string())
    };
    git(&["init", "-q"])?;
    let (r, o) = (s(&root), s(&other));
    let p = profile_for(std::slice::from_ref(&r))?;
    denied(&p, &format!("touch {r}/new"))?;
    denied(&p, &format!("rm {r}/f"))?;
    denied(&p, &format!("mv {r}/f {r}/g"))?;
    denied(&p, &format!("echo x > {r}/f"))?;
    denied(
        &p,
        &format!("git -C {r} -c user.name=t -c user.email=t@t commit -q --allow-empty -m x"),
    )?;
    let ok = sandboxed(&p, &format!("echo y > {o}/w && cat {r}/f"))?;
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout), "data");
    assert_eq!(
        fs::read_to_string(root.join("f")).unwrap_or_default(),
        "data"
    );
    let _ = fs::remove_dir_all(&base);
    Ok(())
}

/// SPEC-H42 T02d: an identical outer profile used to be accepted (exit 0), so the unique
/// probe must report nested for a child running under `(version 1)(allow default)`.
#[test]
fn nested_probe_detects_outer_sandbox() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    if std::env::var_os("HKIT_NESTED_PROBE_CHILD").is_some() {
        assert_eq!(
            nested_sandbox(),
            Some(true),
            "child did not see the outer profile"
        );
        return Ok(());
    }
    if nested_sandbox() == Some(true) {
        println!("skipped: HG-BRONZE-OS-NESTED (run unsandboxed)");
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = Command::new(SANDBOX_EXEC)
        .arg("-p")
        .arg("(version 1)(allow default)")
        .arg(exe)
        .args([
            "--exact",
            "bronze_os::tests::nested_probe_detects_outer_sandbox",
            "--nocapture",
        ])
        .env("HKIT_NESTED_PROBE_CHILD", "1")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "nested child did not pass: {} stdout={stdout} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

/// SPEC-H42 T03a: per-host lines use injected state only; no real HOME or PATH is read.
#[test]
fn doctor_hosts_report_foreign_repos_per_host() -> Result<(), String> {
    let dir = temp_dir("hosts")?;
    let home = temp_dir("hosts-home")?;
    fs::write(dir.join("harness.yaml"), "version: 1\nproject_name: t\n")
        .map_err(|e| e.to_string())?;
    let path = std::ffi::OsStr::new("/usr/bin:/bin");
    let on = doctor_object_with(&dir, Some(&home), false, path, false);
    let off = doctor_object_with(&dir, Some(&home), true, path, false);

    assert_eq!(off["layer"].as_str(), Some("off"));
    for name in ["claude", "opencode", "pi", "dsh", "codex", "antigravity"] {
        assert_eq!(
            off["hosts"][name]["foreign_repos"].as_str(),
            Some("lexical-only"),
            "{name} with HKIT_OS_BRONZE=off"
        );
        assert_eq!(off["hosts"][name]["stores"].as_str(), Some("lexical-only"));
        assert!(off["hosts"][name].get("native_sandbox").is_none());
    }

    let expected = if on["layer"].as_str() == Some("on") {
        "os-profile"
    } else {
        "lexical-only"
    };
    for name in ["claude", "opencode", "pi", "dsh", "codex"] {
        assert_eq!(
            on["hosts"][name]["foreign_repos"].as_str(),
            Some(expected),
            "{name} foreign_repos"
        );
        assert_eq!(on["hosts"][name]["stores"].as_str(), Some("lexical-only"));
    }
    assert_eq!(
        on["hosts"]["antigravity"]["foreign_repos"].as_str(),
        Some("lexical-only")
    );
    if on["layer"].as_str() == Some("on") {
        assert_eq!(
            on["hosts"]["codex"]["native_sandbox"].as_str(),
            Some("off-under-profile")
        );
    } else {
        assert!(on["hosts"]["codex"].get("native_sandbox").is_none());
    }

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&home);
    Ok(())
}

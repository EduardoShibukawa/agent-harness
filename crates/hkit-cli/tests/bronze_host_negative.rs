//! SPEC-H40 review P1: `--host antigravity` must honour the CLI flags instead of
//! silently evaluating an empty Antigravity payload (which passed vacuously).

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BRAIN: &str = "/Users/u/.gemini/antigravity-cli/brain";
const ID: &str = "0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";

fn temp_repo(tag: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("hkit-bronze-neg-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("temp repo: {e:?}"))?;
    fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: bronzeneg\nstacks: [rust]\n",
    )
    .map_err(|e| format!("harness.yaml: {e:?}"))?;
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("git init: {e:?}"))?;
    Ok(dir)
}

fn hook(
    repo: &Path,
    host: &str,
    extra: &[&str],
    payload: Option<&Value>,
) -> Result<(String, i32), String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .args([
            "hook",
            "pre",
            "--host",
            host,
            "--require-harness-yaml",
            "--repo",
        ])
        .arg(repo)
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("HOME", repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .spawn()
        .map_err(|e| format!("spawn hkit: {e:?}"))?;
    if let Some(value) = payload {
        let mut stdin = child.stdin.take().ok_or("stdin")?;
        stdin
            .write_all(value.to_string().as_bytes())
            .map_err(|e| format!("stdin write: {e:?}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("wait: {e:?}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((text, out.status.code().unwrap_or(-1)))
}

#[test]
fn antigravity_tool_path_flags_are_enforced() -> Result<(), String> {
    let repo = temp_repo("path")?;
    let target = format!("{BRAIN}/{ID}/conversation.pb");
    let flags = ["--tool", "write_file", "--path", target.as_str()];
    let (out, code) = hook(&repo, "antigravity", &flags, None)?;
    // AGY JSON keeps exit 0 and denies in the payload.
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"deny\""), "{out}");
    assert!(out.contains("HG-BRONZE-READONLY"), "{out}");
    Ok(())
}

#[test]
fn antigravity_shell_command_flags_are_enforced() -> Result<(), String> {
    let repo = temp_repo("cmd")?;
    let cmd = format!("rm -rf {BRAIN}/{ID}/plan.md");
    let flags = ["--tool", "Bash", "--cmd", cmd.as_str()];
    let (out, code) = hook(&repo, "antigravity", &flags, None)?;
    // AGY JSON keeps exit 0 and denies in the payload.
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"deny\""), "{out}");
    assert!(out.contains("HG-BRONZE-READONLY"), "{out}");
    Ok(())
}

#[test]
fn antigravity_payload_still_allows_its_own_artifacts() -> Result<(), String> {
    let repo = temp_repo("own")?;
    let payload = serde_json::json!({
        "tool_name": "write_file",
        "toolCall": {"name": "write_file"},
        "tool_input": {"TargetFile": format!("{BRAIN}/{ID}/plan.md")}
    });
    let (out, code) = hook(&repo, "antigravity", &[], Some(&payload))?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"allow\"") || out.contains("allow"), "{out}");
    Ok(())
}

#[test]
fn antigravity_flags_do_not_hide_a_stdin_payload() -> Result<(), String> {
    let repo = temp_repo("merge")?;
    let payload = serde_json::json!({
        "toolCall": {"name": "write_file", "args": {"TargetFile": format!("{BRAIN}/{ID}/conversation.pb")}}
    });
    let (out, code) = hook(
        &repo,
        "antigravity",
        &["--tool", "write_file"],
        Some(&payload),
    )?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"deny\""), "{out}");
    assert!(out.contains("HG-BRONZE-READONLY"), "{out}");
    Ok(())
}

#[test]
fn multiedit_edits_array_is_checked() -> Result<(), String> {
    let repo = temp_repo("multiedit")?;
    let payload = serde_json::json!({
        "tool_name": "multiedit",
        "tool_input": {"edits": [
            {"filePath": "/tmp/ok.txt"},
            {"filePath": format!("{BRAIN}/{ID}/x.md")}
        ]}
    });
    let (out, code) = hook(&repo, "opencode", &[], Some(&payload))?;
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("HG-BRONZE-READONLY"), "{out}");
    Ok(())
}

#[test]
fn unified_diff_patch_paths_are_checked() -> Result<(), String> {
    let repo = temp_repo("patch")?;
    let diff = format!("--- /tmp/a\n+++ {BRAIN}/{ID}/x.md\n@@ -1 +1 @@\n-a\n+b\n");
    let payload = serde_json::json!({
        "tool_name": "patch",
        "tool_input": {"patchText": diff}
    });
    let (out, code) = hook(&repo, "opencode", &[], Some(&payload))?;
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("HG-BRONZE-READONLY"), "{out}");
    Ok(())
}

#[test]
fn path_flag_does_not_drop_payload_patch_paths() -> Result<(), String> {
    let repo = temp_repo("pathpatch")?;
    let patch = format!("*** Update File: /tmp/ok.txt\n*** Update File: {BRAIN}/{ID}/x.md\n");
    let payload = serde_json::json!({
        "tool_name": "apply_patch",
        "tool_input": {"patchText": patch}
    });
    let (out, code) = hook(&repo, "codex", &["--path", "/tmp/ok.txt"], Some(&payload))?;
    assert_eq!(code, 2, "{out}");
    assert!(
        out.contains("HG-BRONZE-READONLY") || out.contains("\"block\""),
        "{out}"
    );
    Ok(())
}

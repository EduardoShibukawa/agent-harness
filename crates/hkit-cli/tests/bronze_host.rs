//! Binary-level acceptance tests for host plumbing of the Bronze own-artifact allowance (SPEC-H40 AC-1).

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BRAIN: &str = "/Users/u/.gemini/antigravity-cli/brain";
const ID: &str = "0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";

fn run_git(repo: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", repo)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("spawn git {args:?}: {e:?}"))?;
    assert!(status.success(), "git {args:?} failed: {status:?}");
    Ok(())
}

fn temp_repo(tag: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("hkit-bronze-host-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("temp repo: {e:?}"))?;
    fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: bronzehost\nstacks: [rust]\n",
    )
    .map_err(|e| format!("harness.yaml: {e:?}"))?;
    run_git(&dir, &["init", "-q"])?;
    run_git(&dir, &["add", "harness.yaml"])?;
    run_git(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "init",
        ],
    )?;
    Ok(dir)
}

/// Run `hkit hook pre`; returns stdout+stderr concatenated and the exit code.
fn hook(
    repo: &Path,
    host: &str,
    extra: &[&str],
    payload: Option<&Value>,
) -> Result<(String, i32), String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .args(["hook", "pre", "--host", host, "--require-harness-yaml"])
        .arg("--repo")
        .arg(repo)
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn hkit hook pre: {e:?}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin handle")?;
    if let Some(p) = payload {
        let body = serde_json::to_vec(p).map_err(|e| format!("serialize payload: {e:?}"))?;
        stdin
            .write_all(&body)
            .map_err(|e| format!("write stdin: {e:?}"))?;
    }
    drop(stdin);
    let output = child
        .wait_with_output()
        .map_err(|e| format!("wait hkit hook pre: {e:?}"))?;
    let code = output.status.code().unwrap_or(-1);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok((text, code))
}

fn agy(repo: &Path, tool: &str, file: &str) -> Value {
    json!({
        "conversationId": "c1",
        "workspacePaths": [repo],
        "hookEventName": "PreToolUse",
        "toolCall": {"id": "t1", "name": tool, "args": {"TargetFile": format!("{BRAIN}/{ID}/{file}"), "CodeContent": "x"}}
    })
}

fn claude(repo: &Path) -> Value {
    json!({
        "session_id": "s1", "hook_event_name": "PreToolUse", "cwd": repo,
        "tool_name": "Write",
        "tool_input": {"file_path": format!("{BRAIN}/{ID}/plan.md"), "content": "x"}
    })
}

/// Run one case in a fresh temp repo and compare the Bronze verdict with `want_deny`.
fn check(
    tag: &str,
    host: &str,
    extra: &[&str],
    payload: impl FnOnce(&Path) -> Option<Value>,
    want_deny: bool,
) -> Result<(), String> {
    let repo = temp_repo(tag)?;
    let result = hook(&repo, host, extra, payload(&repo).as_ref());
    let _ = fs::remove_dir_all(&repo);
    let (text, _) = result?;
    let denied = text.contains("HG-BRONZE-READONLY");
    assert_eq!(denied, want_deny, "{tag}: {text}");
    Ok(())
}

#[test]
fn case1_agy_own_artifact_allowed_host_antigravity() -> Result<(), String> {
    let p = |r: &Path| Some(agy(r, "write_to_file", "plan.md"));
    check("c1a", "antigravity", &[], p, false)
}

#[test]
fn case1_agy_own_artifact_allowed_host_auto() -> Result<(), String> {
    let p = |r: &Path| Some(agy(r, "write_to_file", "plan.md"));
    check("c1b", "auto", &[], p, false)
}

#[test]
fn case2_agy_conversation_pb_denied() -> Result<(), String> {
    let p = |r: &Path| Some(agy(r, "write_to_file", "conversation.pb"));
    check("c2", "antigravity", &[], p, true)
}

#[test]
fn case3_agy_apply_patch_denied() -> Result<(), String> {
    let p = |r: &Path| Some(agy(r, "apply_patch", "plan.md"));
    check("c3", "antigravity", &[], p, true)
}

#[test]
fn case4_claude_payload_denied() -> Result<(), String> {
    check("c4a", "claude", &[], |r| Some(claude(r)), true)?;
    check("c4b", "auto", &[], |r| Some(claude(r)), true)
}

#[test]
fn case5_opencode_payload_denied() -> Result<(), String> {
    let p = |_: &Path| {
        Some(json!({
            "tool_name": "write", "session_id": "s1",
            "tool_input": {"filePath": format!("{BRAIN}/{ID}/plan.md")}
        }))
    };
    check("c5", "opencode", &[], p, true)
}

#[test]
fn case6_flag_path_follows_host() -> Result<(), String> {
    let path = format!("{BRAIN}/{ID}/plan.md");
    let flags = ["--tool", "write_file", "--path", path.as_str()];
    check("c6b", "claude", &flags, |_| None, true)?;
    check("c6a", "antigravity", &flags, |_| None, false)
}

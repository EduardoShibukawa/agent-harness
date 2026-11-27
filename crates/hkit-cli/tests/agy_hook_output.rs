//! Binary-level acceptance tests for the Antigravity hook output contract (SPEC-H17).

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
    let dir = std::env::temp_dir().join(format!("hkit-agy-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("temp repo: {e:?}"))?;
    fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: agyout\nstacks: [rust]\n",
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

fn hook(repo: &Path, phase: &str, payload: &Value) -> Result<(String, i32), String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .arg("hook")
        .arg(phase)
        .arg("--host")
        .arg("antigravity")
        .arg("--require-harness-yaml")
        .arg("--repo")
        .arg(repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn hkit hook {phase}: {e:?}"))?;
    let body = serde_json::to_vec(payload).map_err(|e| format!("serialize payload: {e:?}"))?;
    child
        .stdin
        .as_mut()
        .ok_or("no stdin handle")?
        .write_all(&body)
        .map_err(|e| format!("write stdin: {e:?}"))?;
    let output = child
        .wait_with_output()
        .map_err(|e| format!("wait hkit hook {phase}: {e:?}"))?;
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok((stdout, code))
}

fn agy_payload(repo: &Path, event: &str) -> Value {
    json!({
        "conversationId": "c1",
        "workspacePaths": [repo.display().to_string()],
        "hookEventName": event,
        "toolCall": {"id": "t1", "name": "run_command", "args": {"CommandLine": "ls"}},
    })
}

// SPEC-H17:AC-1
#[test]
fn agy_post_post_tool_use_prints_empty_object_and_records_event() -> Result<(), String> {
    let repo = temp_repo("post")?;
    let (stdout, code) = hook(&repo, "post", &agy_payload(&repo, "PostToolUse"))?;
    let events = repo.join(".storage/harness/hook_events.jsonl");
    let log = fs::read_to_string(&events).unwrap_or_default();
    let _ = fs::remove_dir_all(&repo);
    assert_eq!(stdout.trim(), "{}", "post PostToolUse stdout");
    assert_eq!(code, 0, "post PostToolUse exit code");
    assert!(
        log.lines().filter(|l| !l.trim().is_empty()).count() >= 1,
        "hook_events.jsonl missing a recorded event at {}",
        events.display()
    );
    Ok(())
}

#[test]
fn agy_post_session_start_prints_empty_object() -> Result<(), String> {
    let repo = temp_repo("session")?;
    let (stdout, code) = hook(&repo, "post", &agy_payload(&repo, "SessionStart"))?;
    let _ = fs::remove_dir_all(&repo);
    assert_eq!(stdout.trim(), "{}", "post SessionStart stdout");
    assert_eq!(code, 0, "post SessionStart exit code");
    Ok(())
}

#[test]
fn agy_pre_run_command_still_allows() -> Result<(), String> {
    let repo = temp_repo("pre")?;
    let (stdout, code) = hook(&repo, "pre", &agy_payload(&repo, "PreToolUse"))?;
    let _ = fs::remove_dir_all(&repo);
    assert_eq!(code, 0, "pre exit code");
    let parsed: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("pre stdout not JSON: {e}\n{stdout}"))?;
    assert_eq!(parsed, json!({"decision": "allow"}), "pre stdout");
    Ok(())
}

#[test]
fn agy_stop_on_clean_tree_allows() -> Result<(), String> {
    let repo = temp_repo("stop")?;
    let payload = json!({
        "conversationId": "c1",
        "workspacePaths": [repo.display().to_string()],
        "hookEventName": "Stop",
        "terminationReason": "NO_TOOL_CALL",
        "fullyIdle": true,
        "continuationActive": false,
    });
    let (stdout, code) = hook(&repo, "stop", &payload)?;
    let _ = fs::remove_dir_all(&repo);
    assert_eq!(code, 0, "stop exit code");
    let parsed: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("stop stdout not JSON: {e}\n{stdout}"))?;
    assert_eq!(parsed, json!({"decision": "allow"}), "stop stdout");
    Ok(())
}

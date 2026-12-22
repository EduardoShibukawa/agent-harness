use super::*;
use crate::run_cmd_in;
use hkit_core::{normalize_hook_payload, should_agy_stop_continue, HookState, PreToolInput};
use std::fs;

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-hook-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _ = run_cmd_in(&dir, "git", &["init", "-q"]);
    let _ = run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
    let _ = run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: agy-dogfood\nprotected_paths:\n  - data/\n",
    );
    let _ = fs::write(dir.join("README.md"), "seed\n");
    let _ = run_cmd_in(&dir, "git", &["add", "."]);
    let _ = run_cmd_in(&dir, "git", &["commit", "-q", "-m", "seed"]);
    dir
}

fn read_state(dir: &Path, session: &str) -> HookState {
    let raw =
        fs::read_to_string(crate::hook_state::hook_state_path(dir, session)).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

fn agy_payload(cwd: &Path, tool: &str, path: &str) -> Value {
    json!({"hookEventName": "PreToolUse", "cwd": cwd.to_string_lossy(),
        "toolCall": {"name": tool, "args": {"Path": path}}})
}

fn pre(payload: &Value, host: HookHost) -> u8 {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let repo = Path::new(".");
    dispatch_pre((None, None, None), repo, host, true, Some(payload))
}

fn config_repo(tag: &str, config: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-hook-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("harness.yaml"), config);
    dir
}

fn cli_input(tool: &str, cmd: Option<&str>, path: Option<&str>) -> PreToolInput {
    PreToolInput {
        tool_name: tool.to_string(),
        command: cmd.map(str::to_string),
        target_path: path.map(str::to_string),
        target_paths: Vec::new(),
        protected_paths: Vec::new(),
        host: None,
    }
}

#[test]
fn test_agy_pre_denies_protected_write_records_deny_and_allows_read() {
    let dir = temp_repo("agy-pre");
    let write = agy_payload(&dir, "write_file", "data/bronze.csv");
    assert_eq!(pre(&write, HookHost::Auto), 0, "AGY must always exit 0");
    let state = read_state(&dir, "default");
    assert_eq!((state.total_denies, state.recent_denies), (1, 1));
    assert_eq!(
        agy_json(&evaluate_pre(agy_pre_input(Some(&write)), &dir).0, "deny")["decision"],
        "deny"
    );

    let read = agy_payload(&dir, "read_file", "data/bronze.csv");
    assert_eq!(pre(&read, HookHost::Auto), 0);
    assert_eq!(
        agy_json(&evaluate_pre(agy_pre_input(Some(&read)), &dir).0, "deny")["decision"],
        "allow"
    );
    assert_eq!(
        read_state(&dir, "default").total_denies,
        1,
        "read must not deny"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_agy_stop_continuation_only_for_no_tool_call_dirty_non_continuation() {
    assert!(!should_agy_stop_continue("NO_TOOL_CALL", true, true));
    assert!(!should_agy_stop_continue("USER_CANCELED", false, true));
    assert!(!should_agy_stop_continue("NO_TOOL_CALL", false, false));
    assert!(should_agy_stop_continue("NO_TOOL_CALL", false, true));

    let dir = temp_repo("agy-stop");
    let decide = |reason: &str, active: bool| {
        let ev = json!({"terminationReason": reason, "continuationActive": active});
        agy_stop_decision(
            &dir,
            Some(&normalize_hook_payload(&ev)),
            Some(&ev),
            3600,
            &Default::default(),
        )
        .0
    };
    assert_eq!(decide("NO_TOOL_CALL", false).decision, Decision::Allow);
    let _ = fs::write(dir.join("dirgy.txt"), "uncommitted\n");
    assert_eq!(decide("NO_TOOL_CALL", true).decision, Decision::Allow);
    assert_eq!(decide("USER_CANCELED", false).decision, Decision::Allow);
    let dirty = decide("NO_TOOL_CALL", false);
    assert_eq!(dirty.decision, Decision::Deny);
    let out = agy_json(&dirty, "continue");
    assert_eq!(out["decision"], "continue");
    assert!(out["reason"].as_str().is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_opencode_filepath_is_recognized_by_pre_and_post_jit() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("opencode-filepath");
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/mod.rs"), "pub fn alpha() -> u8 { 1 }\n");

    let pre_blocked = json!({
        "tool_name": "edit",
        "tool_input": {"filePath": dir.join("data/bronze.csv").display().to_string()}
    });
    assert_eq!(
        evaluate_pre(agy_pre_input(Some(&pre_blocked)), &dir)
            .0
            .decision,
        Decision::Deny,
        "OpenCode camelCase filePath must be enforced by HG-BRONZE-READONLY"
    );

    let post_payload = json!({
        "tool_name": "edit",
        "tool_input": {"filePath": "src/mod.rs"},
        "error": null
    });
    assert_eq!(
        dispatch_post(
            None,
            true,
            &dir,
            HookHost::Standard,
            false,
            Some(&post_payload)
        ),
        0
    );
    let jit = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
    assert!(
        jit.contains("src/mod.rs"),
        "jit_context must record filePath"
    );
    assert!(
        jit.contains("pub fn alpha"),
        "jit_context must extract symbols"
    );
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(
        events.contains(r#""tool_name":"edit""#),
        "hook_events must capture OpenCode tool_name: {events}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_payload_preview_allowlist_redacts_secrets() {
    // Build credential-shaped tokens at runtime: literal secrets in source
    // would trip the verify layer's own leak detector.
    let token_a = ["ghp", "1234567890abcdef"].join("_");
    let token_b = ["sk", "abcdef1234567890"].join("-");
    let command = format!("echo SERVICE_TOKEN={token_a} && echo {token_b}");
    let payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "s-preview",
        "tool_name": "Bash",
        "tool_input": {"command": command},
        "tool_response": {"content": "private source text"},
        "content": "private source text",
        "output": "private source text"
    });
    let preview = payload_preview(Some(&payload)).unwrap_or_default();
    for allowed in ["tool_name", "session_id", "event", "redacted_cmd"] {
        assert!(preview.contains(allowed), "missing {allowed}: {preview}");
    }
    assert!(preview.contains("[REDACTED]"), "{preview}");
    for forbidden in ["tool_response", "content", "output", &token_a, &token_b] {
        assert!(
            !preview.contains(forbidden),
            "leaked {forbidden}: {preview}"
        );
    }
}

#[test]
fn test_compaction_post_resets_only_loop_guard() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("compact");
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn alpha() -> u8 { 1 }\n");
    let session = "s-compact";
    crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
        let guard = store.session_mut(session);
        hkit_core::loop_guard::ensure_day(
            guard,
            &chrono::Utc::now().format("%Y-%m-%d").to_string(),
        );
        let sig = hkit_core::loop_guard::ReadSignature::new("read", "src/a.rs", None, None, None);
        let _ = hkit_core::loop_guard::record_read_with_cycle(guard, &sig, true);
    });
    let before = crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
        store
            .session_mut(session)
            .file_read_counts
            .get("src/a.rs")
            .copied()
            .unwrap_or(0)
    });
    assert!(before > 0, "seed read must be recorded");

    let payload = json!({"hook_event_name": "PostCompact", "session_id": session});
    assert_eq!(
        dispatch_post(None, true, &dir, HookHost::Standard, false, Some(&payload)),
        0
    );
    assert!(
        !crate::hook_state::hook_state_path(&dir, session).exists(),
        "compaction must not touch the circuit breaker"
    );
    assert!(
        !crate::state_store::session_dir(&dir, session)
            .join("hints.json")
            .exists(),
        "compaction must not claim hints"
    );
    let after = crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
        store
            .session_mut(session)
            .file_read_counts
            .get("src/a.rs")
            .copied()
            .unwrap_or(0)
    });
    assert_eq!(after, 0, "compaction must reset the session loop guard");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_breaker_is_session_scoped() {
    let dir = temp_repo("breaker-scope");
    crate::hook_state::record_deny(&dir, "s1");
    assert_eq!(read_state(&dir, "s1").total_denies, 1);
    assert_eq!(read_state(&dir, "s2").total_denies, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_stop_render_honors_host_schemas() {
    let unsatisfied = HookDecision {
        decision: Decision::Allow,
        exit_code: 0,
        rule_id: "HG-STOP-UNSATISFIED".to_string(),
        reason: "stop gate retry cap exhausted".to_string(),
        remediation: None,
    };
    let (claude, code) = crate::hook_state::stop_render(&unsatisfied, HostKind::Claude);
    assert_eq!(code, 0);
    let claude = claude.unwrap_or_default();
    assert!(claude["systemMessage"]
        .as_str()
        .unwrap_or_default()
        .contains("HG-STOP-UNSATISFIED"));
    assert!(claude.get("hookSpecificOutput").is_none());

    let (codex, code) = crate::hook_state::stop_render(&unsatisfied, HostKind::Codex);
    assert_eq!(code, 0);
    let codex = codex.unwrap_or_default();
    assert_eq!(codex["continue"], true);
    assert!(codex["systemMessage"].is_string());
    assert!(codex.get("rule_id").is_none() && codex.get("exit_code").is_none());

    let deny = HookDecision::deny("HG-STOP-NO-RECEIPT", "no receipt", "fix");
    let (claude_deny, code) = crate::hook_state::stop_render(&deny, HostKind::Claude);
    assert_eq!(code, 2);
    assert!(claude_deny.is_none());
    let (codex_deny, code) = crate::hook_state::stop_render(&deny, HostKind::Codex);
    assert_eq!(code, 2);
    assert_eq!(codex_deny.unwrap_or_default()["decision"], "block");

    let allow = HookDecision::allow("HG-STOP-OK", "ok");
    assert_eq!(
        crate::hook_state::stop_render(&allow, HostKind::Codex)
            .0
            .unwrap_or_default(),
        json!({})
    );
}

// SPEC-H08:AC-1 — an invalid config still runs Bronze/secret/sleep checks, then a closed recovery allowlist.
#[test]
fn test_config_error_recovery_allowlist() {
    let dir = config_repo(
        "cfg-invalid",
        "version: 1\nproject_name: dogfood\nfuture_key: 1\n",
    );
    let bash = |cmd: &str| evaluate_pre(cli_input("Bash", Some(cmd), None), &dir).0;

    let read = evaluate_pre(cli_input("Read", None, Some("README.md")), &dir).0;
    assert_eq!(read.rule_id, "HG-CONFIG-RECOVERY", "{}", read.reason);
    assert_eq!(read.decision, Decision::Allow);
    for cmd in [
        "git status",
        "git diff",
        "cargo build",
        "cargo fmt --all -- --check",
        "hkit doctor --repo .",
    ] {
        let d = bash(cmd);
        assert_eq!(d.rule_id, "HG-CONFIG-RECOVERY", "{cmd}: {}", d.reason);
        assert_eq!(d.decision, Decision::Allow, "{cmd}");
    }

    for cmd in [
        "git diff --output=x",
        "cargo fmt",
        "cargo build --config build.rustc-wrapper=/tmp/x",
        "/tmp/fake/hkit doctor",
        "git status && touch x",
    ] {
        let d = bash(cmd);
        assert_eq!(d.rule_id, "HG-CONFIG-INVALID", "{cmd}: {}", d.reason);
        assert_eq!(d.decision, Decision::Deny, "{cmd}");
        assert!(
            d.remediation.as_deref().is_some_and(|hint| {
                hint.contains("hkit doctor --repo .")
                    && hint.contains("cargo build --release -p hkit-cli")
            }),
            "{cmd}: {:?}",
            d.remediation
        );
    }
    let write = evaluate_pre(cli_input("Write", None, Some("src/main.rs")), &dir).0;
    assert_eq!(write.rule_id, "HG-CONFIG-INVALID", "{}", write.reason);

    // Bronze deny runs before the recovery allowlist even when the config is invalid.
    let bronze = evaluate_pre(
        cli_input("Write", None, Some("/Users/u/.claude/projects/p/s.jsonl")),
        &dir,
    )
    .0;
    assert_eq!(bronze.rule_id, "HG-BRONZE-READONLY", "{}", bronze.reason);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-3 — a configured `.claude/projects` path still carves out memory notes only.
#[test]
fn test_configured_protected_path_memory_carveout() {
    let dir = config_repo(
        "cfg-memory",
        "version: 1\nproject_name: dogfood\nprotected_paths:\n  - .claude/projects\n",
    );
    let memory = "/Users/u/.claude/projects/p/memory/note.md";
    let transcript = "/Users/u/.claude/projects/p/s.jsonl";

    let note = evaluate_pre(cli_input("Write", None, Some(memory)), &dir).0;
    assert_eq!(note.decision, Decision::Allow, "{}", note.reason);

    let trans = evaluate_pre(cli_input("Write", None, Some(transcript)), &dir).0;
    assert_eq!(trans.rule_id, "HG-BRONZE-READONLY", "{}", trans.reason);

    let rm = evaluate_pre(cli_input("Bash", Some(&format!("rm {memory}")), None), &dir).0;
    assert_eq!(rm.rule_id, "HG-BRONZE-READONLY", "{}", rm.reason);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H15:AC-3
#[test]
fn worker_events_copied_before_worktree_removal() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let parent = std::env::temp_dir().join(format!("hkit-wt-parent-{}", std::process::id()));
    let child = std::env::temp_dir().join(format!("hkit-wt-child-{}", std::process::id()));
    let _ = fs::remove_dir_all(&parent);
    let _ = fs::remove_dir_all(&child);
    let _ = fs::create_dir_all(&parent);
    let _ = fs::create_dir_all(child.join(".storage/harness"));
    let _ = fs::write(
        parent.join("harness.yaml"),
        "version: 1\nproject_name: wt\n",
    );
    let known = "{\"rule_id\":\"HG-TEST\",\"phase\":\"pre\"}\n";
    let source = child.join(".storage/harness/hook_events.jsonl");
    let _ = fs::write(&source, known);
    let name = child
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("child");
    let dest = parent
        .join(".storage/harness/worker_events")
        .join(format!("{name}.jsonl"));
    let bash = |cmd: &str| {
        json!({
            "hook_event_name": "PreToolUse",
            "session_id": "s-wt",
            "cwd": parent.to_string_lossy(),
            "tool_name": "Bash",
            "tool_input": {"command": cmd}
        })
    };
    let removal = format!(
        "orca worktree rm --worktree path:{} --force",
        child.display()
    );
    let payload = bash(&removal);
    assert_eq!(
        dispatch_pre(
            (None, None, None),
            &parent,
            HookHost::Claude,
            true,
            Some(&payload)
        ),
        0
    );
    assert_eq!(fs::read_to_string(&dest).unwrap_or_default(), known);

    let _ = fs::remove_file(&dest);
    let named = format!("orca worktree rm --worktree name:{name} --force");
    let payload = bash(&named);
    assert_eq!(
        dispatch_pre(
            (None, None, None),
            &parent,
            HookHost::Claude,
            true,
            Some(&payload)
        ),
        2
    );
    assert!(!dest.exists(), "name: selector must not copy events");

    let _ = fs::remove_file(&source);
    let payload = bash(&removal);
    assert_eq!(
        dispatch_pre(
            (None, None, None),
            &parent,
            HookHost::Claude,
            true,
            Some(&payload)
        ),
        0
    );
    assert!(!dest.exists(), "missing source must not copy events");

    let _ = fs::write(&source, known);
    let chained = format!("{removal} && git commit -n -m x");
    let payload = bash(&chained);
    assert_eq!(
        dispatch_pre(
            (None, None, None),
            &parent,
            HookHost::Claude,
            true,
            Some(&payload)
        ),
        2
    );
    assert!(!dest.exists(), "denied command must not copy events");

    let _ = fs::remove_dir_all(&parent);
    let _ = fs::remove_dir_all(&child);
}

// SPEC-H16:AC-4
#[test]
fn agy_pre_invocation_advisory() -> Result<(), String> {
    assert_eq!(
        agy_invocation_output(Some("x")),
        json!({"injectSteps":[{"systemMessage":{"systemMessage":"x","metadata":{"user_markdown":"x"}}}]})
    );
    assert_eq!(agy_invocation_output(None), json!({}));

    let cfg =
        "version: 1\nproject_name: agy-pre\ncontext_budget:\n  tokens: 1000\n  warn_at: [0.5]\n";
    let dir = config_repo("agy-pre-inv", cfg);
    let outside = std::env::temp_dir().join(format!("hkit-agy-tx-{}", std::process::id()));
    fs::create_dir_all(&outside).map_err(|e| e.to_string())?;
    let transcript = outside.join("transcript.jsonl");
    let planner = r#"{"type":"PLANNER_RESPONSE","input_tokens":400,"cache_read_tokens":200}"#;
    fs::write(&transcript, format!("{planner}\n")).map_err(|e| e.to_string())?;
    let before = fs::read(&transcript).map_err(|e| e.to_string())?;

    let payload = json!({
        "hookEventName": "PreInvocation",
        "conversationId": "agy-pre-inv",
        "transcriptPath": transcript.to_string_lossy(),
        "cwd": dir.to_string_lossy()
    });
    let run = || {
        dispatch_post(
            None,
            true,
            &dir,
            HookHost::Antigravity,
            false,
            Some(&payload),
        )
    };
    let warned = || {
        crate::loop_guard_state::with_session_store(&dir, "agy-pre-inv", false, |store| {
            store.session_mut("agy-pre-inv").context_warned
        })
    };
    assert_eq!(run(), 0);
    assert_eq!(warned(), 1, "first crossing consumes a level");
    assert_eq!(run(), 0);
    assert_eq!(warned(), 1, "second call must not consume another level");

    let no_transcript = json!({"hookEventName": "PreInvocation", "conversationId": "agy-pre-inv"});
    assert_eq!(
        dispatch_post(
            None,
            true,
            &dir,
            HookHost::Antigravity,
            false,
            Some(&no_transcript)
        ),
        0
    );
    assert_eq!(fs::read(&transcript).map_err(|e| e.to_string())?, before);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
    Ok(())
}

// SPEC-H16:AC-5
#[test]
fn claude_stop_owner_context() -> Result<(), String> {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = temp_repo("stop-owner");
    let cfg =
        "version: 1\nproject_name: stop-owner\ncontext_budget:\n  tokens: 1000\n  warn_at: [0.5]\n";
    fs::write(dir.join("harness.yaml"), cfg).map_err(|e| e.to_string())?;
    fs::write(dir.join(".gitignore"), ".storage/\n").map_err(|e| e.to_string())?;
    let (ok, out) = run_cmd_in(&dir, "git", &["add", "."]);
    assert!(ok, "git add failed: {out}");
    let (ok, out) = run_cmd_in(&dir, "git", &["commit", "-q", "-m", "budget"]);
    assert!(ok, "git commit failed: {out}");

    // The transcript lives outside the repo so the Stop gate sees a clean tree.
    let outside = std::env::temp_dir().join(format!("hkit-stop-tx-{}", std::process::id()));
    fs::create_dir_all(&outside).map_err(|e| e.to_string())?;
    let transcript = outside.join("transcript.jsonl");
    let assistant = r#"{"type":"assistant","message":{"model":"claude-opus-4","usage":{"input_tokens":600,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#;
    fs::write(&transcript, format!("{assistant}\n")).map_err(|e| e.to_string())?;
    let before = fs::read(&transcript).map_err(|e| e.to_string())?;
    let payload = json!({
        "hook_event_name": "Stop",
        "session_id": "stop-owner",
        "transcript_path": transcript.to_string_lossy()
    });
    let shown = |session: &str| -> u8 {
        crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
            store.session_mut(session).context_shown
        })
    };
    let warned = |session: &str| -> u8 {
        crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
            store.session_mut(session).context_warned
        })
    };
    let stop = || dispatch_stop(&dir, 3600, HookHost::Claude, false, None, Some(&payload));

    assert_eq!(
        stop(),
        0,
        "clean tree with a crossing prints the owner line"
    );
    assert_eq!(shown("stop-owner"), 1, "owner level crosses 0 -> 1");
    assert_eq!(
        warned("stop-owner"),
        0,
        "owner level is separate from agent"
    );
    assert_eq!(stop(), 0);
    assert_eq!(
        shown("stop-owner"),
        1,
        "repeat must not consume another level"
    );
    assert_eq!(warned("stop-owner"), 0);

    fs::write(dir.join("dirty.txt"), "uncommitted\n").map_err(|e| e.to_string())?;
    assert_eq!(stop(), 2, "a deny keeps exit 2");
    assert_eq!(
        shown("stop-owner"),
        1,
        "deny must not consume an owner level"
    );
    fs::remove_file(dir.join("dirty.txt")).map_err(|e| e.to_string())?;

    let codex = json!({
        "hook_event_name": "Stop",
        "session_id": "stop-codex",
        "transcript_path": transcript.to_string_lossy()
    });
    assert_eq!(
        dispatch_stop(&dir, 3600, HookHost::Codex, false, None, Some(&codex)),
        0
    );
    assert_eq!(
        shown("stop-codex"),
        0,
        "other hosts never consume an owner level"
    );

    crate::loop_guard_state::with_session_store(&dir, "stop-owner", false, |store| {
        hkit_core::loop_guard::reset_session(store.session_mut("stop-owner"));
    });
    assert_eq!(
        shown("stop-owner"),
        0,
        "compaction reset clears the owner level"
    );

    assert_eq!(fs::read(&transcript).map_err(|e| e.to_string())?, before);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
    Ok(())
}

fn compact_stdout(repo: &Path, host: HookHost, payload: &Value) -> String {
    compact_stdout_with_ok(repo, host, payload, true)
}

fn compact_stdout_with_ok(repo: &Path, host: HookHost, payload: &Value, ok: bool) -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    let host_id = match host {
        HookHost::Claude => "claude",
        HookHost::Codex => "codex",
        HookHost::Antigravity => "antigravity",
        _ => "standard",
    };
    let done = std::process::Command::new(exe)
        .arg("capsule_stdout_child")
        .arg("--nocapture")
        .env("HKIT_CAPSULE_CHILD", "1")
        .env("HKIT_CAPSULE_REPO", repo.as_os_str())
        .env("HKIT_CAPSULE_HOST", host_id)
        .env("HKIT_CAPSULE_PAYLOAD", payload.to_string())
        .env("HKIT_CAPSULE_OK", if ok { "1" } else { "0" })
        .output()
        .ok();
    done.map(|out| String::from_utf8_lossy(&out.stdout).to_string())
        .unwrap_or_default()
}

fn compact_doc(repo: &Path, host: HookHost, payload: &Value) -> Value {
    let out = compact_stdout(repo, host, payload);
    let line = out
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_default()
}

#[test]
fn capsule_stdout_child() {
    if std::env::var("HKIT_CAPSULE_CHILD").as_deref() != Ok("1") {
        return;
    }
    let repo = PathBuf::from(std::env::var("HKIT_CAPSULE_REPO").unwrap_or_default());
    let payload: Value =
        serde_json::from_str(&std::env::var("HKIT_CAPSULE_PAYLOAD").unwrap_or_default())
            .unwrap_or_default();
    let host = match std::env::var("HKIT_CAPSULE_HOST").as_deref() {
        Ok("claude") => HookHost::Claude,
        Ok("codex") => HookHost::Codex,
        Ok("antigravity") => HookHost::Antigravity,
        _ => HookHost::Standard,
    };
    let ok = std::env::var("HKIT_CAPSULE_OK").as_deref() != Ok("0");
    let _ = dispatch_post(None, ok, &repo, host, false, Some(&payload));
}

fn post_failure_stdout(repo: &Path, host: HookHost, payload: &Value) -> String {
    compact_stdout_with_ok(repo, host, payload, false)
}

// SPEC-H34:AC-3
#[test]
fn test_post_compact_capsule_standard_emits_dom_ground_truth() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("capsule-standard");
    let _ = fs::create_dir_all(dir.join("web"));
    let _ = fs::write(
        dir.join("index.html"),
        "<button class=\"btn primary\" data-testid=\"new-task\">New</button>\n",
    );
    let _ = fs::write(
        dir.join("web/views.js"),
        "document.getElementById(\"new-task\").addEventListener('click', handler);\n",
    );
    let payload = json!({"event": "session.compacted", "session_id": "s-cap"});
    let doc = compact_doc(&dir, HookHost::Standard, &payload);
    assert_eq!(
        doc["hookSpecificOutput"]["hookEventName"].as_str(),
        Some("PostToolUse")
    );
    let ctx = doc["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or_default();
    for needle in [
        "POST-COMPACT CAPSULE",
        "dom-missing-id",
        "#new-task",
        "new-task",
    ] {
        assert!(ctx.contains(needle), "missing {needle}: {ctx}");
    }
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.contains("HG-POST-COMPACT"), "{events}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H34:AC-4
#[test]
fn test_post_compact_host_output_contract() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("capsule-hosts");
    let agy = json!({"hookEventName": "PostCompact", "conversationId": "s-agy"});
    let codex = json!({"hook_event_name": "PostCompact", "session_id": "s-codex", "turn_id": "t"});
    let claude = json!({"hook_event_name": "PostCompact", "session_id": "s-claude"});
    assert_eq!(compact_doc(&dir, HookHost::Antigravity, &agy), json!({}));
    assert_eq!(compact_doc(&dir, HookHost::Codex, &codex), json!({}));
    assert_eq!(compact_doc(&dir, HookHost::Claude, &claude), json!({}));
    let start = json!({
        "hook_event_name": "SessionStart",
        "source": "compact",
        "session_id": "s-claude"
    });
    let doc = compact_doc(&dir, HookHost::Claude, &start);
    assert_eq!(
        doc["hookSpecificOutput"]["hookEventName"].as_str(),
        Some("SessionStart")
    );
    let ctx = doc["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or_default();
    assert!(ctx.contains("POST-COMPACT CAPSULE"), "{ctx}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H34:AC-3
#[test]
fn test_shell_post_refreshes_jit_from_mutated_path() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("capsule-shell");
    let _ = fs::write(dir.join("app.js"), "window.ready = true;\n");
    let payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "s-shell",
        "tool_name": "Bash",
        "tool_input": {"command": "cat > app.js <<'EOF'\nwindow.ready = true;\nEOF"}
    });
    assert_eq!(
        dispatch_post(None, true, &dir, HookHost::Standard, false, Some(&payload)),
        0
    );
    let jit = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
    assert!(
        jit.contains("app.js"),
        "jit_context must record mutated shell path: {jit}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H38:AC-2 — anti_loop pre gates honour deny/shadow/off at their source.
#[test]
fn ac2_anti_loop_pre_gates_honour_modes() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let dir = config_repo(
        "ac2-shadow",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: shadow\n",
    );
    let session = "s-ac2";
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "session_id": session,
        "cwd": dir.to_string_lossy(),
        "tool_name": "write",
        "tool_input": {"filePath": "src/a.rs", "content": "x"}
    });
    let real = crate::state_store::session_dir(&dir, session).join("loop_guard.json");
    let before = std::fs::read(&real).ok();
    let c1 = dispatch_pre(
        (None, None, None),
        &dir,
        HookHost::Claude,
        true,
        Some(&payload),
    );
    let c2 = dispatch_pre(
        (None, None, None),
        &dir,
        HookHost::Claude,
        true,
        Some(&payload),
    );
    let c3 = dispatch_pre(
        (None, None, None),
        &dir,
        HookHost::Claude,
        true,
        Some(&payload),
    );
    assert_eq!((c1, c2, c3), (0, 0, 0));
    assert_eq!(std::fs::read(&real).ok(), before);
    let shard = crate::state_store::session_dir(&dir, session);
    let shadow = dir
        .join(".storage/harness/shadow")
        .join(shard.file_name().unwrap_or_default())
        .join("loop_guard.json");
    assert!(shadow.exists());
    let events =
        std::fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.contains("\"rule_id\":\"HG-LOOP-WRITE-3X\""));
    assert!(events.contains("\"decision\":\"allow\""));
    assert!(events.contains("\"shadow_of\":\"deny\""));
    assert_eq!(read_state(&dir, session).total_denies, 0);

    let off = config_repo(
        "ac2-off",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: off\n",
    );
    let poff = json!({
        "hook_event_name": "PreToolUse",
        "session_id": session,
        "cwd": off.to_string_lossy(),
        "tool_name": "write",
        "tool_input": {"filePath": "src/a.rs", "content": "x"}
    });
    for _ in 0..3 {
        let _ = dispatch_pre(
            (None, None, None),
            &off,
            HookHost::Claude,
            true,
            Some(&poff),
        );
    }
    let eoff =
        std::fs::read_to_string(off.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(!eoff.contains("HG-LOOP-WRITE-3X"));
    let shoff = off.join(".storage/harness/shadow");
    assert!(!shoff.exists());

    let deny = config_repo("ac2-deny", "version: 1\nproject_name: t\n");
    let pdeny = json!({
        "hook_event_name": "PreToolUse",
        "session_id": session,
        "cwd": deny.to_string_lossy(),
        "tool_name": "write",
        "tool_input": {"filePath": "src/a.rs", "content": "x"}
    });
    let d1 = dispatch_pre(
        (None, None, None),
        &deny,
        HookHost::Claude,
        true,
        Some(&pdeny),
    );
    let d2 = dispatch_pre(
        (None, None, None),
        &deny,
        HookHost::Claude,
        true,
        Some(&pdeny),
    );
    let d3 = dispatch_pre(
        (None, None, None),
        &deny,
        HookHost::Claude,
        true,
        Some(&pdeny),
    );
    assert_eq!(d3, 2);

    std::env::set_var("ORCA_TERMINAL_HANDLE", "structworker_ac2");
    let hl = config_repo(
        "ac2-hl",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: shadow\n",
    );
    let phl = json!({
        "hook_event_name": "PreToolUse",
        "session_id": session,
        "cwd": hl.to_string_lossy(),
        "tool_name": "AskUserQuestion",
        "tool_input": {"question": "hi"}
    });
    let code = dispatch_pre((None, None, None), &hl, HookHost::Claude, true, Some(&phl));
    assert_eq!(code, 0);
    let ehl =
        std::fs::read_to_string(hl.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(ehl.contains("HG-HEADLESS-NO-QUESTION"));
    assert!(ehl.contains("\"shadow_of\":\"deny\""));
    std::env::remove_var("ORCA_TERMINAL_HANDLE");
    let _ = (dir, off, deny, hl, c1, c2, c3, d1, d2);
}

// SPEC-H38:AC-2 — `pre_receipt_gate` still runs after a shadowed pre gate.
#[test]
fn ac2_receipt_gate_after_shadowed_pre_gate() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let dir = temp_repo("ac2-receipt");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: t\nprotected_paths:\n  - data/\nfeatures:\n  anti_loop: shadow\n  completion_proof: deny\n",
    );
    let _ = fs::write(dir.join("README.md"), "changed\n");
    let cmd = "while true; do sleep 5; done; git commit -m x".to_string();
    let code = dispatch_pre(
        (Some(cmd), Some("Bash".into()), None),
        &dir,
        HookHost::Claude,
        true,
        None,
    );
    assert_eq!(code, 2);
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.contains("HG-NO-SLEEP-POLL"));

    let dir2 = temp_repo("ac2-shadow-receipt");
    let _ = fs::write(
        dir2.join("harness.yaml"),
        "version: 1\nproject_name: t\nprotected_paths:\n  - data/\nfeatures:\n  completion_proof: shadow\n",
    );
    let _ = fs::write(dir2.join("README.md"), "changed\n");
    std::env::set_var("HKIT_AUTO_VERIFY", "1");
    let code = dispatch_pre(
        (
            Some("orca orchestration send --type worker_done --outcome succeeded --body x".into()),
            Some("Bash".into()),
            None,
        ),
        &dir2,
        HookHost::Claude,
        true,
        None,
    );
    std::env::remove_var("HKIT_AUTO_VERIFY");
    assert_eq!(code, 0);
    let events =
        fs::read_to_string(dir2.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.lines().any(|l| {
        l.contains("HG-DONE-NO-RECEIPT")
            && l.contains("\"decision\":\"allow\"")
            && l.contains("\"shadow_of\":\"deny\"")
            && l.contains("\"shadow_basis\":\"receipt_only\"")
    }));
    assert!(!dir2.join(".storage/receipts/end-gate.log").exists());

    let dir3 = temp_repo("ac2-tampered");
    let _ = fs::write(
        dir3.join("harness.yaml"),
        "version: 1\nproject_name: t\nprotected_paths:\n  - data/\nfeatures:\n  completion_proof: off\n",
    );
    let _ = fs::write(dir3.join("README.md"), "changed\n");
    let _ = fs::create_dir_all(dir3.join(".storage/receipts"));
    let _ = fs::write(
        dir3.join(".storage/receipts/latest.json"),
        r#"{"receipt_id":"r","git_sha":"abc","working_tree_hash":"blake3:tree","receipt_hash":"blake3:wrong","verdict":"PASS","tests_run":1,"tests_passed":1,"tests_failed":0,"stacks_checked":[],"layers_checked":[],"ratchet_status":"PASS","timestamp_utc":"x","epoch_secs":1000,"command":"hkit verify --diff","summary":"x"}"#,
    );
    let code = dispatch_pre(
        (Some("git commit -m x".into()), Some("Bash".into()), None),
        &dir3,
        HookHost::Claude,
        true,
        None,
    );
    assert_eq!(code, 2);
    let _ = (dir, dir2, dir3);
}

#[test]
fn ac2_all_toggleable_groups_off_safety_still_denies() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let dir = temp_repo("ac2-all-off");
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: t\nprotected_paths:\n  - data/\nfeatures:\n  context_economy: off\n  anti_loop: off\n  completion_proof: off\n  sdlc_discipline: off\n  code_quality: off\n",
    );
    let _ = fs::write(dir.join("README.md"), "changed\n");
    let _ = fs::create_dir_all(dir.join(".storage/receipts"));
    let _ = fs::write(
        dir.join(".storage/receipts/latest.json"),
        r#"{"receipt_id":"r","git_sha":"abc","working_tree_hash":"blake3:tree","receipt_hash":"blake3:wrong","verdict":"PASS","tests_run":1,"tests_passed":1,"tests_failed":0,"stacks_checked":[],"layers_checked":[],"ratchet_status":"PASS","timestamp_utc":"x","epoch_secs":1000,"command":"hkit verify --diff","summary":"x"}"#,
    );
    let code = dispatch_pre(
        (Some("git commit -m x".into()), Some("Bash".into()), None),
        &dir,
        HookHost::Claude,
        true,
        None,
    );
    assert_eq!(code, 2);
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.contains("HG-COMMIT-TAMPERED-RECEIPT"));
    let _ = dir;
}

// SPEC-H38:AC-3 — post anti_loop advisories follow their group mode.
#[test]
fn spec_h38_t03a_post_anti_loop_modes() {
    let dir = config_repo(
        "t03a-sh",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: shadow\n",
    );
    let session = "s1";
    let payload = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "x"}, "exit_code": 1, "error": "same error"});
    let real = crate::hook_state::hook_state_path(&dir, session);
    let before = fs::read(&real).ok();
    for _ in 0..3 {
        assert_eq!(
            dispatch_post(None, false, &dir, HookHost::Standard, true, Some(&payload)),
            0
        );
    }
    assert_eq!(fs::read(&real).ok(), before);
    let shard = crate::state_store::session_dir(&dir, session);
    let shadow = dir
        .join(".storage/harness/shadow")
        .join(shard.file_name().unwrap_or_default())
        .join("hook_state.json");
    assert!(shadow.exists());
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(events.lines().any(|l| l.contains("HG-CIRCUIT-BREAKER-3X")
        && l.contains("\"decision\":\"allow\"")
        && l.contains("\"shadow_of\":\"deny\"")));

    let off = config_repo(
        "t03a-off",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: off\n",
    );
    let poff = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "x"}, "exit_code": 1, "error": "same error"});
    for _ in 0..3 {
        let _ = dispatch_post(None, false, &off, HookHost::Standard, true, Some(&poff));
    }
    let eoff =
        fs::read_to_string(off.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(!eoff.contains("HG-CIRCUIT-BREAKER-3X"));
    assert!(!eoff.contains("HG-POST-RECORDED"));

    let deny = config_repo("t03a-deny", "version: 1\nproject_name: t\n");
    let pdeny = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "x"}, "exit_code": 1, "error": "same error"});
    let mut codes = Vec::new();
    for _ in 0..3 {
        codes.push(dispatch_post(
            None,
            false,
            &deny,
            HookHost::Standard,
            true,
            Some(&pdeny),
        ));
    }
    assert_eq!(codes[2], 2);

    let inv = config_repo("t03a-inv", "version: 2\nproject_name: t\n");
    let pinv = json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": "x"}, "exit_code": 1, "error": "same error"});
    assert_eq!(
        dispatch_post(None, false, &inv, HookHost::Standard, true, Some(&pinv)),
        2
    );
    let einf =
        fs::read_to_string(inv.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(einf.contains("HG-CONFIG-INVALID"));

    let rdir = config_repo(
        "t03a-read",
        "version: 1\nproject_name: t\nfeatures:\n  anti_loop: shadow\n",
    );
    let rpost =
        json!({"session_id": session, "tool_name": "Read", "tool_input": {"file_path": "a.txt"}});
    let real_shard = crate::state_store::session_dir(&rdir, session).join("loop_guard.json");
    let rbefore = fs::read(&real_shard).ok();
    for _ in 0..3 {
        assert_eq!(
            dispatch_post(None, true, &rdir, HookHost::Standard, true, Some(&rpost)),
            0
        );
    }
    let rpre =
        json!({"session_id": session, "tool_name": "Read", "tool_input": {"file_path": "a.txt"}});
    assert_eq!(
        dispatch_pre(
            (None, None, None),
            &rdir,
            HookHost::Standard,
            true,
            Some(&rpre)
        ),
        0
    );
    let revents =
        fs::read_to_string(rdir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(revents
        .lines()
        .any(|l| l.contains("HG-LOOP-READ-3X") && l.contains("\"shadow_of\":\"deny\"")));
    assert_eq!(fs::read(&real_shard).ok(), rbefore);
    let _ = (dir, off, deny, inv, rdir);
}

fn ac3_repo(tag: &str, features: &str, extra: &str) -> PathBuf {
    let cfg = format!("version: 1\nproject_name: t\n{extra}{features}");
    let dir = config_repo(tag, &cfg).canonicalize().unwrap_or_default();
    let _ = fs::create_dir_all(dir.join("src"));
    let mut body =
        String::from("from fastapi import APIRouter\nrouter = APIRouter(prefix=\"/v1\")\n@router.get(\"/overdue\")\ndef overdue_summary():\n    return {\"buckets\": []}\n");
    (0..220).for_each(|i| body.push_str(&format!("# filler {i}\n")));
    let _ = fs::write(dir.join("src/overdue.py"), body);
    dir
}

#[test]
fn ac3_post_hint_honours_context_economy() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::env::remove_var("HKIT_HINTS");
    for (tag, feat) in [("deny", ""), ("shadow", "shadow"), ("off", "off")] {
        let f = if feat.is_empty() {
            String::new()
        } else {
            format!("features:\n  context_economy: {feat}\n")
        };
        let dir = ac3_repo(&format!("ac3-hint-{tag}"), &f, "");
        let abs = dir.join("src/overdue.py").display().to_string();
        let resp = format!("Found 1 matches\n{abs}:\n  Line 4: def overdue_summary():\n");
        let sid = format!("ac3-{tag}");
        let p = json!({"hook_event_name": "PostToolUse", "session_id": sid, "tool_name": "Grep",
            "tool_input": {"pattern": "overdue_summary"}, "tool_response": resp});
        let out = compact_stdout(&dir, HookHost::Claude, &p);
        assert_eq!(
            out.contains("additionalContext"),
            feat.is_empty(),
            "{tag}: {out}"
        );
        let ev =
            fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
        assert_eq!(
            ev.contains("\"shadow\":true"),
            feat == "shadow",
            "{tag}: {ev}"
        );
        assert_eq!(
            ev.contains("\"kind\":\"search\""),
            feat != "off",
            "{tag}: {ev}"
        );
        let slot = crate::state_store::session_dir(&dir, &sid).join("hints.json");
        assert_eq!(slot.exists(), feat.is_empty(), "{tag}: hints.json");
    }
}

#[test]
fn ac3_compact_capsule_honours_context_economy() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    for (feat, capsule, logged) in [
        ("deny", true, true),
        ("shadow", false, true),
        ("off", false, false),
    ] {
        let dir = config_repo(
            &format!("ac3-cap-{feat}"),
            &format!("version: 1\nproject_name: t\nfeatures:\n  context_economy: {feat}\n"),
        );
        let p = json!({"event": "session.compacted", "session_id": "s-ac3"});
        let out = compact_stdout(&dir, HookHost::Standard, &p);
        assert_eq!(
            out.contains("POST-COMPACT CAPSULE"),
            capsule,
            "{feat}: {out}"
        );
        assert!(
            capsule || compact_doc(&dir, HookHost::Standard, &p) == json!({}),
            "{feat}: {out}"
        );
        let ev =
            fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
        assert_eq!(
            ev.lines().any(|l| l.contains("HG-POST-COMPACT")),
            logged,
            "{feat}: {ev}"
        );
        assert_eq!(
            ev.contains("\"shadow_of\":\"allow\""),
            feat == "shadow",
            "{feat}: {ev}"
        );
    }
}

#[test]
fn ac3_post_checks_honour_code_quality() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rule = "post_checks:\n  - paths: [\"src/**\"]\n    run: [\"true\"]\n";
    for (feat, ran) in [("deny", true), ("shadow", false), ("off", false)] {
        let f = format!("features:\n  code_quality: {feat}\n");
        let dir = ac3_repo(&format!("ac3-pc-{feat}"), &f, rule);
        let p = json!({"hook_event_name": "PostToolUse", "session_id": "s-pc", "tool_name": "Write",
            "tool_input": {"file_path": "src/overdue.py", "content": "x"}});
        assert_eq!(
            dispatch_post(None, true, &dir, HookHost::Claude, true, Some(&p)),
            0
        );
        assert_eq!(
            dir.join(".storage/post_check_cache.json").exists(),
            ran,
            "{feat}"
        );
    }
}

#[test]
// SPEC-H51:AC-2
fn post_code_quality_emits_complexity_hint_and_shadow_log() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let body = (0..50)
        .map(|i| format!("    x += {i}"))
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    let src = format!(
        "def giant(x):
{body}
    return x
"
    );
    for (feat, expect_shadow) in [("deny", false), ("shadow", true), ("off", false)] {
        let f = format!(
            "features:
  code_quality: {feat}
"
        );
        let dir = ac3_repo(&format!("ac3-cq-{feat}"), &f, "");
        let _ = fs::write(dir.join("src/mod.py"), &src);
        let p = json!({"hook_event_name": "PostToolUse", "session_id": "s-cq", "tool_name": "Write",
            "tool_input": {"file_path": "src/mod.py"}});
        assert_eq!(
            dispatch_post(None, true, &dir, HookHost::Claude, true, Some(&p)),
            0
        );
        let ev =
            fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
        assert_eq!(
            ev.contains("HG-RATCHET-FUNCTION-LINES"),
            feat != "off",
            "{feat}: {ev}"
        );
        assert_eq!(
            ev.contains("\"shadow_of\":\"deny\""),
            expect_shadow,
            "{feat}: {ev}"
        );
    }
}

// SPEC-H45:AC-3
#[test]
fn spec_h45_t02_file_budget_hint_honours_code_quality() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Helper to create a repo with a 751-line file in src/
    let make_repo = |tag: &str, feat: &str| -> PathBuf {
        let f = if feat.is_empty() {
            String::new()
        } else {
            format!("features:\n  code_quality: {feat}\n")
        };
        let cfg = format!("version: 1\nproject_name: t\n{f}");
        let dir = config_repo(tag, &cfg).canonicalize().unwrap_or_default();
        let _ = fs::create_dir_all(dir.join("src"));
        // Create a 751-line file (default max_file_lines is 750)
        let mut body = String::from("def foo():\n    pass\n");
        (0..749).for_each(|i| body.push_str(&format!("# filler {i}\n")));
        let _ = fs::write(dir.join("src/mod.py"), body);
        dir
    };
    for (tag, feat, expect_hint, expect_shadow, expect_hint_in_event) in [
        ("deny", "", true, false, true),
        ("shadow", "shadow", false, true, false),
        ("off", "off", false, false, false),
    ] {
        let dir = make_repo(&format!("h45-fb-{tag}"), feat);
        let _abs = dir.join("src/mod.py").display().to_string();
        let p = json!({"hook_event_name": "PostToolUse", "session_id": format!("h45-{tag}"), "tool_name": "Write",
            "tool_input": {"file_path": "src/mod.py", "content": "x"}});
        let out = compact_stdout(&dir, HookHost::Claude, &p);
        let has_hint = out.contains("HG-RATCHET-FILE-LINES");
        assert_eq!(has_hint, expect_hint, "{tag}: stdout hint mismatch: {out}");

        let ev =
            fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
        // deny: hint field in event has id/kind/paths
        let has_hint_field = ev
            .lines()
            .any(|l| l.contains("\"hint\":{\"id\":\"HG-RATCHET-FILE-LINES\""));
        assert_eq!(
            has_hint_field, expect_hint_in_event,
            "{tag}: hint field mismatch: {ev}"
        );
        // shadow: shadow event has shadow_of=deny and no shadow_basis field (None is skipped)
        let has_shadow = ev
            .lines()
            .any(|l| l.contains("\"shadow_of\":\"deny\"") && !l.contains("\"shadow_basis\""));
        assert_eq!(has_shadow, expect_shadow, "{tag}: shadow mismatch: {ev}");
        // off: cq_check_cache.json not created
        let cache_exists = dir.join(".storage/cq_check_cache.json").exists();
        assert!(
            !cache_exists || feat != "off",
            "{tag}: cache mismatch: cache_exists={cache_exists}"
        );
    }
}

#[test]
fn spec_h45_t02_file_budget_exclusions() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // 751-line file in docs/ (outside scan roots)
    let dir1 = config_repo("h45-fb-docs", "version: 1\nproject_name: t\n")
        .canonicalize()
        .unwrap_or_default();
    let _ = fs::create_dir_all(dir1.join("docs"));
    let mut body = String::from("def foo():\n    pass\n");
    (0..749).for_each(|i| body.push_str(&format!("# filler {i}\n")));
    let _ = fs::write(dir1.join("docs/big.py"), body);
    let p1 = json!({"hook_event_name": "PostToolUse", "session_id": "h45-docs", "tool_name": "Write",
        "tool_input": {"file_path": "docs/big.py", "content": "x"}});
    let out1 = compact_stdout(&dir1, HookHost::Claude, &p1);
    assert!(
        !out1.contains("HG-RATCHET-FILE-LINES"),
        "docs/ outside scan roots: {out1}"
    );

    // 100-line file with one 60-line function (function length not checked by file budget)
    let dir2 = config_repo("h45-fb-fn", "version: 1\nproject_name: t\n")
        .canonicalize()
        .unwrap_or_default();
    let _ = fs::create_dir_all(dir2.join("src"));
    let mut body2 = String::from("def long_fn():\n");
    (0..60).for_each(|i| body2.push_str(&format!("    pass  # line {i}\n")));
    (0..38).for_each(|i| body2.push_str(&format!("# filler {i}\n")));
    let _ = fs::write(dir2.join("src/small.py"), body2);
    let p2 = json!({"hook_event_name": "PostToolUse", "session_id": "h45-fn", "tool_name": "Write",
        "tool_input": {"file_path": "src/small.py", "content": "x"}});
    let out2 = compact_stdout(&dir2, HookHost::Claude, &p2);
    assert!(
        !out2.contains("HG-RATCHET-FILE-LINES"),
        "100-line file with 60-line fn: {out2}"
    );

    // 100-line file with # noqa (suppression not checked by file budget)
    let dir3 = config_repo("h45-fb-noqa", "version: 1\nproject_name: t\n")
        .canonicalize()
        .unwrap_or_default();
    let _ = fs::create_dir_all(dir3.join("src"));
    let mut body3 = String::from("def foo():\n    pass\n");
    (0..98).for_each(|i| body3.push_str(&format!("# noqa filler {i}\n")));
    let _ = fs::write(dir3.join("src/noqa.py"), body3);
    let p3 = json!({"hook_event_name": "PostToolUse", "session_id": "h45-noqa", "tool_name": "Write",
        "tool_input": {"file_path": "src/noqa.py", "content": "x"}});
    let out3 = compact_stdout(&dir3, HookHost::Claude, &p3);
    assert!(
        !out3.contains("HG-RATCHET-FILE-LINES"),
        "100-line file with # noqa: {out3}"
    );
}

// (c) Debounce: same bytes written twice emit once.
#[test]
fn spec_h45_t02_file_budget_debounce() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let dir = config_repo("h45-fb-debounce", "version: 1\nproject_name: t\n")
        .canonicalize()
        .unwrap_or_default();
    let _ = fs::create_dir_all(dir.join("src"));
    let mut body = String::from("def foo():\n    pass\n");
    (0..749).for_each(|i| body.push_str(&format!("# filler {i}\n")));
    let _ = fs::write(dir.join("src/mod.py"), body.clone());

    let p = json!({"hook_event_name": "PostToolUse", "session_id": "h45-debounce", "tool_name": "Write",
        "tool_input": {"file_path": "src/mod.py", "content": "x"}});

    // First write
    let out1 = compact_stdout(&dir, HookHost::Claude, &p);
    assert!(
        out1.contains("HG-RATCHET-FILE-LINES"),
        "first write: {out1}"
    );

    // Second write with same content (should be debounced)
    let out2 = compact_stdout(&dir, HookHost::Claude, &p);
    assert!(
        !out2.contains("HG-RATCHET-FILE-LINES"),
        "second write should be debounced: {out2}"
    );

    // Verify hint delivered only once (first write)
    let first_has_hint = out1.contains("HG-RATCHET-FILE-LINES");
    let second_has_hint = out2.contains("HG-RATCHET-FILE-LINES");
    assert!(first_has_hint, "first write should have hint");
    assert!(!second_has_hint, "second write should not have hint");
}

// SPEC-H38:AC-3 — completion_proof shadow never spawns end_gate nor writes stop_gate.json.
#[test]
fn spec_h38_t03c_stop_completion_proof_modes() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let payload = json!({"session_id": "s-c"});
    for (feat, shadowed) in [("shadow", true), ("off", false)] {
        let cfg = format!("version: 1\nproject_name: t\nfeatures:\n  completion_proof: {feat}\n");
        let dir = config_repo(&format!("t03c-{feat}"), &cfg);
        std::env::set_var("HKIT_AUTO_VERIFY", "1");
        let code = dispatch_stop(&dir, 3600, HookHost::Claude, true, None, Some(&payload));
        std::env::remove_var("HKIT_AUTO_VERIFY");
        assert_eq!(code, 0, "{feat}: dirty tree without receipt must not block");
        let ev =
            fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
        let counterfactual = ev.lines().any(|l| {
            l.contains("HG-STOP-NO-RECEIPT")
                && l.contains("\"shadow_of\":\"deny\"")
                && l.contains("\"shadow_basis\":\"receipt_only\"")
        });
        assert_eq!(counterfactual, shadowed, "{feat}: {ev}");
        assert_eq!(ev.contains("HG-STOP-NO-RECEIPT"), shadowed, "{feat}: {ev}");
        let gate = crate::state_store::session_dir(&dir, "s-c").join("stop_gate.json");
        assert!(!gate.exists(), "{feat}: stop_gate.json");
        assert!(!dir.join(".storage/receipts/end-gate.log").exists());
    }
    let bad = config_repo(
        "t03c-invalid",
        "version: 1\nproject_name: t\nfeatures:\n  safety: off\n",
    );
    let code = dispatch_stop(&bad, 3600, HookHost::Claude, true, None, Some(&payload));
    assert_ne!(code, 0);
    let ev = fs::read_to_string(bad.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(ev.contains("HG-CONFIG-INVALID"), "{ev}");
}

// SPEC-H38:AC-4 — every event carries features_profile; opencode is a labelled host.
#[test]
fn h38_t04_event_profile_opencode_host_and_old_lines() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let parsed = <HookHost as clap::ValueEnum>::from_str("opencode", false);
    assert!(parsed.is_ok_and(|h| h == HookHost::Opencode));
    let dir = config_repo("t04-profile", "version: 1\nproject_name: t\n");
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "session_id": "s-t04",
        "cwd": dir.to_string_lossy(),
        "tool_name": "read",
        "tool_input": {"filePath": "src/a.rs"}
    });
    let code = dispatch_pre(
        (None, None, None),
        &dir,
        HookHost::Opencode,
        true,
        Some(&payload),
    );
    assert_eq!(code, 0);
    let ev = fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    let line = ev.lines().next().unwrap_or_default();
    assert!(line.contains("\"host\":\"opencode\""), "{line}");
    let event: Option<hkit_core::HookEvent> = serde_json::from_str(line).ok();
    let profile = event.and_then(|e| e.features_profile).unwrap_or_default();
    assert_eq!(profile.len(), 16, "{line}");
    assert!(profile.chars().all(|c| c.is_ascii_hexdigit()), "{line}");

    let old = r#"{"timestamp_utc":"2026-11-01T00:00:00Z","phase":"pre","tool_name":null,"target_path":null,"decision":"allow","rule_id":"HG-PRE-OK","reason":"ok","remediation":null,"host":"auto","repo_root":"/r","payload_preview":null,"trace_id":null}"#;
    let old: Option<hkit_core::HookEvent> = serde_json::from_str(old).ok();
    assert!(old.is_some_and(|e| e.features_profile.is_none() && e.shadow_of.is_none()));
}

// SPEC-H47:AC-6
#[test]
fn spec_h47_ac6_context_budget_hint_logged_in_hook_events() -> Result<(), String> {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Create a repo with context_budget configured at 40% threshold
    let cfg =
        "version: 1\nproject_name: t\ncontext_budget:\n  tokens: 300000\n  warn_at: [0.4, 0.8]\n";
    let dir = config_repo("h47-ac6", cfg);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn alpha() -> u8 { 1 }\n");

    // Create a Claude transcript with > 40% of capped budget (300000 * 0.4 = 120000)
    // Built-in window for claude-opus-5-5 is 1M, but tokens=300000 caps it to 300000.
    // 40% of 300000 = 120000. Use 150000 to cross the threshold.
    let outside = std::env::temp_dir().join(format!("hkit-h47-tx-{}", std::process::id()));
    fs::create_dir_all(&outside).map_err(|e| e.to_string())?;
    let transcript = outside.join("transcript.jsonl");
    let claude_line = "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":150000,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}\n";
    fs::write(&transcript, claude_line).map_err(|e| e.to_string())?;

    // Dispatch a PostToolUse with the transcript (Claude host, not Antigravity/PreInvocation)
    let payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "h47-ac6-test",
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"},
        "transcript_path": transcript.to_string_lossy()
    });
    let code = dispatch_post(None, true, &dir, HookHost::Claude, false, Some(&payload));
    assert_eq!(code, 0, "dispatch_post should succeed");

    // Read the hook_events.jsonl and find the hint
    let events = fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl"))
        .map_err(|e| e.to_string())?;
    let mut found_context_budget_hint = false;
    for line in events.lines() {
        if let Ok(event) = serde_json::from_str::<hkit_core::HookEvent>(line) {
            if let Some(hint) = event.hint {
                if hint.get("kind").and_then(Value::as_str) == Some("context_budget")
                    && hint.get("id").and_then(Value::as_str) == Some("HG-CONTEXT-BUDGET-1")
                {
                    found_context_budget_hint = true;
                    break;
                }
            }
        }
    }
    assert!(found_context_budget_hint, "hook_events.jsonl must contain a hint with kind=context_budget and id=HG-CONTEXT-BUDGET-1, got: {events}");

    // Clean up
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
    Ok(())
}

// SPEC-H47:AC-6 - context_budget hint preserves loop_guard text order and overwrites id/kind
#[test]
fn spec_h47_ac6_context_budget_hint_with_loop_guard_warning() -> Result<(), String> {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Create a repo with context_budget AND anti_loop to trigger both hints
    let cfg = "version: 1\nproject_name: t\ncontext_budget:\n  tokens: 300000\n  warn_at: [0.4, 0.8]\nfeatures:\n  anti_loop: deny\n";
    let dir = config_repo("h47-ac6-loop", cfg);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn alpha() -> u8 { 1 }\n");

    // Create a transcript that crosses 40% (120000 tokens)
    let outside = std::env::temp_dir().join(format!("hkit-h47-tx2-{}", std::process::id()));
    fs::create_dir_all(&outside).map_err(|e| e.to_string())?;
    let transcript = outside.join("transcript.jsonl");
    let claude_line = "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":150000,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}\n";
    fs::write(&transcript, claude_line).map_err(|e| e.to_string())?;

    // First, trigger a loop_guard warning by reading the same file 3 times
    let read_payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "h47-ac6-loop",
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"}
    });
    for _ in 0..3 {
        dispatch_post(
            None,
            true,
            &dir,
            HookHost::Claude,
            false,
            Some(&read_payload),
        );
    }

    // Now dispatch a PostToolUse with the transcript that crosses context budget
    // This should fire both loop_guard (3rd read) and context_budget (40% threshold)
    let payload_with_transcript = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "h47-ac6-loop",
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"},
        "transcript_path": transcript.to_string_lossy()
    });
    let code = dispatch_post(
        None,
        true,
        &dir,
        HookHost::Claude,
        false,
        Some(&payload_with_transcript),
    );
    assert_eq!(code, 0, "dispatch_post should succeed");

    // Read the hook_events.jsonl and find the hint
    let events = fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl"))
        .map_err(|e| e.to_string())?;
    let mut found_combined_hint = false;
    for line in events.lines() {
        if let Ok(event) = serde_json::from_str::<hkit_core::HookEvent>(line) {
            if let Some(hint) = event.hint {
                // The hint should have kind=context_budget and id=HG-CONTEXT-BUDGET-1
                // (context_budget overwrites the loop_guard id/kind)
                // And the loop_guard text should come first (advisory-last order)
                if hint.get("kind").and_then(Value::as_str) == Some("context_budget")
                    && hint.get("id").and_then(Value::as_str) == Some("HG-CONTEXT-BUDGET-1")
                {
                    // Check that loop_guard text comes before context_budget text
                    let hint_text = hint.get("text").and_then(Value::as_str).unwrap_or("");
                    if hint_text.contains("loop_guard") || hint_text.contains("HG-LOOP") {
                        // The loop_guard text should appear before the context_budget text
                        let loop_idx = hint_text
                            .find("loop_guard")
                            .or_else(|| hint_text.find("HG-LOOP"));
                        let budget_idx = hint_text.find("context-budget");
                        if let (Some(li), Some(bi)) = (loop_idx, budget_idx) {
                            assert!(
                                li < bi,
                                "loop_guard text must come before context_budget text: {}",
                                hint_text
                            );
                        }
                    }
                    found_combined_hint = true;
                    break;
                }
            }
        }
    }
    assert!(found_combined_hint, "hook_events.jsonl must contain combined hint with kind=context_budget and id=HG-CONTEXT-BUDGET-1, got: {events}");

    // Clean up
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
    Ok(())
}

// SPEC-H49:AC-2
#[test]
fn spec_h49_ac2_edit_failure_hint_delivery() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = ac3_repo("h49-ac2", "features:\n  anti_loop: deny\n", "");
    let session = "h49-ac2-deny";
    // Payload with edit tool and OLD_MISS error
    let payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": session,
        "tool_name": "Edit",
        "tool_input": {"filePath": "src/a.py"},
        "is_error": true,
        "error": "Could not find oldString in src/a.py. It must match exactly, including whitespace and indentation."
    });
    let out = post_failure_stdout(&dir, HookHost::Claude, &payload);
    // deny mode: hint text on stdout with kind=edit_failure
    assert!(
        out.contains("HG-EDIT-OLD-MISS") || out.contains("Re-read the exact lines"),
        "deny: {out}"
    );
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(
        events.contains(r#""kind":"edit_failure""#),
        "deny event: {events}"
    );

    // shadow mode
    let dir_shadow = ac3_repo("h49-ac2-shadow", "features:\n  anti_loop: shadow\n", "");
    let session_shadow = "h49-ac2-shadow";
    let payload_shadow = json!({
        "hook_event_name": "PostToolUse",
        "session_id": session_shadow,
        "tool_name": "Edit",
        "tool_input": {"filePath": "src/a.py"},
        "is_error": true,
        "error": "Could not find oldString in src/a.py. It must match exactly, including whitespace and indentation."
    });
    let out_shadow = post_failure_stdout(&dir_shadow, HookHost::Claude, &payload_shadow);
    // shadow: no hint text on stdout
    assert!(
        !out_shadow.contains("Re-read the exact lines"),
        "shadow stdout: {out_shadow}"
    );
    let events_shadow = fs::read_to_string(dir_shadow.join(".storage/harness/hook_events.jsonl"))
        .unwrap_or_default();
    assert!(
        events_shadow.contains(r#""shadow_of":"allow""#),
        "shadow event: {events_shadow}"
    );

    // off mode
    let dir_off = ac3_repo("h49-ac2-off", "features:\n  anti_loop: off\n", "");
    let session_off = "h49-ac2-off";
    let payload_off = json!({
        "hook_event_name": "PostToolUse",
        "session_id": session_off,
        "tool_name": "Edit",
        "tool_input": {"filePath": "src/a.py"},
        "is_error": true,
        "error": "Could not find oldString in src/a.py. It must match exactly, including whitespace and indentation."
    });
    let out_off = post_failure_stdout(&dir_off, HookHost::Claude, &payload_off);
    assert!(
        !out_off.contains("Re-read the exact lines"),
        "off stdout: {out_off}"
    );
    let events_off =
        fs::read_to_string(dir_off.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(
        !events_off.contains(r#"edit_failure"#),
        "off event: {events_off}"
    );
    assert!(
        !events_off.contains(r#""shadow_of":"allow""#),
        "off event no shadow: {events_off}"
    );

    // Three identical misses in a row: third exits 2 with HG-CIRCUIT-BREAKER-3X
    let dir_3x = ac3_repo("h49-ac2-3x", "features:\n  anti_loop: deny\n", "");
    let session_3x = "h49-ac2-3x";
    let payload_3x = json!({
        "hook_event_name": "PostToolUse",
        "session_id": session_3x,
        "tool_name": "Edit",
        "tool_input": {"filePath": "src/a.py"},
        "is_error": true,
        "error": "Could not find oldString in src/a.py. It must match exactly, including whitespace and indentation."
    });
    for i in 0..3 {
        let code = dispatch_post(
            None,
            false,
            &dir_3x,
            HookHost::Claude,
            true,
            Some(&payload_3x),
        );
        if i == 2 {
            assert_eq!(code, 2, "third miss should exit 2");
        } else {
            assert_eq!(code, 0, "miss {i} should exit 0");
        }
    }
    let events_3x = fs::read_to_string(dir_3x.join(".storage/harness/hook_events.jsonl"));
    let events_3x = events_3x.unwrap_or_default();
    assert!(
        events_3x.contains("HG-CIRCUIT-BREAKER-3X"),
        "3x event: {events_3x}"
    );
    // The third should carry no edit hint
    let third_event = events_3x
        .lines()
        .rev()
        .find(|l| l.contains("HG-CIRCUIT-BREAKER-3X"))
        .ok_or("HG-CIRCUIT-BREAKER-3X event not found")?;

    assert!(
        !third_event.contains(r#"edit_failure"#),
        "3x event should not have edit_failure hint"
    );

    // Claude PostToolUseFailure payload makes stdout's hookEventName read PostToolUseFailure
    let dir_claude = ac3_repo("h49-ac2-claude", "features:\n  anti_loop: deny\n", "");
    let session_claude = "h49-ac2-claude";
    let payload_failure = json!({
        "hook_event_name": "PostToolUseFailure",
        "session_id": session_claude,
        "tool_name": "Edit",
        "tool_input": {"filePath": "src/a.py"},
        "is_error": true,
        "error": "Could not find oldString in src/a.py."
    });
    let out_failure = post_failure_stdout(&dir_claude, HookHost::Claude, &payload_failure);
    assert!(
        out_failure.contains(r#""hookEventName":"PostToolUseFailure""#),
        "claude failure: {out_failure}"
    );
    Ok(())
}

#[test]
fn post_code_quality_debounce_second_write() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let body = (0..50)
        .map(|i| format!("    x += {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let src = format!("def giant(x):\n{body}\n    return x\n");
    let f = "features:\n  code_quality: deny\n".to_string();
    let dir = ac3_repo("ac3-cq-debounce", &f, "");
    let _ = fs::write(dir.join("src/mod.py"), &src);
    let p = json!({"hook_event_name": "PostToolUse", "session_id": "s-cq", "tool_name": "Write",
        "tool_input": {"file_path": "src/mod.py"}});
    // First write
    assert_eq!(
        dispatch_post(None, true, &dir, HookHost::Claude, true, Some(&p)),
        0
    );
    let ev1 =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    let count1 = ev1.matches("HG-RATCHET-FUNCTION-LINES").count();
    // Second identical write
    assert_eq!(
        dispatch_post(None, true, &dir, HookHost::Claude, true, Some(&p)),
        0
    );
    let ev2 =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    let count2 = ev2.matches("HG-RATCHET-FUNCTION-LINES").count();
    // Debounce: second write should not emit again
    assert_eq!(count1, 1, "first write should emit once: {ev1}");
    assert_eq!(count2, 1, "second write should not emit again: {ev2}");
}

#[test]
fn post_code_quality_test_file_emits_nothing() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let body = (0..50)
        .map(|i| format!("    x += {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let src = format!("def giant(x):\n{body}\n    return x\n");
    let f = "features:\n  code_quality: deny\n".to_string();
    let dir = ac3_repo("ac3-cq-test-file", &f, "");
    let _ = fs::create_dir_all(dir.join("tests"));
    let _ = fs::write(dir.join("tests/test_mod.py"), &src);
    let p = json!({"hook_event_name": "PostToolUse", "session_id": "s-cq", "tool_name": "Write",
        "tool_input": {"file_path": "tests/test_mod.py"}});
    assert_eq!(
        dispatch_post(None, true, &dir, HookHost::Claude, true, Some(&p)),
        0
    );
    let ev = fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(
        !ev.contains("HG-RATCHET-FUNCTION-LINES"),
        "test file should not emit: {ev}"
    );
}

// SPEC-H38:AC-5 — no `features:` block keeps every group `deny`; the pre fixtures
// replay with exit 0, no shadow state and no `shadow_of` field.
#[test]
fn spec_h38_ac5_no_features_block_replays_fixtures() -> Result<(), String> {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    use hkit_core::features::{mode, FeatureModes, Group, Mode};
    let default = FeatureModes::default();
    for group in [
        Group::CompletionProof,
        Group::AntiLoop,
        Group::SdlcDiscipline,
        Group::CodeQuality,
        Group::ContextEconomy,
    ] {
        assert_eq!(mode(&default, group), Mode::Deny, "{group:?}");
    }

    let dir = config_repo("ac5-default", "version: 1\nproject_name: t\n");
    let fixtures: &[(&str, &str)] = &[
        ("agy", "pre_edit"),
        ("agy", "pre_shell"),
        ("claude", "pre_edit"),
        ("claude", "pre_shell"),
        ("codex", "pre_edit"),
        ("codex", "pre_shell"),
        ("pi", "pre_edit"),
        ("pi", "pre_shell"),
    ];
    for (host, name) in fixtures {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/hooks")
            .join(host)
            .join(format!("{name}.json"));
        let raw = fs::read_to_string(&path).map_err(|e| format!("{host}/{name}: {e}"))?;
        let mut payload: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        payload["cwd"] = json!(dir.to_string_lossy());
        payload["workspacePaths"] = json!([dir.to_string_lossy()]);
        let code = dispatch_pre(
            (None, None, None),
            &dir,
            HookHost::Auto,
            true,
            Some(&payload),
        );
        assert_eq!(code, 0, "{host}/{name} must replay as allow");
    }
    assert!(
        !dir.join(".storage/harness/shadow").exists(),
        "default modes must not create shadow state"
    );
    let events =
        fs::read_to_string(dir.join(".storage/harness/hook_events.jsonl")).unwrap_or_default();
    assert!(
        !events.contains("shadow_of"),
        "default modes must not log shadow_of: {events}"
    );
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// SPEC-H65:AC-1 — the CLI boundary reads HKIT_OWNER_ORCA_OVERRIDE; unset stays fail-closed.
#[test]
fn test_owner_orca_override_gates_terminal_escape() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let dir = temp_repo("orca-override");
    let input = || cli_input("Bash", Some("orca terminal create -c id"), None);
    std::env::remove_var("HKIT_OWNER_ORCA_OVERRIDE");
    let blocked = evaluate_pre(input(), &dir).0;
    assert_eq!(blocked.decision, Decision::Deny, "unset must deny");
    assert_eq!(blocked.rule_id, "HG-ORCA-TERMINAL-ESCAPE");
    std::env::set_var("HKIT_OWNER_ORCA_OVERRIDE", "1");
    assert_eq!(
        evaluate_pre(input(), &dir).0.decision,
        Decision::Allow,
        "owner session override must allow"
    );
    std::env::remove_var("HKIT_OWNER_ORCA_OVERRIDE");
    let _ = fs::remove_dir_all(&dir);
}

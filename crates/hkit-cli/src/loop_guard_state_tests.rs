use super::*;
use serde_json::json;

fn repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-loop-guard-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn awaiting_marker(repo: &Path, session: &str) -> PathBuf {
    super::awaiting_path(repo, session)
}

fn read_payload(path: &str, offset: Option<u64>, session: Option<&str>) -> Value {
    let mut args = json!({"filePath": path});
    if let Some(off) = offset {
        args["offset"] = json!(off);
    }
    let mut body = json!({"tool_name": "read", "tool_input": args});
    if let Some(sid) = session {
        body["session_id"] = json!(sid);
    }
    body
}

#[test]
fn from_payload_normalizes_read_signature_and_skips_non_reads() {
    let root = Path::new("/repo");
    let parsed = from_payload(root, Some(&read_payload("/repo/src/a.rs", Some(20), None)));
    assert!(parsed.is_some());
    if let Some(sig) = parsed {
        assert_eq!(sig.tool, "read");
        assert_eq!(sig.path, "src/a.rs");
        assert_eq!(sig.offset, Some(20));
    }
    let edit = json!({"tool_name": "edit", "tool_input": {"filePath": "src/a.rs"}});
    assert!(from_payload(root, Some(&edit)).is_none());
    assert!(from_payload(root, None).is_none());
    let agy = json!({"tool_name": "read_file", "tool_input": {"Path": "src/a.rs", "StartLine": 10, "EndLine": 40}});
    if let Some(sig) = from_payload(root, Some(&agy)) {
        assert_eq!(sig.offset, Some(10));
        assert_eq!(sig.limit, Some(40));
    }
}

#[test]
fn from_payload_uses_relative_and_pattern_fields() {
    let root = Path::new("/repo");
    let payload = json!({"tool_name": "grep_search", "tool_input": {
        "path": "./src/lib.rs", "pattern": "fn alpha", "limit": 50
    }});
    let parsed = from_payload(root, Some(&payload));
    assert!(parsed.is_some());
    if let Some(sig) = parsed {
        assert_eq!(sig.tool, "grep_search");
        assert_eq!(sig.path, "src/lib.rs");
        assert_eq!(sig.pattern.as_deref(), Some("fn alpha"));
        assert_eq!(sig.limit, Some(50));
    }
}

#[test]
fn persistence_round_trip_records_third_read_denial_and_session_isolation() {
    let dir = repo("persist");
    let parsed = from_payload(&dir, Some(&read_payload("src/a.rs", None, Some("s1"))));
    assert!(parsed.is_some());
    let Some(sig) = parsed else { return };
    for _ in 0..2 {
        let mut store = load(&dir);
        let s = store.session_mut("s1");
        hkit_core::loop_guard::ensure_day(s, "2026-11-25");
        let _ = hkit_core::loop_guard::record_read(s, &sig);
        save(&dir, &store);
    }
    let mut loaded = load(&dir);
    assert!(hkit_core::loop_guard::should_deny(
        loaded.session_mut("s1"),
        &sig
    ));
    assert!(!hkit_core::loop_guard::should_deny(
        loaded.session_mut("s2"),
        &sig
    ));
    assert_eq!(loaded.session_mut("s1").file_read_counts["src/a.rs"], 2);

    hkit_core::loop_guard::reset_path(loaded.session_mut("s1"), "src/a.rs");
    save(&dir, &loaded);
    let mut reloaded = load(&dir);
    assert!(!hkit_core::loop_guard::should_deny(
        reloaded.session_mut("s1"),
        &sig
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shell_stderr_redirect_heredoc_pipe_head_tail_and_sed_work_correctly() {
    let root = Path::new("/repo");
    // 2>&1 and 2>/dev/null do not bypass read tracking.
    let err_redir =
        json!({"tool_name": "shell", "tool_input": {"command": "sed -n '1,80p' src/a.rs 2>&1"}});
    let s1 = signatures_from_payload(root, Some(&err_redir));
    assert_eq!(s1.len(), 1);
    assert_eq!(s1[0].offset, None); // offset=1 normalizes to None!
    assert_eq!(s1[0].limit, Some(80));

    // Heredocs strip body lines instead of parsing `cat` inside body.
    let heredoc = json!({"tool_name": "shell", "tool_input": {"command": "python3 - <<'EOF'\ncat src/a.rs\nhead -n 10 src/b.rs\nEOF"}});
    assert!(signatures_from_payload(root, Some(&heredoc)).is_empty());

    // `cat f | head -80` combines range and matches `read(f, limit=80)`.
    let piped_head =
        json!({"tool_name": "shell", "tool_input": {"command": "cat -n src/a.rs | head -80"}});
    let s2 = signatures_from_payload(root, Some(&piped_head));
    assert_eq!(s2.len(), 1);
    assert_eq!(s2[0], s1[0]);

    // `cat f | grep foo` uses `"pipe"` marker so it never collides with full `read(f)`.
    let piped_grep =
        json!({"tool_name": "shell", "tool_input": {"command": "cat src/a.rs | grep foo"}});
    let s3 = signatures_from_payload(root, Some(&piped_grep));
    assert_eq!(s3[0].pattern.as_deref(), Some("pipe"));

    // `tail -n 50 f` carries a `"tail"` marker so it never collides with `read(f, limit=50)`.
    let tail_p = json!({"tool_name": "shell", "tool_input": {"command": "tail -n 50 src/a.rs"}});
    let s4 = signatures_from_payload(root, Some(&tail_p));
    assert_eq!(s4[0].pattern.as_deref(), Some("tail"));
    assert_eq!(s4[0].limit, Some(50));

    // `tail -n +100 f` tracks start offset 100.
    let tail_plus =
        json!({"tool_name": "shell", "tool_input": {"command": "tail -n +100 src/a.rs"}});
    let s5 = signatures_from_payload(root, Some(&tail_plus));
    assert_eq!(s5[0].offset, Some(100));
    assert_eq!(s5[0].pattern.as_deref(), Some("tail+"));

    // `pytest | tail -12` has no file arg -> ignored.
    let pytest =
        json!({"tool_name": "shell", "tool_input": {"command": "pytest -q 2>&1 | tail -n 12"}});
    assert!(signatures_from_payload(root, Some(&pytest)).is_empty());
}

#[test]
fn apply_patch_and_shell_mutations_reset_loop_guard_paths() {
    let dir = repo("mutations");
    let r = read_payload("src/a.rs", None, Some("s1"));
    let _ = record_post(&dir, Some(&r));
    let _ = record_post(&dir, Some(&r));
    assert!(pre_decision(&dir, Some(&r), false).is_some());

    let patch = json!({
        "session_id": "s1",
        "tool_name": "apply_patch",
        "tool_input": {"patchText": "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-old\n+new\n*** End Patch"}
    });
    let paths = mutated_paths_from_payload(&dir, Some(&patch));
    assert_eq!(paths, vec!["src/a.rs".to_string()]);
    let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(&patch));
    assert!(pre_decision(&dir, Some(&r), false).is_none());

    // Shell `sed -i` + `sed -n` resets without recording/denying `src/a.rs`.
    let _ = record_post(&dir, Some(&r));
    let _ = record_post(&dir, Some(&r));
    let sed_edit = json!({
        "session_id": "s1",
        "tool_name": "shell",
        "tool_input": {"command": "sed -i 's/a/b/' src/a.rs && sed -n '1,40p' src/a.rs"}
    });
    let muts = mutated_paths_from_payload(&dir, Some(&sed_edit));
    assert_eq!(muts, vec!["src/a.rs".to_string()]);
    assert!(signatures_from_payload(&dir, Some(&sed_edit)).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn multi_file_cat_does_not_poison_cycle_detection() {
    let dir = repo("multicat");
    let cat_ab = json!({"session_id": "s1", "tool_name": "shell", "tool_input": {"command": "cat src/a.rs src/b.rs"}});
    let _ = record_post(&dir, Some(&cat_ab));
    let _ = record_post(&dir, Some(&read_payload("src/a.rs", Some(10), Some("s1"))));
    // Second read of b.rs with distinct range must NOT deny as A,B,A,B cycle.
    let read_b = read_payload("src/b.rs", Some(20), Some("s1"));
    assert!(pre_decision(&dir, Some(&read_b), false).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn trivial_single_file_grep_maps_to_full_read_signature() {
    let dir = repo("trivial_grep");
    let file = dir.join("src/a.rs");
    let _ = fs::create_dir_all(file.parent().unwrap_or(&dir));
    let _ = fs::write(&file, "fn main() {}\n");
    let g = json!({"tool_name": "grep", "tool_input": {"path": file.to_string_lossy(), "pattern": "."}});
    let sigs = signatures_from_payload(&dir, Some(&g));
    assert_eq!(sigs.len(), 1);
    assert_eq!(sigs[0].tool, "read");
    assert_eq!(sigs[0].path, "src/a.rs");
    assert_eq!(sigs[0].pattern, None);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-2
#[test]
fn headless_question_denied_only_in_dispatched_worker_sessions() {
    let q = json!({"tool_name": "question", "tool_input": {"questions": []}});
    assert!(headless_question_decision_for(Some(&q), false).is_none());
    let denied = headless_question_decision_for(Some(&q), true);
    assert!(denied.is_some());
    if let Some(d) = denied {
        assert_eq!(d.rule_id, "HG-HEADLESS-NO-QUESTION");
        assert_eq!(
            d.reason,
            "interactive question prompts are disabled in dispatched Orca workers"
        );
        assert!(d
            .remediation
            .as_deref()
            .is_some_and(|hint| hint.contains("orca orchestration ask")));
    }
}

#[test]
fn worker_handle_prefix_rule() {
    assert!(is_worker_handle(Some("structworker_ab12")));
    assert!(!is_worker_handle(Some("term_1")));
    assert!(!is_worker_handle(Some("")));
    assert!(!is_worker_handle(None));
}

#[test]
fn orca_ask_detection_ignores_wait_and_other_subcommands() {
    let ask = "orca orchestration ask --to x --body y";
    assert!(is_orca_ask_command(ask));
    assert!(is_orca_ask_command(&format!("echo hi && {ask}")));
    assert!(!is_orca_ask_command("orca orchestration ask --wait --to x"));
    assert!(!is_orca_ask_command("orca orchestration send --to x"));
    assert!(is_orca_ask_command(
        "/Applications/Orca.app/Contents/Resources/bin/orca orchestration ask --to x"
    ));
}

#[test]
fn awaiting_marker_is_set_by_ask_and_cleared_by_next_command() {
    let dir = repo("awaiting");
    note_pre_command(&dir, "s1", Some("orca orchestration ask --to x --body y"));
    assert!(awaiting_marker(&dir, "s1").exists());
    assert!(awaiting_answer(&dir, "s1"));
    assert!(!awaiting_answer(&dir, "other"));
    note_pre_command(&dir, "s1", Some("git status"));
    assert!(!awaiting_marker(&dir, "s1").exists());
    assert!(!awaiting_answer(&dir, "s1"));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H19:AC-4
#[test]
fn context_model_and_window_are_bounded_and_trimmed() {
    let model_256 = "m".repeat(256);
    let model_257 = "m".repeat(257);
    let models: Vec<(Value, Option<String>)> = vec![
        (
            json!({"context_model": " cent-ai/model "}),
            Some("cent-ai/model".to_string()),
        ),
        (json!({"context_model": model_256}), Some(model_256.clone())),
        (json!({"context_model": model_257}), None),
        (json!({"context_model": ""}), None),
        (json!({"context_model": "   "}), None),
        (json!({"context_model": 7}), None),
        (json!({}), None),
    ];
    for (value, expected) in models {
        let normalized = hkit_core::normalize_hook_payload(&value);
        assert_eq!(normalized.context_model, expected, "{value}");
    }
    let windows: Vec<(Value, Option<u64>)> = vec![
        (json!({"context_window": 1000}), Some(1000)),
        (json!({"context_window": 10_000_000}), Some(10_000_000)),
        (json!({"context_window": 999}), None),
        (json!({"context_window": 10_000_001}), None),
        (json!({"context_window": "200000"}), None),
        (json!({"context_window": 150000.5}), None),
        (json!({"context_window": -1}), None),
        (json!({}), None),
    ];
    for (value, expected) in windows {
        let normalized = hkit_core::normalize_hook_payload(&value);
        assert_eq!(normalized.context_window, expected, "{value}");
    }
}

/// SPEC-H19:AC-4 fixture repo: `.storage/` plus an optional `harness.yaml`.
fn context_repo(tag: &str, yaml: &str) -> PathBuf {
    let dir = repo(tag);
    let _ = fs::create_dir_all(dir.join(".storage"));
    let _ = fs::write(dir.join("harness.yaml"), yaml);
    dir
}

fn context_payload(session: &str, body: Value) -> Value {
    let mut value = json!({
        "hook_event_name": "PostToolUse",
        "session_id": session,
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"}
    });
    if let Some(fields) = body.as_object() {
        for (key, item) in fields {
            value[key] = item.clone();
        }
    }
    value
}

fn context_warned(dir: &Path, session: &str) -> u8 {
    with_session_store(dir, session, false, |store| {
        store.session_mut(session).context_warned
    })
}

fn context_advisory(dir: &Path, session: &str, body: Value) -> String {
    let (out, hint) =
        crate::hook_state::run_hook_post(dir, None, true, Some(&context_payload(session, body)));
    assert_eq!(out.decision, hkit_core::Decision::Allow);
    hint.map(|h| h.text).unwrap_or_default()
}

// SPEC-H19:AC-4 (updated for SPEC-H47 T03 ceiling: tokens caps the base)
#[test]
fn context_budget_model_window() -> Result<(), String> {
    let cfg =
        "version: 1\nproject_name: cb-model\ncontext_budget:\n  tokens: 300000\n  warn_at: [0.5]\n";
    let dir = context_repo("ctx-model", cfg);
    let model = "cent-ai/deepseek-v4.1-flash-free";

    // A reported window 100000 < tokens 300000 => base = 100000 (window binds).
    // 60000 is 60% of 100000, crosses 0.5.
    let text = context_advisory(
        &dir,
        "s-window",
        json!({"context_tokens": 60000, "context_model": model, "context_window": 100000}),
    );
    assert!(text.contains("100000"), "reported window: {text}");
    assert!(text.contains(model), "model in advisory: {text}");
    assert!(
        !text.contains("budget;"),
        "window binds, no budget wording: {text}"
    );
    assert_eq!(text.matches("context-budget").count(), 1, "{text}");
    assert_eq!(context_warned(&dir, "s-window"), 1);
    let repeat = context_advisory(
        &dir,
        "s-window",
        json!({"context_tokens": 60000, "context_model": model, "context_window": 100000}),
    );
    assert!(
        !repeat.contains("context-budget"),
        "advisory once: {repeat}"
    );

    // Without a window: base = tokens = 300000. 60000 is 20% of 300000, below 0.5.
    let text = context_advisory(
        &dir,
        "s-fallback",
        json!({"context_tokens": 60000, "context_model": model}),
    );
    assert!(!text.contains("context-budget"), "below fallback: {text}");
    assert_eq!(context_warned(&dir, "s-fallback"), 0);

    // harness.yaml `windows` supplies the per-model window (100000 < tokens 300000).
    // base = 100000 (window binds). 60000 is 60% of 100000, crosses 0.5.
    let windows_cfg = "version: 1\nproject_name: cb-windows\ncontext_budget:\n  tokens: 300000\n  warn_at: [0.5]\n  windows:\n    deepseek-v4.1-flash: 100000\n";
    let windows_dir = context_repo("ctx-model-windows", windows_cfg);
    let text = context_advisory(
        &windows_dir,
        "s-windows",
        json!({"context_tokens": 60000, "context_model": model}),
    );
    assert!(text.contains("100000"), "configured window: {text}");
    assert!(text.contains("deepseek-v4.1-flash"), "matched key: {text}");
    assert!(
        !text.contains("budget;"),
        "window binds, no budget wording: {text}"
    );

    // A Claude transcript's model and count beat any payload fields.
    // Built-in window 1_000_000 > tokens 300000 => base = 300000 (tokens binds).
    // 50% of 300000 = 150000 threshold.
    let transcript = dir.join("claude.jsonl");
    let claude = |tokens: u64| {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"model\":\"claude-opus-5-5\",\"usage\":{{\"input_tokens\":{tokens},\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}}}}"
        )
    };
    // 100000 tokens = 33% of base 300000, below 0.5
    fs::write(&transcript, format!("{}\n", claude(100_000))).map_err(|e| e.to_string())?;
    let text = context_advisory(
        &dir,
        "s-claude-low",
        json!({"context_tokens": 60000, "context_model": model, "context_window": 100000,
               "transcript_path": transcript.to_string_lossy()}),
    );
    assert!(
        !text.contains("context-budget"),
        "33% of capped base 300000: {text}"
    );
    assert_eq!(context_warned(&dir, "s-claude-low"), 0);

    // 200000 tokens = 67% of base 300000, crosses 0.5
    fs::write(&transcript, format!("{}\n", claude(200_000))).map_err(|e| e.to_string())?;
    let text = context_advisory(
        &dir,
        "s-claude-high",
        json!({"context_tokens": 60000, "context_model": model, "context_window": 100000,
               "transcript_path": transcript.to_string_lossy()}),
    );
    // Window binds wording: "300000 budget; window 1000000"
    assert!(
        text.contains("300000 budget; window 1000000"),
        "capped wording: {text}"
    );
    assert!(text.contains("claude-opus-5-5"), "transcript model: {text}");
    assert!(!text.contains(model), "payload model must lose: {text}");

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&windows_dir);
    Ok(())
}

// Write-thrash behavior via raw tool payloads.
fn write_payload(session: &str, path: &str, content: &str) -> Value {
    json!({
        "session_id": session,
        "tool_name": "write",
        "tool_input": {"filePath": path, "content": content}
    })
}

// SPEC-H33:AC-3 — deny at the third identical write with the exact rule, reason and remediation.
#[test]
fn third_identical_write_is_denied_with_exact_rule_reason_and_remediation() {
    let dir = repo("write-deny");
    let p = write_payload("s1", "src/a.rs", "pub fn alpha() {}\n");
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    let denied = pre_decision(&dir, Some(&p), false);
    assert!(denied.is_some());
    if let Some(d) = denied {
        assert_eq!(d.rule_id, "HG-LOOP-WRITE-3X");
        assert_eq!(
            d.reason,
            "'src/a.rs' was written 3x with identical content since your last verify/last change"
        );
        assert_eq!(
            d.remediation.as_deref(),
            Some("Run 'hkit verify --diff --repo .' to clear the loop, or write genuinely different content.")
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

// Write-thrash behavior via raw tool payloads.
#[test]
fn different_content_or_path_or_missing_content_does_not_deny_writes() {
    let dir = repo("write-variants");
    let a = write_payload("s1", "src/a.rs", "alpha");
    let b = write_payload("s1", "src/a.rs", "beta");
    assert!(pre_decision(&dir, Some(&a), false).is_none());
    assert!(pre_decision(&dir, Some(&b), false).is_none());
    assert!(pre_decision(&dir, Some(&a), false).is_none());
    let other_path = write_payload("s1", "src/b.rs", "alpha");
    assert!(pre_decision(&dir, Some(&other_path), false).is_none());
    let no_content = json!({
        "session_id": "s1",
        "tool_name": "write",
        "tool_input": {"filePath": "src/a.rs"}
    });
    assert!(write_signature_from_payload(&dir, Some(&no_content)).is_none());
    assert!(pre_decision(&dir, Some(&no_content), false).is_none());
    let _ = fs::remove_dir_all(&dir);
}

// Signature extraction from raw args.
fn assert_write_sig(root: &Path, payload: &Value, expected_path: &str, expected_content: &str) {
    let sig = write_signature_from_payload(root, Some(payload));
    assert!(sig.is_some(), "expected write signature for {payload}");
    if let Some(sig) = sig {
        assert_eq!(sig.path, expected_path);
        assert_eq!(
            sig.content_hash,
            blake3::hash(expected_content.as_bytes())
                .to_hex()
                .to_string()
        );
        assert_eq!(
            hkit_core::loop_guard::write_signature_key(&sig),
            format!("{}|{}|{}", sig.tool, sig.path, sig.content_hash)
        );
    }
}

// SPEC-H33:AC-2 — extraction covers every mutating content source and normalizes the path.
#[test]
fn write_signature_extraction_covers_all_mutating_content_sources() {
    let root = Path::new("/repo");
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-old\n+new\n*** End Patch";
    assert_write_sig(
        root,
        &json!({"tool_name": "apply_patch", "tool_input": {"patch_text": patch}}),
        "src/a.rs",
        patch,
    );
    assert_write_sig(
        root,
        &json!({"tool_name": "write", "tool_input": {"filePath": "src/a.rs", "content": "c1"}}),
        "src/a.rs",
        "c1",
    );
    assert_write_sig(
        root,
        &json!({"tool_name": "write_file", "tool_input": {"file_path": "src/a.rs", "text": "c2"}}),
        "src/a.rs",
        "c2",
    );
    assert_write_sig(
        root,
        &json!({"tool_name": "edit", "tool_input": {"filePath": "src/a.rs", "new_string": "c3"}}),
        "src/a.rs",
        "c3",
    );
    assert_write_sig(
        root,
        &json!({"tool_name": "replace_file_content", "tool_input": {"filePath": "src/a.rs", "new_str": "c4"}}),
        "src/a.rs",
        "c4",
    );
    let edits = json!([{"old_string": "a", "new_string": "b"}]);
    assert_write_sig(
        root,
        &json!({"tool_name": "multiedit", "tool_input": {"filePath": "src/a.rs", "edits": edits}}),
        "src/a.rs",
        &edits.to_string(),
    );
    assert_write_sig(
        root,
        &json!({"tool_name": "notebookedit", "tool_input": {"notebook_path": "src/a.rs", "new_source": "c5"}}),
        "src/a.rs",
        "c5",
    );
    assert!(write_signature_from_payload(
        root,
        Some(
            &json!({"tool_name": "read", "tool_input": {"filePath": "src/a.rs", "content": "c1"}})
        )
    )
    .is_none());
}

// SPEC-H33:AC-4 — after two denies the escape grants one write, then the lock re-engages.
#[test]
fn two_write_denies_grant_escape_then_lock_reengages() {
    let dir = repo("write-escape");
    let p = write_payload("s1", "src/a.rs", "alpha");
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    assert!(pre_decision(&dir, Some(&p), false).is_some());
    assert!(pre_decision(&dir, Some(&p), false).is_some());
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    assert!(pre_decision(&dir, Some(&p), false).is_some());
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H33:AC-5 — write-thrash counters are cleared in every session shard on a PASS.
#[test]
fn reset_all_write_thrash_clears_every_session_shard() {
    let dir = repo("write-reset");
    let p1 = write_payload("s1", "src/a.rs", "alpha");
    let p2 = write_payload("s2", "src/b.rs", "beta");
    let _ = pre_decision(&dir, Some(&p1), false);
    let _ = pre_decision(&dir, Some(&p2), false);
    let counts = |dir: &Path| -> Vec<usize> {
        ["s1", "s2"]
            .iter()
            .map(|s| {
                with_session_store(dir, s, false, |store| {
                    store.session_mut(s).write_thrash_counts.len()
                })
            })
            .collect()
    };
    assert_eq!(counts(&dir), vec![1, 1]);
    reset_all_write_thrash(&dir);
    assert_eq!(counts(&dir), vec![0, 0]);
    let _ = pre_decision(&dir, Some(&p1), false);
    let _ = pre_decision(&dir, Some(&p1), false);
    assert!(pre_decision(&dir, Some(&p1), false).is_some());
    let _ = fs::remove_dir_all(&dir);
}

// Regression: PostToolUse `reset_path` must not wipe `write_thrash_counts`.
#[test]
fn interleaved_pre_and_post_hooks_deny_third_identical_write_and_preserve_escape() {
    let dir = repo("write-pre-post");
    let p = write_payload("s1", "board.js", "const x = 1;\n");
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(&p));
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(&p));
    let denied = pre_decision(&dir, Some(&p), false);
    assert_eq!(
        denied.as_ref().map(|d| d.rule_id.as_str()),
        Some("HG-LOOP-WRITE-3X")
    );
    // Second deny unlocks one escape write, then the 3x lock re-engages across post.
    assert!(pre_decision(&dir, Some(&p), false).is_some());
    assert!(pre_decision(&dir, Some(&p), false).is_none());
    let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(&p));
    assert!(pre_decision(&dir, Some(&p), false).is_some());
    let _ = fs::remove_dir_all(&dir);
}

// Changing content on the same path resets stale hashes; other paths stay isolated.
#[test]
fn content_change_clears_prior_write_hash_for_same_path_only() {
    let dir = repo("write-content-change");
    let a1 = write_payload("s1", "src/a.rs", "alpha");
    let a2 = write_payload("s1", "src/a.rs", "beta");
    let b1 = write_payload("s1", "src/b.rs", "other");
    let run_ok = |payload: &Value| {
        assert!(pre_decision(&dir, Some(payload), false).is_none());
        let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(payload));
    };
    run_ok(&a1);
    run_ok(&a1);
    run_ok(&b1);
    run_ok(&b1);
    run_ok(&a2);
    // Different content on src/a.rs leaves src/b.rs intact.
    assert_eq!(
        pre_decision(&dir, Some(&b1), false)
            .as_ref()
            .map(|d| d.rule_id.as_str()),
        Some("HG-LOOP-WRITE-3X")
    );
    // Returning to "alpha" starts at 1, not 3, because "beta" replaced it on src/a.rs.
    run_ok(&a1);
    run_ok(&a1);
    assert_eq!(
        pre_decision(&dir, Some(&a1), false)
            .as_ref()
            .map(|d| d.rule_id.as_str()),
        Some("HG-LOOP-WRITE-3X")
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H47:AC-2
#[test]
fn spec_h47_ac2_context_line_names_agent_and_model() -> Result<(), String> {
    use std::env;

    let _env_lock = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let saved_agent = env::var("ORCA_AGENT").ok();
    let saved_workspace = env::var("ORCA_WORKSPACE_ID").ok();
    let saved_terminal = env::var("ORCA_TERMINAL_HANDLE").ok();
    let saved_session = env::var("ORCA_AGENT_SESSION_ID").ok();

    let restore = || {
        match saved_agent {
            Some(v) => env::set_var("ORCA_AGENT", v),
            None => env::remove_var("ORCA_AGENT"),
        }
        match saved_workspace {
            Some(v) => env::set_var("ORCA_WORKSPACE_ID", v),
            None => env::remove_var("ORCA_WORKSPACE_ID"),
        }
        match saved_terminal {
            Some(v) => env::set_var("ORCA_TERMINAL_HANDLE", v),
            None => env::remove_var("ORCA_TERMINAL_HANDLE"),
        }
        match saved_session {
            Some(v) => env::set_var("ORCA_AGENT_SESSION_ID", v),
            None => env::remove_var("ORCA_AGENT_SESSION_ID"),
        }
    };

    env::remove_var("ORCA_AGENT");
    env::remove_var("ORCA_WORKSPACE_ID");
    env::remove_var("ORCA_TERMINAL_HANDLE");
    env::remove_var("ORCA_AGENT_SESSION_ID");

    let cfg =
        "version: 1\nproject_name: ctx\ncontext_budget:\n  tokens: 1000000\n  warn_at: [0.5]\n";
    let dir = context_repo("ctx-agent", cfg);

    let transcript = dir.join("claude.jsonl");
    let claude_line = "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":600000,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}\n";
    fs::write(&transcript, claude_line).map_err(|e| e.to_string())?;

    let norm_payload = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "test-session",
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"},
        "transcript_path": transcript.to_string_lossy()
    });

    let call_context_line = |session: &str, host_agent: Option<&str>| -> Option<String> {
        let norm = hkit_core::normalize_hook_payload(&norm_payload);
        crate::loop_guard_state::context_line(
            &dir,
            session,
            &norm,
            crate::loop_guard_state::ContextSlot::Agent,
            host_agent,
        )
    };

    // 1. ORCA_AGENT=claude with ORCA_WORKSPACE_ID set gives --agent claude --model <fixture model>
    env::set_var("ORCA_AGENT", "claude");
    env::set_var("ORCA_WORKSPACE_ID", "test-workspace");
    let text = call_context_line("test-1", None).ok_or("expected advisory")?;
    assert!(
        text.contains("--agent claude --model claude-opus-5-5"),
        "test 1: {text}"
    );
    assert!(
        text.contains("Do not switch agent or model"),
        "test 1: {text}"
    );

    // 2. unset with host_agent None gives today's text
    env::remove_var("ORCA_AGENT");
    env::remove_var("ORCA_WORKSPACE_ID");
    let text = call_context_line("test-2", None).ok_or("expected advisory")?;
    let expected = "[hkit] context-budget: ~600000 tokens in context (60% of 1000000 for claude-opus-5-5). Write .storage/handoff/HANDOFF.md and continue in a new session.";
    assert_eq!(text, expected, "test 2: got {text}");

    // 3. ORCA_AGENT='claude; rm -rf ~' gives today's text (invalid agent)
    env::set_var("ORCA_AGENT", "claude; rm -rf ~");
    env::set_var("ORCA_WORKSPACE_ID", "test-workspace");
    let text = call_context_line("test-3", None).ok_or("expected advisory")?;
    assert_eq!(text, expected, "test 3: got {text}");

    // 4. ORCA_AGENT=--focus gives today's text (invalid agent, starts with -)
    env::set_var("ORCA_AGENT", "--focus");
    env::set_var("ORCA_WORKSPACE_ID", "test-workspace");
    let text = call_context_line("test-4", None).ok_or("expected advisory")?;
    assert_eq!(text, expected, "test 4: got {text}");

    // 5. ORCA_AGENT unset, host_agent Some("claude") and ORCA_WORKSPACE_ID=w gives --agent claude
    env::remove_var("ORCA_AGENT");
    env::set_var("ORCA_WORKSPACE_ID", "w");
    let text = call_context_line("test-5", Some("claude")).ok_or("expected advisory")?;
    assert!(
        text.contains("--agent claude --model claude-opus-5-5"),
        "test 5: {text}"
    );
    assert!(
        text.contains("Do not switch agent or model"),
        "test 5: {text}"
    );

    // 6. a model of unknown gives today's text
    env::remove_var("ORCA_AGENT");
    env::remove_var("ORCA_WORKSPACE_ID");
    let unknown_transcript = dir.join("claude_unknown.jsonl");
    let unknown_line = "{\"type\":\"assistant\",\"message\":{\"model\":\"unknown\",\"usage\":{\"input_tokens\":600000,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}\n";
    fs::write(&unknown_transcript, unknown_line).map_err(|e| e.to_string())?;
    let norm_unknown = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "test-session-2",
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"},
        "transcript_path": unknown_transcript.to_string_lossy()
    });
    let norm_u = hkit_core::normalize_hook_payload(&norm_unknown);
    let text = crate::loop_guard_state::context_line(
        &dir,
        "test-6",
        &norm_u,
        crate::loop_guard_state::ContextSlot::Agent,
        Some("claude"),
    );
    let text = text.ok_or("expected advisory")?;
    let expected_unknown = "[hkit] context-budget: ~600000 tokens in context (60% of 1000000). Write .storage/handoff/HANDOFF.md and continue in a new session.";
    assert_eq!(text, expected_unknown, "test 6: got {text}");

    restore();
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

// SPEC-H47:AC-6 - merge_post_hints must not misinterpret '|' in loop warnings as context advisory tag
#[test]
fn spec_h47_ac6_merge_post_hints_pipe_in_loop_warning() -> Result<(), String> {
    use crate::hints::HintDelivery;
    use crate::loop_guard_state::merge_post_hints;

    // A loop warning containing '|' (e.g., from a shell pipe in a failing command)
    let mut hint: Option<HintDelivery> = None;
    let loop_warnings = vec!["x | y".to_string()];
    let post_check: Option<String> = None;
    let context: Option<(u8, String)> = None;

    merge_post_hints(
        &mut hint,
        loop_warnings.into_iter().chain(post_check),
        context,
    );

    let hint = hint.ok_or("expected hint")?;
    assert_eq!(
        hint.kind, "loop_guard",
        "kind must be loop_guard: {}",
        hint.kind
    );
    assert_eq!(hint.id, "loop_guard", "id must be loop_guard: {}", hint.id);
    assert_eq!(hint.text, "x | y", "text must be preserved: {}", hint.text);
    assert!(hint.paths.is_empty(), "paths must be empty");

    Ok(())
}

// SPEC-H54:AC-1 — the advisory lives in context_advice.rs and the store stays under the cap.
#[test]
fn context_advisory_is_split_out_of_the_store() {
    let store = include_str!("loop_guard_state.rs");
    let advice = include_str!("context_advice.rs");
    let lines = store.lines().count();
    assert!(lines <= 560, "loop_guard_state.rs has {lines} lines");
    for item in [
        "ContextSlot",
        "context_advisory",
        "context_line",
        "merge_post_hints",
    ] {
        assert!(advice.contains(item), "context_advice.rs is missing {item}");
    }
    assert!(
        !store.contains("fn context_advisory"),
        "the advisory still defines its text in the store"
    );
}

// SPEC-H33:AC-1 — an old shard without `write_thrash_counts` still parses, and the
// write key is `tool|path|hash`.
#[test]
fn spec_h33_ac1_old_shard_parses_without_write_thrash_counts() -> Result<(), String> {
    let old = r#"{"sessions":{"s1":{"day":"2026-12-01","recent":[],"exact_counts":{},"file_read_counts":{},"block_counts":{}}}}"#;
    let store: LoopGuardStore = serde_json::from_str(old).map_err(|e| e.to_string())?;
    let state = store.sessions.get("s1").ok_or("missing session s1")?;
    assert!(state.write_thrash_counts.is_empty());
    assert!(state.write_block_counts.is_empty());
    let sig = WriteSignature::new("write", "src/a.rs", "abc");
    assert_eq!(
        hkit_core::loop_guard::write_signature_key(&sig),
        "write|src/a.rs|abc"
    );
    Ok(())
}

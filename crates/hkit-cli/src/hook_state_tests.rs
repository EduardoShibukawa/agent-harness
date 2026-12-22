use super::*;
use serde_json::json;
use std::ffi::OsString;
use std::sync::MutexGuard;

/// Hold ENV_LOCK and force `HKIT_AUTO_VERIFY=0` for deterministic cap tests.
struct EnvOff {
    _guard: MutexGuard<'static, ()>,
    saved_auto: Option<OsString>,
    saved_require: Option<OsString>,
}

impl EnvOff {
    fn new(auto: &str, require_edit: Option<&str>) -> EnvOff {
        let guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let saved_auto = std::env::var_os("HKIT_AUTO_VERIFY");
        let saved_require = std::env::var_os("HKIT_REQUIRE_EDIT");
        std::env::set_var("HKIT_AUTO_VERIFY", auto);
        match require_edit {
            Some(v) => std::env::set_var("HKIT_REQUIRE_EDIT", v),
            None => std::env::remove_var("HKIT_REQUIRE_EDIT"),
        }
        EnvOff {
            _guard: guard,
            saved_auto,
            saved_require,
        }
    }
}

impl Drop for EnvOff {
    fn drop(&mut self) {
        match &self.saved_auto {
            Some(v) => std::env::set_var("HKIT_AUTO_VERIFY", v),
            None => std::env::remove_var("HKIT_AUTO_VERIFY"),
        }
        match &self.saved_require {
            Some(v) => std::env::set_var("HKIT_REQUIRE_EDIT", v),
            None => std::env::remove_var("HKIT_REQUIRE_EDIT"),
        }
    }
}

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-post-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join(".storage"));
    let _ = fs::create_dir_all(dir.join("docs"));
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn alpha() -> u8 { 1 }\n");
    let _ = fs::write(dir.join(".storage/jit_context.json"), "seed");
    dir
}

#[test]
fn post_hook_skips_jit_refresh_for_read_tools() {
    let dir = temp_repo("read");
    let payload = json!({"tool_name": "READ", "tool_input": {"filePath": "src/a.rs"}});
    let (decision, _) = run_hook_post(&dir, None, true, Some(&payload));
    assert_eq!(decision.decision, hkit_core::Decision::Allow);
    let raw = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
    assert_eq!(raw, "seed", "read tool must not overwrite JIT state");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn post_hook_refreshes_jit_for_mutating_tools() {
    let dir = temp_repo("edit");
    let payload = json!({"tool_name": "edit", "tool_input": {"filePath": "src/a.rs"}});
    let (decision, _) = run_hook_post(&dir, None, true, Some(&payload));
    assert_eq!(decision.decision, hkit_core::Decision::Allow);
    let raw = fs::read_to_string(dir.join(".storage/jit_context.json")).unwrap_or_default();
    let bundle: hkit_core::JitContextBundle = serde_json::from_str(&raw).unwrap_or_default();
    assert!(
        bundle.changed_files.iter().any(|f| f == "src/a.rs"),
        "edit tool must refresh JIT state: {raw}"
    );
    assert!(bundle
        .symbols
        .iter()
        .any(|s| s.signature.contains("pub fn alpha")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn jit_gate_covers_omitted_mutating_read_only_and_unknown_tools() {
    assert!(should_refresh_jit(None), "legacy payloads keep refreshing");
    assert!(should_refresh_jit(Some("PATCH")));
    assert!(should_refresh_jit(Some("multi_replace_file_content")));
    assert!(!should_refresh_jit(Some("Read")));
    assert!(!should_refresh_jit(Some("grep_search")));
    assert!(!should_refresh_jit(Some("bash")), "unknown tools skip");
}

fn git_repo(tag: &str) -> PathBuf {
    git_repo_with(tag, &[])
}

fn git_repo_with(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = temp_repo(tag);
    assert!(is_working_tree_dirty(&dir), "non-git fixture must be dirty");
    for (rel, text) in files {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, text);
    }
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "t@e.st"],
        vec!["config", "user.name", "T"],
    ] {
        let (ok, out) = run_cmd_in(&dir, "git", &args);
        assert!(ok, "git {args:?} failed: {out}");
    }
    let (ok, out) = run_cmd_in(&dir, "git", &["add", "."]);
    assert!(ok, "git add failed: {out}");
    let (ok, out) = run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init", "--no-verify"]);
    assert!(ok, "git commit failed: {out}");
    dir
}

#[test]
fn stop_cap_clean_tree_scoped_allows_without_receipt() {
    // HKIT_REQUIRE_EDIT is process-wide: the zero-edit tests below set it to 1
    // under ENV_LOCK, so this test must hold the lock and pin it unset too.
    let _env = EnvOff::new("0", None);
    let dir = git_repo("cap-clean");
    let payload = json!({"require_dirty": true, "session_id": "s1"});
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload)),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-CLEAN-TREE");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_unscoped_preserves_deny() {
    let _env = EnvOff::new("0", None);
    let dir = git_repo("cap-unscoped");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&json!({}))),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Deny);
    assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_exhaustion_allows_after_three_denies() {
    let _env = EnvOff::new("0", None);
    let dir = git_repo("cap-exhaust");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let payload = json!({"session_id": "s-exhaust"});
    for expected in ["HG-STOP-NO-RECEIPT", "HG-STOP-NO-RECEIPT"] {
        let d = evaluate_stop_with_cap(
            &dir,
            Some(&normalize_hook_payload(&payload)),
            3600,
            &Default::default(),
        )
        .0;
        assert_eq!(d.rule_id, expected);
    }
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload)),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-UNSATISFIED");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_consecutive_active_streak_survives_tree_churn() {
    let _env = EnvOff::new("0", None);
    let dir = git_repo("cap-active");
    let payload = json!({"session_id": "s-active", "stop_hook_active": true});
    let norm = normalize_hook_payload(&payload);
    for i in 0..5 {
        // Changing content changes tree_hash, resetting the per-tree cap but
        // not the consecutive active streak.
        let _ = fs::write(dir.join("new.txt"), format!("dirty {i}\n"));
        let d = evaluate_stop_with_cap(&dir, Some(&norm), 3600, &Default::default()).0;
        assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT", "active stop {i}");
    }
    let d = evaluate_stop_with_cap(&dir, Some(&norm), 3600, &Default::default()).0;
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-UNSATISFIED");
    assert!(d.reason.contains("consecutive stop_hook_active=6/5"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_receipt_gate_skips_non_receipt_commands() {
    let dir = git_repo("pre-nonreceipt");
    assert!(pre_receipt_gate(&dir, "git status --porcelain").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_receipt_gate_remaps_stop_rule_for_commit() {
    let dir = git_repo("pre-commit");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let gated = pre_receipt_gate(&dir, "git commit -m 'wip'");
    assert_eq!(
        gated.map(|d| d.rule_id),
        Some("HG-COMMIT-NO-RECEIPT".to_string())
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_receipt_gate_follows_git_dash_c_target() {
    let root = git_repo("pre-dashc-root");
    let alt = git_repo("pre-dashc-alt");
    let _ = fs::write(alt.join("harness.yaml"), "name: hkit\n");
    let _ = fs::write(alt.join("new.txt"), "dirty\n");
    let gated = pre_receipt_gate(&root, &format!("git -C {} commit -m 'wip'", alt.display()));
    assert_eq!(
        gated.map(|d| d.rule_id),
        Some("HG-COMMIT-NO-RECEIPT".to_string())
    );
    let outside = git_repo("pre-dashc-outside");
    let _ = fs::write(root.join("new.txt"), "dirty\n");
    let out_cmd = format!("git -C {} commit -m 'wip'", outside.display());
    assert!(pre_receipt_gate(&root, &out_cmd).is_none());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&alt);
}

#[test]
fn pre_command_extraction_covers_flag_and_payload_shapes() {
    assert_eq!(
        extract_pre_command(Some("git commit"), None).as_deref(),
        Some("git commit")
    );
    let payload = json!({"tool_input": {"command": "git commit -m 'a'"}});
    assert_eq!(
        extract_pre_command(None, Some(&payload)).as_deref(),
        Some("git commit -m 'a'")
    );
    let payload = json!({"toolCall": {"args": {"CommandLine": "orca orchestration send"}}});
    assert_eq!(
        extract_pre_command(None, Some(&payload)).as_deref(),
        Some("orca orchestration send")
    );
    assert!(extract_pre_command(None, None).is_none());
}

// SPEC-H08:AC-4 — every dirty path on the docs allowlist needs no code receipt.
#[test]
fn docs_only_change_passes_stop_without_receipt() {
    let dir = git_repo("docs-stop");
    let _ = fs::write(dir.join("docs/x.md"), "# x\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-ONLY");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — one code path keeps the full receipt requirement.
#[test]
fn code_change_with_docs_still_requires_receipt() {
    let dir = git_repo("docs-code");
    let _ = fs::write(dir.join("docs/x.md"), "# x\n");
    let _ = fs::write(dir.join("src/a.rs"), "pub fn alpha() -> u8 { 2 }\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — a rename contributes both paths, so code-to-docs stays code.
#[test]
fn rename_from_code_to_docs_still_requires_receipt() {
    let dir = git_repo("docs-rename");
    let _ = fs::create_dir_all(dir.join("docs"));
    let (ok, out) = run_cmd_in(&dir, "git", &["mv", "src/a.rs", "docs/x.md"]);
    assert!(ok, "git mv failed: {out}");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — skills/ is code, even though SKILL.md is markdown.
#[test]
fn skill_doc_alone_is_not_docs_only() {
    let dir = git_repo("docs-skill");
    let _ = fs::create_dir_all(dir.join("skills/x"));
    let _ = fs::write(dir.join("skills/x/SKILL.md"), "# skill\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — a dirty CLAUDE.md must stay inside the configured line budget.
#[test]
fn docs_only_claude_md_over_budget_is_denied() {
    let cfg = "version: 1\nproject_name: t\nslop_budget:\n  claude_md_max_lines: 3\n";
    let dir = git_repo_with("docs-budget", &[("harness.yaml", cfg)]);
    let _ = fs::write(dir.join("CLAUDE.md"), "# a\n# b\n# c\n# d\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-CLAUDE-MD");
    let _ = fs::write(dir.join("CLAUDE.md"), "# a\n# b\n# c\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-ONLY");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-3 — a dirty root AGENTS.md is budgeted and named in the deny.
#[test]
fn docs_only_agents_md_over_budget_is_denied_by_name() {
    let cfg = "version: 1\nproject_name: t\nslop_budget:\n  claude_md_max_lines: 3\n";
    let dir = git_repo_with("docs-agents-budget", &[("harness.yaml", cfg)]);
    let _ = fs::write(dir.join("AGENTS.md"), "# a\n# b\n# c\n# d\n");
    let dirty = vec!["AGENTS.md".to_string()];
    let d = docs_only_stop_decision(&dir, &dirty);
    assert_eq!(d.decision, hkit_core::Decision::Deny);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-CLAUDE-MD");
    assert!(
        d.reason.contains("AGENTS.md"),
        "reason must name AGENTS.md: {}",
        d.reason
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-3 — a dirty root CLAUDE.md stays budgeted under the same rule id.
#[test]
fn docs_only_claude_md_over_budget_still_denied() {
    let cfg = "version: 1\nproject_name: t\nslop_budget:\n  claude_md_max_lines: 3\n";
    let dir = git_repo_with("docs-claude-budget", &[("harness.yaml", cfg)]);
    let _ = fs::write(dir.join("CLAUDE.md"), "# a\n# b\n# c\n# d\n");
    let dirty = vec!["CLAUDE.md".to_string()];
    let d = docs_only_stop_decision(&dir, &dirty);
    assert_eq!(d.decision, hkit_core::Decision::Deny);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-CLAUDE-MD");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-3 — both instruction files within budget keep the docs-only allow.
#[test]
fn docs_only_instruction_files_within_budget_are_allowed() {
    let cfg = "version: 1\nproject_name: t\nslop_budget:\n  claude_md_max_lines: 3\n";
    let dir = git_repo_with("docs-instr-ok", &[("harness.yaml", cfg)]);
    let _ = fs::write(dir.join("AGENTS.md"), "# a\n# b\n");
    let _ = fs::write(dir.join("CLAUDE.md"), "# c\n");
    let dirty = vec!["AGENTS.md".to_string(), "CLAUDE.md".to_string()];
    let d = docs_only_stop_decision(&dir, &dirty);
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-ONLY");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H30:AC-3 — only root instruction files are budgeted; a subdir one is ignored.
#[test]
fn docs_only_subdirectory_agents_md_is_not_budgeted() {
    let cfg = "version: 1\nproject_name: t\nslop_budget:\n  claude_md_max_lines: 3\n";
    let dir = git_repo_with("docs-agents-sub", &[("harness.yaml", cfg)]);
    let _ = fs::create_dir_all(dir.join("sub"));
    let _ = fs::write(dir.join("sub/AGENTS.md"), "# a\n# b\n# c\n# d\n");
    let dirty = vec!["sub/AGENTS.md".to_string()];
    let d = docs_only_stop_decision(&dir, &dirty);
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-ONLY");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — an invalid config denies a docs-only stop.
#[test]
fn docs_only_invalid_config_is_denied() {
    let dir = git_repo_with(
        "docs-config",
        &[("harness.yaml", "version: 9\nproject_name: t\n")],
    );
    let _ = fs::write(dir.join("docs/x.md"), "# x\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-CONFIG");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — docs/tasks/ opts the docs-only stop into the in-process contract.
#[test]
fn docs_only_contract_failure_is_denied() {
    let spec = "---\nid: SPEC-DEMO\nstatus: active\nhorizon: V1\nacs:\n  - AC-1\nadrs:\n  - ADR-H99\n---\n# Demo\n";
    let dir = git_repo_with(
        "docs-contract",
        &[
            ("VISION_AND_MVP.md", "| **V1** | milestone |\n"),
            ("docs/specs/demo.md", spec),
            ("docs/tasks/.keep", "task marker\n"),
        ],
    );
    let _ = fs::write(dir.join("docs/x.md"), "# x\n");
    let d = run_hook_stop(&dir, 3600);
    assert_eq!(d.rule_id, "HG-STOP-DOCS-CONTRACT");
    assert!(d.reason.contains("ADR-H99"), "{}", d.reason);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-4 — the commit pre-hook shares run_hook_stop, so docs-only passes.
#[test]
fn docs_only_commit_passes_pre_receipt_gate() {
    let dir = git_repo("docs-commit");
    let _ = fs::write(dir.join("docs/x.md"), "# x\n");
    assert!(pre_receipt_gate(&dir, "git commit -m x").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn staged_verify_then_commit_passes_pre_receipt_gate_on_dirty_code_tree() {
    // SPEC-H09:AC-3
    let dir = git_repo("verify-commit-staged");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    assert!(pre_receipt_gate(
        &dir,
        "git add new.txt && hkit verify --diff && git commit -m x"
    )
    .is_none());
    assert_eq!(
        pre_receipt_gate(
            &dir,
            "git add -f new.txt && hkit verify --diff && git commit -m x"
        )
        .map(|d| d.rule_id),
        Some("HG-COMMIT-NO-RECEIPT".to_string())
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H08:AC-5 — exactly verify-then-commit bypasses the commit receipt gate.
#[test]
fn verify_then_commit_passes_pre_receipt_gate_on_dirty_code_tree() {
    let dir = git_repo("verify-commit");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    for cmd in [
        "hkit verify --diff && git commit -m x",
        "hkit verify --diff --ratchet --layer all && git commit -m x",
    ] {
        assert!(pre_receipt_gate(&dir, cmd).is_none(), "{cmd}");
    }
    for cmd in ["hkit verify --help && git commit -m x", "git commit -m x"] {
        assert_eq!(
            pre_receipt_gate(&dir, cmd).map(|d| d.rule_id),
            Some("HG-COMMIT-NO-RECEIPT".to_string()),
            "{cmd}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H14:AC-4
#[test]
fn context_budget_advisory_fires_once_per_crossing() {
    let cfg = "version: 1\nproject_name: cb\ncontext_budget:\n  tokens: 1000\n  warn_at: [0.5]\n";
    let dir = git_repo_with("ctx-budget", &[("harness.yaml", cfg)]);
    let transcript = dir.join("transcript.jsonl");
    let assistant = r#"{"type":"assistant","message":{"model":"claude-opus-4","usage":{"input_tokens":200,"cache_read_input_tokens":400,"cache_creation_input_tokens":0}}}"#;
    let _ = fs::write(&transcript, format!("{assistant}\n"));
    let before = fs::read(&transcript).unwrap_or_default();
    let payload = |session: &str, tp: Option<&Path>| {
        let mut value = json!({
            "hook_event_name": "PostToolUse",
            "session_id": session,
            "tool_name": "Read",
            "tool_input": {"file_path": "src/a.rs"},
            "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"}
        });
        if let Some(tp) = tp {
            value["transcript_path"] = json!(tp.to_string_lossy());
        }
        value
    };
    let run = |session: &str, tp: Option<&Path>| {
        let value = payload(session, tp);
        let out = run_hook_post(&dir, None, true, Some(&value));
        let text = out
            .1
            .as_ref()
            .map(|hint| hint.text.clone())
            .unwrap_or_default();
        (out.0.decision, text)
    };
    let advisory = "context-budget";
    let has_advisory = |text: &str| text.contains(advisory);

    let (decision, text) = run("cb-main", Some(&transcript));
    assert_eq!(decision, hkit_core::Decision::Allow);
    assert!(has_advisory(&text), "first crossing: {text}");
    assert!(text.contains("600"), "usage in advisory: {text}");

    let (decision, text) = run("cb-main", Some(&transcript));
    assert_eq!(decision, hkit_core::Decision::Allow);
    assert!(!has_advisory(&text), "repeat must not warn: {text}");

    let compact = json!({"hook_event_name": "PostCompact", "session_id": "cb-main"});
    let _ = run_hook_post(&dir, None, true, Some(&compact));
    let (_, text) = run("cb-main", Some(&transcript));
    assert!(has_advisory(&text), "compaction reset warns again: {text}");

    let (decision, text) = run("cb-no-path", None);
    assert_eq!(decision, hkit_core::Decision::Allow);
    assert!(!has_advisory(&text), "no transcript_path: {text}");
    let missing = dir.join("missing-transcript.jsonl");
    let (decision, text) = run("cb-missing", Some(&missing));
    assert_eq!(decision, hkit_core::Decision::Allow);
    assert!(!has_advisory(&text), "missing file: {text}");
    let user_only = dir.join("transcript-user.jsonl");
    let _ = fs::write(
        &user_only,
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n",
    );
    let (decision, text) = run("cb-user", Some(&user_only));
    assert_eq!(decision, hkit_core::Decision::Allow);
    assert!(!has_advisory(&text), "no qualifying line: {text}");

    let big = dir.join("transcript-tail.jsonl");
    let big_body = format!(
        "{assistant}\n{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"{}\"}}}}\n",
        "x".repeat(300 * 1024)
    );
    let _ = fs::write(&big, big_body);
    let before_big = fs::read(&big).unwrap_or_default();
    let (_, text) = run("cb-tail", Some(&big));
    assert!(has_advisory(&text), "2 MiB tail retry: {text}");

    let _ = run("cb-order", None);
    let (_, text) = run("cb-order", Some(&transcript));
    assert!(text.contains("[hkit loop-guard]"), "loop warning: {text}");
    assert!(has_advisory(&text), "advisory in same text: {text}");
    let guard_at = text.find("[hkit loop-guard]").unwrap_or(usize::MAX);
    let advisory_at = text.find(advisory).unwrap_or(usize::MAX);
    assert!(guard_at < advisory_at, "advisory comes last: {text}");

    assert_eq!(fs::read(&transcript).unwrap_or_default(), before);
    assert_eq!(fs::read(&big).unwrap_or_default(), before_big);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H15:AC-4
#[test]
fn tree_hash_binds_content_not_commits() {
    use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
    use crate::LayerArg;

    let dir = git_repo_with(
        "tree-hash",
        &[
            (
                "harness.yaml",
                "version: 1\nproject_name: tree-hash\nstacks: [rust]\nverify_commands:\n  rust:\n    - echo 1 passed format\n",
            ),
            (
                "Cargo.toml",
                "[package]\nname='fixture'\nversion='0.1.0'\n",
            ),
            ("src/a.rs", "pub fn alpha() -> u8 { 1 }\n"),
            ("sub/b.rs", "pub fn beta() -> u8 { 1 }\n"),
        ],
    );
    // This untracked file stays present for the whole flow.
    let _ = fs::write(dir.join("untracked.txt"), "untracked\n");
    let src = dir.join("src/a.rs");
    let hash = || compute_working_tree_hash(&dir);
    let base = hash();
    assert!(base.starts_with("blake3:"), "{base}");

    // Editing changes the hash; staging and committing that same content do not.
    let _ = fs::write(&src, "pub fn alpha() -> u8 { 2 }\n");
    let edited = hash();
    assert_ne!(edited, base, "an edit must change the hash");
    let (ok, out) = run_cmd_in(&dir, "git", &["add", "src/a.rs"]);
    assert!(ok, "git add failed: {out}");
    assert_eq!(hash(), edited, "git add must not change the content hash");
    let (ok, out) = run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "edit",
        ],
    );
    assert!(ok, "git commit failed: {out}");
    assert_eq!(
        hash(),
        edited,
        "git commit must not change the content hash"
    );

    // A further edit, a deletion and a new untracked file each change the hash.
    let _ = fs::write(&src, "pub fn alpha() -> u8 { 3 }\n");
    assert_ne!(hash(), edited, "an edit must change the hash");
    let (ok, out) = run_cmd_in(&dir, "git", &["checkout", "--", "src/a.rs"]);
    assert!(ok, "git checkout failed: {out}");
    assert_eq!(hash(), edited, "restoring content restores the hash");
    let _ = fs::remove_file(&src);
    assert_ne!(hash(), edited, "a deletion must change the hash");
    let (ok, out) = run_cmd_in(&dir, "git", &["checkout", "--", "src/a.rs"]);
    assert!(ok, "git checkout failed: {out}");
    let extra = dir.join("new-untracked.txt");
    let _ = fs::write(&extra, "new\n");
    assert_ne!(hash(), edited, "a new untracked file must change the hash");
    let _ = fs::remove_file(&extra);
    assert_eq!(hash(), edited, "removing it restores the hash");

    // A repo rooted below the git top level must still see edits to its files.
    let sub_repo = dir.join("sub");
    let sub_base = compute_working_tree_hash(&sub_repo);
    let sub_file = dir.join("sub/b.rs");
    let _ = fs::write(&sub_file, "pub fn beta() -> u8 { 2 }\n");
    assert_ne!(
        compute_working_tree_hash(&sub_repo),
        sub_base,
        "an edit in a subdirectory repo must change its hash"
    );
    let _ = fs::write(&sub_file, "pub fn beta() -> u8 { 1 }\n");

    // Hashing writes no git object, even when the content must be re-hashed.
    let object_count = |root: &Path| -> usize {
        let mut count = 0;
        let mut stack = vec![root.join(".git").join("objects")];
        while let Some(folder) = stack.pop() {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(entry.path());
                } else {
                    count += 1;
                }
            }
        }
        count
    };
    let objects_before = object_count(&dir);
    let _ = hash();
    assert_eq!(
        object_count(&dir),
        objects_before,
        "hashing must not write git objects"
    );

    // A tracked symlink keeps its index entry, not its retargeted content.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = std::env::temp_dir().join(format!("hkit-thash-link-{}", std::process::id()));
        let _ = fs::create_dir_all(&outside);
        let _ = fs::write(outside.join("a"), "AAA\n");
        let _ = fs::write(outside.join("b"), "BBB\n");
        let link = dir.join("link");
        assert!(symlink(outside.join("a"), &link).is_ok(), "symlink failed");
        let (ok, out) = run_cmd_in(&dir, "git", &["add", "link"]);
        assert!(ok, "git add link failed: {out}");
        let (ok, out) = run_cmd_in(&dir, "git", &["commit", "-qm", "link", "--no-verify"]);
        assert!(ok, "git commit link failed: {out}");
        let with_link = hash();
        let _ = fs::remove_file(&link);
        assert!(symlink(outside.join("b"), &link).is_ok(), "retarget failed");
        assert_eq!(
            hash(),
            with_link,
            "a tracked symlink must keep its index entry"
        );
        let _ = fs::remove_dir_all(&outside);
    }

    // A non-git directory hashes the empty list without panicking.
    let stamp = std::process::id();
    let empty_a = std::env::temp_dir().join(format!("hkit-thash-empty-a-{stamp}"));
    let empty_b = std::env::temp_dir().join(format!("hkit-thash-empty-b-{stamp}"));
    let _ = fs::create_dir_all(&empty_a);
    let _ = fs::create_dir_all(&empty_b);
    let empty_hash = compute_working_tree_hash(&empty_a);
    assert!(empty_hash.starts_with("blake3:"), "{empty_hash}");
    assert_eq!(
        compute_working_tree_hash(&empty_b),
        empty_hash,
        "two empty non-git dirs must hash equal"
    );
    let _ = fs::remove_dir_all(&empty_a);
    let _ = fs::remove_dir_all(&empty_b);

    // Full flow: verify a staged change while an untracked file remains, commit,
    // then the scoped Stop gate accepts the receipt because content is unchanged.
    let _ = fs::write(&src, "pub fn alpha() -> u8 { 4 }\n");
    let (ok, out) = run_cmd_in(&dir, "git", &["add", "src/a.rs"]);
    assert!(ok, "git add failed: {out}");
    let opts = VerifyOptions {
        diff: true,
        force: false,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    };
    assert_eq!(run_verify_with(opts, &dir), 0, "verify must pass");
    let receipt: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    assert_eq!(receipt["verdict"], "PASS");
    let (ok, out) = run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "verified",
            "--no-verify",
        ],
    );
    assert!(ok, "git commit failed: {out}");
    assert!(is_working_tree_dirty(&dir), "untracked file must remain");
    let norm = normalize_hook_payload(&json!({"session_id": "s1"}));
    let decision = evaluate_stop_with_cap(&dir, Some(&norm), 3600, &Default::default()).0;
    assert_eq!(decision.rule_id, "HG-STOP-OK", "{}", decision.reason);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H16:AC-3
#[test]
fn context_budget_other_hosts() -> Result<(), String> {
    let cfg =
        "version: 1\nproject_name: cb-hosts\ncontext_budget:\n  tokens: 1000\n  warn_at: [0.5]\n";
    let dir = git_repo_with("ctx-hosts", &[("harness.yaml", cfg)]);
    let transcript = dir.join("claude-transcript.jsonl");
    let assistant = r#"{"type":"assistant","message":{"model":"claude-opus-4","usage":{"input_tokens":600,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#;
    fs::write(&transcript, format!("{assistant}\n")).map_err(|e| e.to_string())?;
    let transcript_before = fs::read(&transcript).map_err(|e| e.to_string())?;

    let warned = |session: &str| -> u8 {
        crate::loop_guard_state::with_session_store(&dir, session, false, |store| {
            store.session_mut(session).context_warned
        })
    };
    let advisory = |payload: &Value| -> String {
        let (out, hint) = run_hook_post(&dir, None, true, Some(payload));
        assert_eq!(out.decision, hkit_core::Decision::Allow);
        hint.map(|h| h.text).unwrap_or_default()
    };

    // OpenCode sends the size directly, with no transcript path.
    let standard = json!({
        "host": "opencode",
        "session_id": "cb-std",
        "context_tokens": 900,
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"}
    });
    let text = advisory(&standard);
    assert!(text.contains("~900 tokens"), "plugin count: {text}");
    assert_eq!(warned("cb-std"), 1);
    let text = advisory(&standard);
    assert!(
        !text.contains("context-budget"),
        "repeat must not warn: {text}"
    );
    assert_eq!(warned("cb-std"), 1);

    // Claude has a transcript, so its count wins over context_tokens.
    let claude = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "cb-claude",
        "context_tokens": 100,
        "transcript_path": transcript.to_string_lossy(),
        "tool_name": "Read",
        "tool_input": {"file_path": "src/a.rs"}
    });
    let text = advisory(&claude);
    assert!(text.contains("~600 tokens"), "transcript must win: {text}");
    assert_eq!(warned("cb-claude"), 1);

    // Antigravity has no additionalContext: no advisory and no level consumed.
    let agy_transcript = dir.join("agy-transcript.jsonl");
    let planner = r#"{"type":"PLANNER_RESPONSE","input_tokens":350,"cache_read_tokens":550}"#;
    fs::write(&agy_transcript, format!("{planner}\n")).map_err(|e| e.to_string())?;
    let agy_before = fs::read(&agy_transcript).map_err(|e| e.to_string())?;
    let agy = json!({
        "hookEventName": "PostToolUse",
        "conversationId": "cb-agy",
        "transcriptPath": agy_transcript.to_string_lossy(),
        "toolCall": {"name": "read_file", "args": {"Path": "src/a.rs"}},
        "tool_response": {"file_content": "pub fn alpha() -> u8 { 1 }\n"}
    });
    let text = advisory(&agy);
    assert!(
        !text.contains("context-budget"),
        "agy gets no advisory: {text}"
    );
    assert_eq!(warned("cb-agy"), 0, "agy must not consume a level");

    assert_eq!(
        fs::read(&transcript).map_err(|e| e.to_string())?,
        transcript_before
    );
    assert_eq!(
        fs::read(&agy_transcript).map_err(|e| e.to_string())?,
        agy_before
    );
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

// SPEC-H38:AC-3 — a `safety` rule and an unknown rule ignore every mode.
#[test]
fn spec_h38_t03c_stop_safety_and_unknown_ignore_every_mode() {
    use hkit_core::features::{rule_mode, FeatureModes, Mode};
    let dir = git_repo("t03c-tamper");
    let _ = fs::create_dir_all(dir.join(".storage/receipts"));
    let receipt = r#"{"receipt_id":"r","git_sha":"abc","working_tree_hash":"blake3:tree","receipt_hash":"blake3:wrong","verdict":"PASS","tests_run":1,"tests_passed":1,"tests_failed":0,"stacks_checked":[],"layers_checked":[],"ratchet_status":"PASS","timestamp_utc":"x","epoch_secs":1000,"command":"hkit verify --diff","summary":"x"}"#;
    let _ = fs::write(dir.join(".storage/receipts/latest.json"), receipt);
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let setters: [fn(&mut FeatureModes, Mode); 5] = [
        |m, v| m.completion_proof = v,
        |m, v| m.anti_loop = v,
        |m, v| m.sdlc_discipline = v,
        |m, v| m.code_quality = v,
        |m, v| m.context_economy = v,
    ];
    for (i, (mode, set)) in [Mode::Off, Mode::Shadow, Mode::Deny]
        .into_iter()
        .flat_map(|m| setters.iter().map(move |s| (m, s)))
        .enumerate()
    {
        let mut modes = FeatureModes::default();
        set(&mut modes, mode);
        let norm = normalize_hook_payload(&json!({"session_id": format!("s-t{i}")}));
        let (d, shadowed) = evaluate_stop_with_cap(&dir, Some(&norm), 3600, &modes);
        assert_eq!(d.rule_id, "HG-STOP-TAMPERED-RECEIPT", "{mode:?} #{i}");
        assert!(d.decision == hkit_core::Decision::Deny && shadowed.is_none());
    }
    let off = FeatureModes {
        completion_proof: Mode::Off,
        anti_loop: Mode::Off,
        sdlc_discipline: Mode::Off,
        code_quality: Mode::Off,
        context_economy: Mode::Off,
    };
    assert_eq!(rule_mode(&off, "HG-STOP-NOT-A-RULE"), Mode::Deny);
    let _ = fs::remove_dir_all(&dir);
}

// Task 3: default (`HKIT_REQUIRE_EDIT` unset or "0") preserves the interactive
// read-only/Q&A behavior: a clean tree always allows.
#[test]
fn require_edit_default_keeps_clean_tree_allow() {
    for value in [None, Some("0")] {
        let _env = EnvOff::new("0", value);
        let dir = git_repo(&format!("req-edit-default-{}", value.unwrap_or("unset")));
        let payload = json!({"require_dirty": true, "session_id": "s-def"});
        let d = evaluate_stop_with_cap(
            &dir,
            Some(&normalize_hook_payload(&payload)),
            3600,
            &Default::default(),
        )
        .0;
        assert_eq!(d.decision, hkit_core::Decision::Allow);
        assert_eq!(d.rule_id, "HG-STOP-CLEAN-TREE");
        let _ = fs::remove_dir_all(&dir);
    }
}

// Task 3: `HKIT_REQUIRE_EDIT=1` on a clean tree with zero session edits denies
// with a plain domain message (no internal jargon).
#[test]
fn require_edit_zero_edits_denies_clean_tree() {
    let _env = EnvOff::new("0", Some("1"));
    let dir = git_repo("req-edit-zero");
    let payload = json!({"require_dirty": true, "session_id": "s-zero"});
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload)),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Deny);
    assert_eq!(d.rule_id, "HG-STOP-ZERO-EDITS");
    assert_eq!(
        d.remediation.as_deref(),
        Some("No files have been modified yet. Implement and verify the fix before finishing.")
    );
    let _ = fs::remove_dir_all(&dir);
}

// Task 3: after the session edits a file (post hook records it), the same clean
// tree is allowed again — the guard only blocks zero-action exits.
#[test]
fn require_edit_allows_after_session_edit() {
    let _env = EnvOff::new("0", Some("1"));
    let dir = git_repo("req-edit-after");
    let session = json!({
        "session_id": "s-after",
        "tool_name": "edit",
        "tool_input": {"filePath": "src/a.rs", "newText": "pub fn alpha() -> u8 { 2 }\n"}
    });
    let (decision, _) = run_hook_post(&dir, None, true, Some(&session));
    assert_eq!(decision.decision, hkit_core::Decision::Allow);
    assert!(session_has_edits(&dir, Some("s-after")));
    // Still a clean tree (the marker is state, not a file change), but the edit
    // is recorded: the zero-action deny no longer applies.
    let payload = json!({"require_dirty": true, "session_id": "s-after"});
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload)),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-CLEAN-TREE");
    let _ = fs::remove_dir_all(&dir);
}

// Task 3: the zero-edit deny is still bounded by the stop_gate.json retry cap,
// so it can never loop forever.
#[test]
fn require_edit_zero_edit_deny_is_capped() {
    let _env = EnvOff::new("0", Some("1"));
    let dir = git_repo("req-edit-cap");
    let payload = json!({"require_dirty": true, "session_id": "s-cap"});
    for expected in ["HG-STOP-ZERO-EDITS", "HG-STOP-ZERO-EDITS"] {
        let d = evaluate_stop_with_cap(
            &dir,
            Some(&normalize_hook_payload(&payload)),
            3600,
            &Default::default(),
        )
        .0;
        assert_eq!(d.decision, hkit_core::Decision::Deny);
        assert_eq!(d.rule_id, expected);
    }
    let d = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload)),
        3600,
        &Default::default(),
    )
    .0;
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-UNSATISFIED");
    let _ = fs::remove_dir_all(&dir);
}

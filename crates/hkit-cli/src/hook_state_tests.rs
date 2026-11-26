use super::*;
use serde_json::json;

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-post-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join(".storage"));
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
    let dir = temp_repo(tag);
    assert!(is_working_tree_dirty(&dir), "non-git fixture must be dirty");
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
    let dir = git_repo("cap-clean");
    let payload = json!({"require_dirty": true, "session_id": "s1"});
    let d = evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600);
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-CLEAN-TREE");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_unscoped_preserves_deny() {
    let dir = git_repo("cap-unscoped");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let d = evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&json!({}))), 3600);
    assert_eq!(d.decision, hkit_core::Decision::Deny);
    assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_exhaustion_allows_after_three_denies() {
    let dir = git_repo("cap-exhaust");
    let _ = fs::write(dir.join("new.txt"), "dirty\n");
    let payload = json!({"session_id": "s-exhaust"});
    for expected in ["HG-STOP-NO-RECEIPT", "HG-STOP-NO-RECEIPT"] {
        let d = evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600);
        assert_eq!(d.rule_id, expected);
    }
    let d = evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600);
    assert_eq!(d.decision, hkit_core::Decision::Allow);
    assert_eq!(d.rule_id, "HG-STOP-UNSATISFIED");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cap_consecutive_active_streak_survives_tree_churn() {
    let dir = git_repo("cap-active");
    let payload = json!({"session_id": "s-active", "stop_hook_active": true});
    let norm = normalize_hook_payload(&payload);
    for i in 0..5 {
        // Changing content changes tree_hash, resetting the per-tree cap but
        // not the consecutive active streak.
        let _ = fs::write(dir.join("new.txt"), format!("dirty {i}\n"));
        let d = evaluate_stop_with_cap(&dir, Some(&norm), 3600);
        assert_eq!(d.rule_id, "HG-STOP-NO-RECEIPT", "active stop {i}");
    }
    let d = evaluate_stop_with_cap(&dir, Some(&norm), 3600);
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

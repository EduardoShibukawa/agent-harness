//! Hook state persistence, circuit-breaker updates, and working-tree hashing.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::hook::{agy_json, deny_reason, emit_standard};
use crate::state_store::{self, with_locked_json};
use crate::{git_head_sha, run_cmd_in};
use hkit_core::{
    normalize_hook_payload, update_circuit_breaker, Decision, HookDecision, HookState, HostKind,
    NormalizedHookPayload,
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Circuit-breaker shard for one session. R5: workers on a shared worktree
/// must never trip each other's breaker.
pub(crate) fn hook_state_path(repo: &Path, session_id: &str) -> std::path::PathBuf {
    state_store::session_dir(repo, session_id).join("hook_state.json")
}

pub(crate) fn record_deny(repo: &Path, session_id: &str) {
    let state_path = hook_state_path(repo, session_id);
    let _ = with_locked_json::<HookState, _>(&state_path, |state| {
        state.total_denies = state.total_denies.saturating_add(1);
        state.recent_denies = state.recent_denies.saturating_add(1);
    });
}

/// PostToolUse hook: update the session's circuit breaker with the latest outcome.
/// The session is derived from the normalized payload so every host shares one path.
pub(crate) fn run_hook_post(
    repo: &Path,
    failure_sig: Option<String>,
    ok: bool,
    payload: Option<&Value>,
) -> (HookDecision, Option<crate::hints::HintDelivery>) {
    let session = payload
        .map(normalize_hook_payload)
        .and_then(|n| n.session_id)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "default".to_string());
    run_hook_post_for_session(repo, &session, failure_sig, ok, payload)
}

/// Session-explicit variant used by the dispatcher after compaction handling.
pub(crate) fn run_hook_post_for_session(
    repo: &Path,
    session_id: &str,
    failure_sig: Option<String>,
    ok: bool,
    payload: Option<&Value>,
) -> (HookDecision, Option<crate::hints::HintDelivery>) {
    let state_path = hook_state_path(repo, session_id);
    let norm = payload.map(normalize_hook_payload);
    if state_path.exists()
        && fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<HookState>(&raw).ok())
            .is_none()
    {
        return (
            HookDecision::deny(
                "HG-HOOK-CORRUPT-STATE",
                format!("corrupt hook state file '{}'", state_path.display()),
                format!(
                    "Remove or repair {} before continuing.",
                    state_path.display()
                ),
            ),
            None,
        );
    }
    let resolved_sig = if ok {
        None
    } else if let Some(sig) = failure_sig {
        Some(sig)
    } else {
        norm.as_ref()
            .and_then(|n| n.failure_sig.clone())
            .or_else(|| payload.and_then(extract_post_failure_sig))
    };
    let decision = match with_locked_json::<HookState, _>(&state_path, |state| {
        update_circuit_breaker(state, resolved_sig.as_deref())
    }) {
        Ok(decision) => decision,
        Err(err) => {
            return (
                HookDecision::deny(
                    "HG-HOOK-CORRUPT-STATE",
                    err,
                    format!(
                        "Remove or repair {} before continuing.",
                        state_path.display()
                    ),
                ),
                None,
            )
        }
    };
    // Loop guard: record successful reads/searches and surface advisory warnings
    // in the same PostToolUse `additionalContext` as hints. Warnings are NOT
    // generated through `hints::claim`, so they never consume hint slots.
    let mut loop_warnings: Vec<String> = Vec::new();
    if resolved_sig.is_none() {
        let tool = normalized_tool_name(norm.as_ref(), payload);
        let session = norm
            .as_ref()
            .and_then(|n| n.session_id.clone())
            .unwrap_or_else(|| crate::loop_guard_state::session_key(payload));
        if norm.as_ref().is_some_and(|n| n.is_compaction())
            || crate::loop_guard_state::is_compaction(payload)
        {
            crate::loop_guard_state::with_session_store(repo, &session, |store| {
                hkit_core::loop_guard::reset_session(store.session_mut(&session));
            });
        } else {
            let mutated = crate::loop_guard_state::mutated_paths_from_payload(repo, payload);
            if !mutated.is_empty() {
                crate::loop_guard_state::with_session_store(repo, &session, |store| {
                    let guard = store.session_mut(&session);
                    for path in &mutated {
                        hkit_core::loop_guard::reset_path(guard, path);
                    }
                });
            }
            if !tool.as_deref().is_some_and(is_mutating_tool) {
                loop_warnings =
                    crate::loop_guard_state::record_post_excluding(repo, payload, &mutated);
            }
        }
    }

    let mut hint = None;
    if resolved_sig.is_none() {
        let tool = normalized_tool_name(norm.as_ref(), payload);
        if should_refresh_jit(tool.as_deref()) {
            // One git collection feeds both the hint engine and JIT delta.
            let changed = crate::collect_changed_paths(repo);
            hint = crate::hints::build_post_hint(repo, payload, &changed);
            let touched = norm
                .as_ref()
                .and_then(|n| n.target_path.clone())
                .or_else(|| extract_touched_path(payload));
            crate::intel::refresh_jit_delta(repo, touched.as_deref());
        } else {
            hint = crate::hints::build_post_hint(repo, payload, &[]);
        }
    }
    let post_check = if resolved_sig.is_none() {
        crate::verify_rules::maybe_run_post_checks(repo, payload)
    } else {
        None
    };
    for extra in loop_warnings.into_iter().chain(post_check) {
        if let Some(existing) = hint.as_mut() {
            existing.text = format!("{}\n{}", existing.text, extra);
        } else {
            hint = Some(crate::hints::HintDelivery {
                id: "loop_guard".to_string(),
                text: extra,
                kind: "loop_guard",
                paths: Vec::new(),
            });
        }
    }
    (decision, hint)
}

/// Host-agnostic tool name: raw host spelling when available, canonical otherwise.
fn normalized_tool_name(
    norm: Option<&NormalizedHookPayload>,
    payload: Option<&Value>,
) -> Option<String> {
    norm.filter(|n| !n.tool_name.is_empty())
        .and_then(|n| {
            n.raw_tool_name
                .clone()
                .or_else(|| Some(n.tool_name.clone()))
        })
        .or_else(|| extract_tool_name(payload))
}

/// Extract a tool name through the shared normalizer, retaining the legacy
/// top-level `tool` spelling that the normalizer does not cover.
pub(crate) fn extract_tool_name(payload: Option<&Value>) -> Option<String> {
    let val = payload?;
    let norm = normalize_hook_payload(val);
    if !norm.tool_name.is_empty() {
        return Some(norm.raw_tool_name.unwrap_or(norm.tool_name));
    }
    val.get("tool")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

/// True when `name` is a recognized mutating/editing tool (core-owned set).
pub(crate) fn is_mutating_tool(name: &str) -> bool {
    hkit_core::is_mutating_tool(name)
}

/// Only recognized mutating tools (or legacy payloads with no tool name)
/// refresh JIT state; read-only and unrecognized tools are skipped.
fn should_refresh_jit(tool: Option<&str>) -> bool {
    tool.is_none_or(is_mutating_tool)
}

pub(crate) const TOUCHED_PATH_KEYS: &[&str] = &[
    "Path",
    "TargetFile",
    "AbsolutePath",
    "filePath",
    "file_path",
    "target_path",
    "path",
];

/// Extract an optional touched file path through the shared normalizer.
pub(crate) fn extract_touched_path(payload: Option<&Value>) -> Option<String> {
    let val = payload?;
    let norm = normalize_hook_payload(val);
    norm.target_path.or_else(|| {
        let args = val
            .get("toolCall")
            .and_then(|c| c.get("args"))
            .or_else(|| val.get("tool_input"))
            .or_else(|| val.get("input"))
            .unwrap_or(val);
        TOUCHED_PATH_KEYS
            .iter()
            .find_map(|key| args.get(*key).and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    })
}

/// Extract an optional failure signature from a PostToolUse payload.
fn extract_post_failure_sig(val: &Value) -> Option<String> {
    let text = |key: &str| {
        val.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    };
    if let Some(sig) = text("failure_signature").or_else(|| text("error")) {
        return Some(sig);
    }
    let is_err = val
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || val
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0);
    is_err.then(|| {
        text("content")
            .or_else(|| text("tool_response"))
            .unwrap_or_else(|| "tool execution error".to_string())
    })
}

/// Hash HEAD + status + diff + untracked files to detect any working-tree change.
pub(crate) fn compute_working_tree_hash(repo: &Path) -> String {
    let sha = git_head_sha(repo);
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    let (_, diff) = run_cmd_in(repo, "git", &["diff", "HEAD"]);
    let (_, untracked) = run_cmd_in(repo, "git", &["ls-files", "--others", "--exclude-standard"]);
    let mut untracked_paths: Vec<&str> = untracked
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    untracked_paths.sort_unstable();
    untracked_paths.dedup();
    let mut hasher = blake3::Hasher::new();
    for part in [&sha, &status, &diff] {
        hasher.update(part.as_bytes());
        hasher.update(b"\0");
    }
    for rel in untracked_paths {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        if let Ok(bytes) = fs::read(repo.join(rel)) {
            hasher.update(blake3::hash(&bytes).as_bytes());
        }
        hasher.update(b"\0");
    }
    format!("blake3:{}", hasher.finalize().to_hex())
}

/// Stop hook: verify receipt integrity before delegating to the stop gate.
pub(crate) fn run_hook_stop(repo: &Path, max_age_secs: u64) -> HookDecision {
    use hkit_core::{compute_canonical_receipt_hash, evaluate_stop_gate, EvidenceReceipt};
    state_store::gc(repo, state_store::DEFAULT_MAX_AGE_SECS);
    let tampered = |reason: String| {
        HookDecision::deny(
            "HG-STOP-TAMPERED-RECEIPT",
            reason,
            "Re-run `hkit verify` to regenerate a valid receipt.",
        )
    };
    let tree_hash = compute_working_tree_hash(repo);
    let receipt_path = repo.join(".storage/receipts/latest.json");
    let receipt: Option<EvidenceReceipt> = if receipt_path.exists() {
        match fs::read_to_string(&receipt_path) {
            Ok(raw) => match serde_json::from_str::<EvidenceReceipt>(&raw) {
                Ok(r) => Some(r),
                Err(e) => return tampered(format!("latest.json failed JSON parse: {e}")),
            },
            Err(e) => return tampered(format!("latest.json unreadable: {e}")),
        }
    } else {
        None
    };
    if let Some(r) = receipt.as_ref() {
        let expected = compute_canonical_receipt_hash(r);
        if r.receipt_hash != expected {
            return tampered(format!(
                "receipt hash mismatch: stored '{}' != computed '{expected}'",
                r.receipt_hash
            ));
        }
    }
    evaluate_stop_gate(
        receipt.as_ref(),
        &tree_hash,
        max_age_secs,
        crate::now_epoch_secs(),
    )
}

/// True when `repo` has uncommitted changes. Non-git fixtures fail closed as dirty.
pub(crate) fn is_working_tree_dirty(repo: &Path) -> bool {
    let (inside, _) = run_cmd_in(repo, "git", &["rev-parse", "--is-inside-work-tree"]);
    if !inside {
        return true;
    }
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    !status.trim().is_empty()
}

/// Evaluate the stop gate with two independent caps (SPEC-H05 R4):
/// 2 denials per (session, tree hash) and 5 consecutive `stop_hook_active` stops.
pub(crate) fn evaluate_stop_with_cap(
    repo: &Path,
    norm: Option<&NormalizedHookPayload>,
    max_age_secs: u64,
) -> HookDecision {
    let (require_dirty, stop_hook_active, session_id) = match norm {
        Some(n) => (n.require_dirty, n.stop_hook_active, n.session_id.as_deref()),
        None => (false, false, None),
    };
    let scoped = require_dirty || stop_hook_active || session_id.is_some();
    if scoped && !is_working_tree_dirty(repo) {
        return HookDecision::allow(
            "HG-STOP-CLEAN-TREE",
            "working tree is clean; verification not required",
        );
    }
    let decision = run_hook_stop(repo, max_age_secs);
    if !scoped {
        return decision;
    }
    let key = session_id.unwrap_or("__default");
    let path = state_store::session_dir(repo, key).join("stop_gate.json");
    if decision.decision == Decision::Allow {
        let _ = fs::remove_file(&path);
        return decision;
    }
    let tree_hash = compute_working_tree_hash(repo);
    let (attempts, active_streak) =
        state_store::with_locked_json_or_default::<Value, _>(&path, &mut |entry| {
            if !entry.is_object() {
                *entry = json!({"tree_hash": tree_hash, "attempts": 0, "active_streak": 0});
            }
            if entry.get("tree_hash").and_then(Value::as_str) != Some(tree_hash.as_str()) {
                // A new tree resets only the per-tree budget; the consecutive
                // stop_hook_active streak must survive tree churn.
                entry["tree_hash"] = json!(tree_hash);
                entry["attempts"] = json!(0);
            }
            let attempts = entry.get("attempts").and_then(Value::as_u64).unwrap_or(0) + 1;
            let streak = if stop_hook_active {
                entry
                    .get("active_streak")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    + 1
            } else {
                0
            };
            entry["attempts"] = json!(attempts);
            entry["active_streak"] = json!(streak);
            (attempts, streak)
        })
        .unwrap_or((1, u64::from(stop_hook_active)));
    if attempts <= 2 && active_streak <= 5 {
        return decision;
    }
    let repaired = decision.reason.clone();
    let mut mapped = decision;
    mapped.rule_id = "HG-STOP-UNSATISFIED".to_string();
    mapped.decision = Decision::Allow;
    mapped.exit_code = 0;
    mapped.reason = format!(
        "stop gate retry cap exhausted (attempts={attempts}/2, consecutive stop_hook_active={active_streak}/5): {repaired}"
    );
    mapped.remediation = None;
    mapped
}

/// Emit a host-schema-valid Pre/Post response. Codex never receives the
/// `rule_id`/`exit_code` keys emitted by the legacy standard envelope.
pub(crate) fn emit_decision(decision: &HookDecision, hk: HostKind) -> u8 {
    match hk {
        HostKind::Agy => {
            println!("{}", agy_json(decision, "deny"));
            0
        }
        HostKind::Codex => {
            if decision.decision == Decision::Deny {
                println!(
                    "{}",
                    json!({"decision": "block", "reason": deny_reason(decision)})
                );
                eprintln!("{}", deny_reason(decision));
                2
            } else {
                0
            }
        }
        HostKind::Claude => {
            if decision.decision == Decision::Deny {
                eprintln!("{}", deny_reason(decision));
                2
            } else {
                0
            }
        }
        HostKind::Standard => {
            if decision.decision == Decision::Deny {
                emit_standard(decision)
            } else {
                0
            }
        }
    }
}

/// Build the Stop response using only host-allowed JSON keys (SPEC-H05 R4).
pub(crate) fn stop_render(decision: &HookDecision, hk: HostKind) -> (Option<Value>, u8) {
    let unsatisfied = decision.rule_id == "HG-STOP-UNSATISFIED";
    let message = format!("[hkit] HG-STOP-UNSATISFIED: {}", decision.reason);
    match hk {
        HostKind::Agy => (Some(agy_json(decision, "continue")), 0),
        HostKind::Codex => {
            if unsatisfied {
                (Some(json!({"continue": true, "systemMessage": message})), 0)
            } else if decision.decision == Decision::Deny {
                (
                    Some(json!({"decision": "block", "reason": deny_reason(decision)})),
                    2,
                )
            } else {
                (Some(json!({})), 0)
            }
        }
        HostKind::Claude => {
            if unsatisfied {
                // Claude Stop rejects hookSpecificOutput; systemMessage only.
                (Some(json!({"systemMessage": message})), 0)
            } else if decision.decision == Decision::Deny {
                (None, 2)
            } else {
                (Some(json!({})), 0)
            }
        }
        HostKind::Standard => {
            let out = serde_json::to_value(decision).ok();
            if unsatisfied {
                (
                    Some(
                        json!({"rule_id": "HG-STOP-UNSATISFIED", "hookSpecificOutput": {"additionalContext": message}}),
                    ),
                    0,
                )
            } else {
                (
                    out,
                    if decision.decision == Decision::Deny {
                        2
                    } else {
                        0
                    },
                )
            }
        }
    }
}

/// Write the host-valid Stop response to stdout/stderr and return its exit code.
pub(crate) fn emit_stop(decision: &HookDecision, hk: HostKind) -> u8 {
    let (out, code) = stop_render(decision, hk);
    if let Some(out) = out {
        println!("{out}");
    }
    if code == 2 {
        eprintln!("{}", deny_reason(decision));
    }
    code
}

/// Extract a shell command from a PreToolUse `--cmd` flag or payload shape.
pub(crate) fn extract_pre_command(cmd: Option<&str>, payload: Option<&Value>) -> Option<String> {
    if let Some(c) = cmd.filter(|s| !s.trim().is_empty()) {
        return Some(c.to_string());
    }
    let val = payload?;
    let norm = normalize_hook_payload(val);
    norm.command.or_else(|| {
        val.get("tool_input")
            .and_then(|i| i.get("command"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    })
}

/// Deny a receipt-bearing command (`git commit` / successful `worker_done`) when
/// the working tree is dirty and the stop gate fails, remapping the rule id.
pub(crate) fn pre_receipt_gate(repo: &Path, cmd: &str) -> Option<HookDecision> {
    let prefix = if hkit_core::is_worker_done_success_command(cmd) {
        Some("HG-DONE")
    } else if hkit_core::is_git_commit_command(cmd) {
        Some("HG-COMMIT")
    } else {
        None
    }?;
    let target = (prefix == "HG-COMMIT")
        .then(|| hkit_core::git_commit_target_dir(cmd))
        .flatten()
        .map(|d| {
            if Path::new(&d).is_absolute() {
                std::path::PathBuf::from(d)
            } else {
                repo.join(d)
            }
        })
        .filter(|t| t.join("harness.yaml").exists())
        .unwrap_or_else(|| repo.to_path_buf());
    if !is_working_tree_dirty(&target) {
        return None;
    }
    let mut decision = run_hook_stop(&target, 3600);
    if decision.decision == Decision::Deny {
        decision.rule_id = decision.rule_id.replacen("HG-STOP", prefix, 1);
        return Some(decision);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_repo(tag: &str) -> std::path::PathBuf {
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

    fn git_repo(tag: &str) -> std::path::PathBuf {
        let dir = temp_repo(tag);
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
    fn dirty_tree_fails_closed_for_non_git_fixtures() {
        let dir = temp_repo("nongit");
        assert!(is_working_tree_dirty(&dir), "non-git fixture must be dirty");
        let _ = fs::remove_dir_all(&dir);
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
        let _ = fs::write(dir.join("new.txt"), "dirty 5\n");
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
}

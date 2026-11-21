//! Hook subcommands, working-tree hashing, and receipt integrity checks.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{canonical_repo, git_head_sha, now_epoch_secs, run_cmd_in};
use hkit_core::{
    compute_canonical_receipt_hash, evaluate_stop_gate, update_circuit_breaker, Decision,
    EvidenceReceipt, HookDecision, HookState, PreToolInput,
};
use serde_json::Value;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::Path;

/// Central deny constructor used across hook phases.
pub(crate) fn deny_decision(rule_id: &str, reason: String, remediation: &str) -> HookDecision {
    HookDecision {
        decision: Decision::Deny,
        exit_code: 2,
        rule_id: rule_id.to_string(),
        reason,
        remediation: Some(remediation.to_string()),
    }
}

/// Dispatch a hook phase and return the process exit code (2 on deny, 0 on allow).
pub(crate) fn run_hook(phase: crate::HookPhase) -> u8 {
    let decision = match phase {
        crate::HookPhase::Pre {
            cmd,
            tool,
            path,
            repo,
        } => run_hook_pre(cmd, tool, path, &repo),
        crate::HookPhase::Post {
            failure_sig,
            ok,
            repo,
        } => run_hook_post(&canonical_repo(&repo), failure_sig, ok),
        crate::HookPhase::Stop { repo, max_age_secs } => {
            run_hook_stop(&canonical_repo(&repo), max_age_secs)
        }
    };
    if let Ok(json) = serde_json::to_string(&decision) {
        println!("{json}");
    }
    if decision.decision == Decision::Deny {
        let hint = decision
            .remediation
            .as_deref()
            .unwrap_or("resolve gate failure");
        eprintln!(
            "[hkit {}] {} | Hint: {}",
            decision.rule_id, decision.reason, hint
        );
        return 2;
    }
    0
}

/// Evaluate PreToolUse hook after loading optional `harness.yaml` `protected_paths`.
pub(crate) fn run_hook_pre(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
    repo: &Path,
) -> HookDecision {
    let repo_abs = canonical_repo(repo);
    let cfg = match crate::config::load_harness_config(&repo_abs) {
        Ok(c) => c,
        Err(err) => {
            return deny_decision(
                "HG-CONFIG-INVALID",
                err,
                "Fix invalid harness.yaml before running tools.",
            )
        }
    };
    match parse_pre_tool_input(cmd, tool, path) {
        Ok(mut input) => {
            if let Some(harness_cfg) = cfg {
                for p in harness_cfg.protected_paths {
                    if !input.protected_paths.iter().any(|existing| existing == &p) {
                        input.protected_paths.push(p);
                    }
                }
            }
            hkit_core::evaluate_pre_tool_use(&input)
        }
        Err(err) => deny_decision(
            "HG-HOOK-BAD-INPUT",
            err,
            "Provide valid JSON or --cmd/--tool flags.",
        ),
    }
}

/// Read stdin only when it is piped (not a terminal), returning `None` for empty input.
fn read_stdin_if_piped() -> Result<Option<String>, String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut buf = String::new();
    stdin
        .read_to_string(&mut buf)
        .map_err(|e| format!("failed to read stdin: {e}"))?;
    if buf.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(buf))
    }
}

/// Parse a PreToolUse payload from flags or piped JSON (direct or nested shapes).
fn parse_pre_tool_input(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
) -> Result<PreToolInput, String> {
    if cmd.is_some() || tool.is_some() || path.is_some() {
        return Ok(PreToolInput {
            tool_name: tool.unwrap_or_else(|| "Bash".to_string()),
            command: cmd,
            target_path: path,
            protected_paths: Vec::new(),
        });
    }
    let raw = read_stdin_if_piped()?
        .ok_or_else(|| "empty stdin payload in PreToolUse hook".to_string())?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("malformed PreToolUse JSON: {e}"))?;
    if let Ok(direct) = serde_json::from_value::<PreToolInput>(val.clone()) {
        if direct.command.is_some() || direct.target_path.is_some() {
            return Ok(direct);
        }
    }
    let tool_name = val
        .get("tool_name")
        .or_else(|| val.get("tool"))
        .and_then(Value::as_str)
        .unwrap_or("Bash")
        .to_string();
    let nested = val
        .get("tool_input")
        .or_else(|| val.get("input"))
        .unwrap_or(&val);
    let command = nested
        .get("command")
        .or_else(|| nested.get("cmd"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let target_path = nested
        .get("target_path")
        .or_else(|| nested.get("file_path"))
        .or_else(|| nested.get("path"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(PreToolInput {
        tool_name,
        command,
        target_path,
        protected_paths: Vec::new(),
    })
}

/// PostToolUse hook: update the circuit breaker state file with the latest outcome.
fn run_hook_post(repo: &Path, failure_sig: Option<String>, ok: bool) -> HookDecision {
    let state_path = repo.join(".storage/hook_state.json");
    let mut state = if state_path.exists() {
        match fs::read_to_string(&state_path)
            .ok()
            .and_then(|s| serde_json::from_str::<HookState>(&s).ok())
        {
            Some(st) => st,
            None => {
                return deny_decision(
                    "HG-HOOK-CORRUPT-STATE",
                    format!("corrupt hook state file '{}'", state_path.display()),
                    "Remove or repair .storage/hook_state.json before continuing.",
                )
            }
        }
    } else {
        HookState::default()
    };
    let resolved_sig = if ok {
        None
    } else if let Some(sig) = failure_sig {
        Some(sig)
    } else if let Ok(Some(raw)) = read_stdin_if_piped() {
        extract_post_failure_sig(&raw)
    } else {
        None
    };
    let decision = update_circuit_breaker(&mut state, resolved_sig.as_deref());
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(&state) {
        let _ = fs::write(&state_path, serialized);
    }
    decision
}

/// Extract an optional failure signature from a PostToolUse payload.
fn extract_post_failure_sig(raw: &str) -> Option<String> {
    let val: Value = serde_json::from_str(raw).ok()?;
    if let Some(sig) = val.get("failure_signature").and_then(Value::as_str) {
        if !sig.trim().is_empty() {
            return Some(sig.to_string());
        }
    }
    if let Some(err) = val.get("error").and_then(Value::as_str) {
        if !err.trim().is_empty() {
            return Some(err.to_string());
        }
    }
    let is_err = val
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || val
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|c| c != 0);
    if is_err {
        return val
            .get("content")
            .or_else(|| val.get("tool_response"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("tool execution error".to_string()));
    }
    None
}

/// Stop hook: verify receipt integrity before delegating to the stop gate.
pub(crate) fn run_hook_stop(repo: &Path, max_age_secs: u64) -> HookDecision {
    let tree_hash = compute_working_tree_hash(repo);
    let receipt_path = repo.join(".storage/receipts/latest.json");
    let receipt: Option<EvidenceReceipt> = if receipt_path.exists() {
        match fs::read_to_string(&receipt_path) {
            Ok(raw) => match serde_json::from_str::<EvidenceReceipt>(&raw) {
                Ok(r) => Some(r),
                Err(e) => {
                    return deny_decision(
                        "HG-STOP-TAMPERED-RECEIPT",
                        format!("latest.json failed JSON parse: {e}"),
                        "Re-run `hkit verify` to regenerate a valid receipt.",
                    )
                }
            },
            Err(e) => {
                return deny_decision(
                    "HG-STOP-TAMPERED-RECEIPT",
                    format!("latest.json unreadable: {e}"),
                    "Re-run `hkit verify` to regenerate a valid receipt.",
                )
            }
        }
    } else {
        None
    };
    if let Some(r) = receipt.as_ref() {
        let expected = compute_canonical_receipt_hash(r);
        if r.receipt_hash != expected {
            return deny_decision(
                "HG-STOP-TAMPERED-RECEIPT",
                format!(
                    "receipt hash mismatch: stored '{}' != computed '{expected}'",
                    r.receipt_hash
                ),
                "Re-run `hkit verify` to regenerate a valid receipt.",
            );
        }
    }
    evaluate_stop_gate(receipt.as_ref(), &tree_hash, max_age_secs, now_epoch_secs())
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
    hasher.update(sha.as_bytes());
    hasher.update(b"\0");
    hasher.update(status.as_bytes());
    hasher.update(b"\0");
    hasher.update(diff.as_bytes());
    hasher.update(b"\0");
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

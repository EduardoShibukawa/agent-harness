//! Hook subcommands, working-tree hashing, and receipt integrity checks.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    agy_allow_json, augment_pre_decision, canonical_repo, git_head_sha, now_epoch_secs, run_cmd_in,
    HookHost,
};
use chrono::Utc;
use hkit_core::{
    append_hook_event, compute_canonical_receipt_hash, evaluate_pre_tool_use, evaluate_stop_gate,
    should_agy_stop_continue, update_circuit_breaker, validate_struct_decision, Decision,
    EvidenceReceipt, HookDecision, HookEvent, HookState, PreToolInput,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

/// Dispatch a hook phase and return the process exit code (2 on standard deny, 0 on AGY).
pub(crate) fn run_hook(phase: crate::HookPhase) -> u8 {
    let payload = read_stdin_if_piped()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    match phase {
        crate::HookPhase::Pre {
            cmd,
            tool,
            path,
            repo,
            host,
            require_harness_yaml,
        } => dispatch_pre(
            (cmd, tool, path),
            &repo,
            host,
            require_harness_yaml,
            payload.as_ref(),
        ),
        crate::HookPhase::Post {
            failure_sig,
            ok,
            repo,
            host,
            require_harness_yaml,
        } => dispatch_post(
            failure_sig,
            ok,
            &repo,
            host,
            require_harness_yaml,
            payload.as_ref(),
        ),
        crate::HookPhase::Stop {
            repo,
            max_age_secs,
            host,
            require_harness_yaml,
            validate_struct,
        } => dispatch_stop(
            &repo,
            max_age_secs,
            host,
            require_harness_yaml,
            validate_struct.as_deref(),
            payload.as_ref(),
        ),
    }
}

const AGY_KEYS: &[&str] = &[
    "hookEventName",
    "toolCall",
    "terminationReason",
    "continuationActive",
];

/// Resolve the host from the explicit flag or Antigravity payload fingerprints.
fn is_antigravity(host: HookHost, payload: Option<&Value>) -> bool {
    match host {
        HookHost::Antigravity => true,
        HookHost::Standard => false,
        HookHost::Auto => payload.is_some_and(|val| AGY_KEYS.iter().any(|k| val.get(k).is_some())),
    }
}

/// Resolve the project root: explicit `--repo`, payload `cwd`/`workspacePaths`, then walk up
/// parents to the nearest `harness.yaml`, stopping at the git boundary or filesystem root.
fn resolve_repo_root(repo: &Path, payload: Option<&Value>) -> PathBuf {
    let from_payload = payload.and_then(|val| {
        val.get("cwd")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                val.get("workspacePaths")
                    .and_then(Value::as_array)
                    .and_then(|paths| paths.first())
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .map(PathBuf::from)
    });
    let base = if repo != Path::new(".") {
        repo.to_path_buf()
    } else {
        from_payload.unwrap_or_else(|| PathBuf::from("."))
    };
    let start = canonical_repo(&base);
    let mut cur = Some(start.as_path());
    while let Some(dir) = cur {
        if dir.join("harness.yaml").exists() {
            return dir.to_path_buf();
        }
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }
    start
}

fn deny_reason(d: &HookDecision) -> String {
    let hint = d.remediation.as_deref().unwrap_or("resolve gate failure");
    format!("[hkit {}] {} | Hint: {}", d.rule_id, d.reason, hint)
}

fn bad_input(err: String) -> HookDecision {
    HookDecision::deny(
        "HG-HOOK-BAD-INPUT",
        err,
        "Provide valid JSON or --cmd/--tool flags.",
    )
}

fn emit_standard(decision: &HookDecision) -> u8 {
    if let Ok(json) = serde_json::to_string(decision) {
        println!("{json}");
    }
    if decision.decision == Decision::Deny {
        eprintln!("{}", deny_reason(decision));
        return 2;
    }
    0
}

/// Fail-open no-op when `--require-harness-yaml` finds no contract in the ancestry.
fn no_harness(root: &Path, require: bool, agy: bool, rule_id: &str, empty: bool) -> Option<u8> {
    if !require || root.join("harness.yaml").exists() {
        return None;
    }
    if agy {
        let body = if empty {
            json!({})
        } else {
            json!({"decision": "allow"})
        };
        println!("{body}");
        return Some(0);
    }
    emit_standard(&HookDecision::allow(
        rule_id,
        "no harness.yaml in repo ancestry",
    ));
    Some(0)
}

struct HookEventInputs<'a> {
    phase: &'a str,
    host: HookHost,
    agy: bool,
    payload: Option<&'a Value>,
    tool: Option<String>,
    path: Option<String>,
}

fn log_hook_event(root: &Path, inputs: HookEventInputs<'_>, decision: &HookDecision) {
    let HookEventInputs {
        phase,
        host,
        agy,
        payload,
        tool,
        path,
    } = inputs;
    let host_str = match host {
        HookHost::Auto => "auto",
        HookHost::Standard => "standard",
        HookHost::Antigravity => "antigravity",
    };
    let tool_name = if agy {
        payload
            .and_then(|v| v.get("toolCall"))
            .and_then(|c| c.get("name"))
            .and_then(|n| n.as_str())
            .map(|s| s.to_string())
    } else {
        tool
    };
    let target_path = if agy {
        payload
            .and_then(|v| v.get("toolCall"))
            .and_then(|c| c.get("args"))
            .and_then(|a| a.get("Path"))
            .and_then(|p| p.as_str())
            .map(|s| s.to_string())
    } else {
        path
    };
    let event = HookEvent {
        timestamp_utc: Utc::now().to_rfc3339(),
        phase: phase.to_string(),
        tool_name,
        target_path,
        decision: decision.decision,
        rule_id: decision.rule_id.clone(),
        reason: decision.reason.clone(),
        remediation: decision.remediation.clone(),
        host: host_str.to_string(),
        repo_root: root.display().to_string(),
        payload_preview: payload
            .map(|p| serde_json::to_string(p).unwrap_or_default())
            .filter(|s| s.len() < 500),
        trace_id: std::env::var("TRACEPARENT")
            .ok()
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
    };
    append_hook_event(root, &event);
}

pub(crate) fn dispatch_pre(
    flags: (Option<String>, Option<String>, Option<String>),
    repo: &Path,
    host: HookHost,
    require_harness_yaml: bool,
    payload: Option<&Value>,
) -> u8 {
    let (cmd, tool, path) = flags;
    let agy = is_antigravity(host, payload);
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(&root, require_harness_yaml, agy, "HG-PRE-NO-HARNESS", false) {
        return code;
    }
    let mut decision = if agy {
        let d = evaluate_pre(agy_pre_input(payload), &root);
        if d.decision == Decision::Deny {
            record_deny(&root);
        }
        d
    } else {
        match parse_pre_tool_input(cmd, tool.clone(), path.clone(), payload) {
            Ok(input) => evaluate_pre(input, &root),
            Err(err) => bad_input(err),
        }
    };
    let touched = path.clone().or_else(|| extract_touched_path(payload));
    augment_pre_decision(&root, payload, touched.as_deref(), &mut decision);
    log_hook_event(
        &root,
        HookEventInputs {
            phase: "pre",
            host,
            agy,
            payload,
            tool,
            path,
        },
        &decision,
    );
    if agy {
        println!("{}", agy_json(&decision, "deny"));
        0
    } else {
        emit_standard(&decision)
    }
}

pub(crate) fn dispatch_post(
    failure_sig: Option<String>,
    ok: bool,
    repo: &Path,
    host: HookHost,
    require_harness_yaml: bool,
    payload: Option<&Value>,
) -> u8 {
    let agy = is_antigravity(host, payload);
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(&root, require_harness_yaml, agy, "HG-POST-NO-HARNESS", true) {
        return code;
    }
    let decision = run_hook_post(&root, failure_sig, ok, payload);
    // For post, we don't have tool/path from flags, extract from payload
    let tool_name = payload
        .and_then(|v| v.get("toolCall"))
        .and_then(|c| c.get("name"))
        .and_then(|n| n.as_str())
        .map(|s| s.to_string());
    let target_path = payload
        .and_then(|v| v.get("toolCall"))
        .and_then(|c| c.get("args"))
        .and_then(|a| a.get("Path"))
        .and_then(|p| p.as_str())
        .map(|s| s.to_string());
    let event = HookEvent {
        timestamp_utc: Utc::now().to_rfc3339(),
        phase: "post".to_string(),
        tool_name,
        target_path,
        decision: decision.decision,
        rule_id: decision.rule_id.clone(),
        reason: decision.reason.clone(),
        remediation: decision.remediation.clone(),
        host: match host {
            HookHost::Auto => "auto",
            HookHost::Standard => "standard",
            HookHost::Antigravity => "antigravity",
        }
        .to_string(),
        repo_root: root.display().to_string(),
        payload_preview: payload
            .map(|p| serde_json::to_string(p).unwrap_or_default())
            .filter(|s| s.len() < 500),
        trace_id: std::env::var("TRACEPARENT")
            .ok()
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
    };
    append_hook_event(&root, &event);
    if agy {
        println!("{}", json!({}));
        0
    } else {
        emit_standard(&decision)
    }
}

pub(crate) fn dispatch_stop(
    repo: &Path,
    max_age_secs: u64,
    host: HookHost,
    require_harness_yaml: bool,
    validate_struct: Option<&Path>,
    payload: Option<&Value>,
) -> u8 {
    let agy = is_antigravity(host, payload);
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        agy,
        "HG-STOP-NO-HARNESS",
        false,
    ) {
        return code;
    }
    // Optional structural gate: fail closed on an unknown-field/invalid-status payload.
    if let Some(candidate) = validate_struct {
        let path = root.join(candidate); // Path::join replaces base for absolute candidates.
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let decision = match fs::read_to_string(&path) {
            Ok(raw) => validate_struct_decision(name, &raw),
            Err(e) => HookDecision::deny(
                "HG-STOP-INVALID-STRUCT",
                format!("cannot read '{}': {e}", path.display()),
                "Provide a readable JSON file at --validate-struct.",
            ),
        };
        if decision.decision == Decision::Deny {
            let event = HookEvent {
                timestamp_utc: Utc::now().to_rfc3339(),
                phase: "stop".to_string(),
                tool_name: None,
                target_path: None,
                decision: decision.decision,
                rule_id: decision.rule_id.clone(),
                reason: decision.reason.clone(),
                remediation: decision.remediation.clone(),
                host: match host {
                    HookHost::Auto => "auto",
                    HookHost::Standard => "standard",
                    HookHost::Antigravity => "antigravity",
                }
                .to_string(),
                repo_root: root.display().to_string(),
                payload_preview: payload
                    .map(|p| serde_json::to_string(p).unwrap_or_default())
                    .filter(|s| s.len() < 500),
                trace_id: std::env::var("TRACEPARENT")
                    .ok()
                    .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
            };
            append_hook_event(&root, &event);
            return emit_standard(&decision);
        }
    }
    if agy {
        let decision = agy_stop_decision(&root, payload, max_age_secs);
        let event = HookEvent {
            timestamp_utc: Utc::now().to_rfc3339(),
            phase: "stop".to_string(),
            tool_name: None,
            target_path: None,
            decision: decision.decision,
            rule_id: decision.rule_id.clone(),
            reason: decision.reason.clone(),
            remediation: decision.remediation.clone(),
            host: match host {
                HookHost::Auto => "auto",
                HookHost::Standard => "standard",
                HookHost::Antigravity => "antigravity",
            }
            .to_string(),
            repo_root: root.display().to_string(),
            payload_preview: payload
                .map(|p| serde_json::to_string(p).unwrap_or_default())
                .filter(|s| s.len() < 500),
            trace_id: std::env::var("TRACEPARENT")
                .ok()
                .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
        };
        append_hook_event(&root, &event);
        println!("{}", agy_json(&decision, "continue"));
        return 0;
    }
    let decision = run_hook_stop(&root, max_age_secs);
    let event = HookEvent {
        timestamp_utc: Utc::now().to_rfc3339(),
        phase: "stop".to_string(),
        tool_name: None,
        target_path: None,
        decision: decision.decision,
        rule_id: decision.rule_id.clone(),
        reason: decision.reason.clone(),
        remediation: decision.remediation.clone(),
        host: match host {
            HookHost::Auto => "auto",
            HookHost::Standard => "standard",
            HookHost::Antigravity => "antigravity",
        }
        .to_string(),
        repo_root: root.display().to_string(),
        payload_preview: payload
            .map(|p| serde_json::to_string(p).unwrap_or_default())
            .filter(|s| s.len() < 500),
        trace_id: std::env::var("TRACEPARENT")
            .ok()
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
    };
    append_hook_event(&root, &event);
    emit_standard(&decision)
}

fn agy_stop_decision(root: &Path, payload: Option<&Value>, max_age_secs: u64) -> HookDecision {
    let field = |key: &str| payload.and_then(|val| val.get(key));
    let reason = field("terminationReason")
        .and_then(Value::as_str)
        .unwrap_or("");
    let continuation = field("continuationActive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (ok, out) = run_cmd_in(root, "git", &["status", "--porcelain"]);
    if !should_agy_stop_continue(reason, continuation, ok && !out.trim().is_empty()) {
        return HookDecision::allow("HG-AGY-STOP-ALLOW", "stop is not eligible for continuation");
    }
    run_hook_stop(root, max_age_secs)
}

/// Evaluate PreToolUse hook after loading optional `harness.yaml` `protected_paths`.
#[cfg(test)]
pub(crate) fn run_hook_pre(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
    repo: &Path,
) -> HookDecision {
    let repo_abs = canonical_repo(repo);
    match parse_pre_tool_input(cmd, tool, path, None) {
        Ok(input) => evaluate_pre(input, &repo_abs),
        Err(err) => bad_input(err),
    }
}

fn evaluate_pre(mut input: PreToolInput, repo: &Path) -> HookDecision {
    let cfg = match crate::config::load_harness_config(repo) {
        Ok(c) => c,
        Err(err) => {
            return HookDecision::deny(
                "HG-CONFIG-INVALID",
                err,
                "Fix invalid harness.yaml before running tools.",
            )
        }
    };
    if let Some(harness_cfg) = cfg {
        for p in harness_cfg.protected_paths {
            if !input.protected_paths.iter().any(|existing| existing == &p) {
                input.protected_paths.push(p);
            }
        }
    }
    evaluate_pre_tool_use(&input)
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
    Ok((!buf.trim().is_empty()).then_some(buf))
}

/// Parse a PreToolUse payload from flags or the single piped JSON document.
fn parse_pre_tool_input(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
    payload: Option<&Value>,
) -> Result<PreToolInput, String> {
    if cmd.is_some() || tool.is_some() || path.is_some() {
        return Ok(PreToolInput {
            tool_name: tool.unwrap_or_else(|| "Bash".to_string()),
            command: cmd,
            target_path: path,
            protected_paths: Vec::new(),
        });
    }
    let payload = payload.ok_or_else(|| "empty stdin payload in PreToolUse hook".to_string())?;
    Ok(agy_pre_input(Some(payload)))
}

const AGY_PATH_KEYS: &[&str] = &[
    "Path",
    "TargetFile",
    "AbsolutePath",
    "file_path",
    "target_path",
    "path",
];

/// Extract the Antigravity `toolCall` shape into the shared PreToolUse input.
fn agy_pre_input(payload: Option<&Value>) -> PreToolInput {
    let Some(val) = payload else {
        return PreToolInput {
            tool_name: "Bash".to_string(),
            command: None,
            target_path: None,
            protected_paths: Vec::new(),
        };
    };
    let text = |v: &Value, keys: &[&str]| {
        keys.iter()
            .find_map(|key| v.get(*key).and_then(Value::as_str))
            .map(str::to_string)
    };
    let call = val.get("toolCall");
    let args = call
        .and_then(|c| c.get("args"))
        .or_else(|| val.get("tool_input"))
        .or_else(|| val.get("input"))
        .unwrap_or(val);
    PreToolInput {
        tool_name: call
            .and_then(|c| text(c, &["name"]))
            .or_else(|| text(val, &["tool_name", "tool"]))
            .unwrap_or_else(|| "Bash".to_string()),
        command: text(args, &["CommandLine", "command", "cmd"]),
        target_path: text(args, AGY_PATH_KEYS),
        protected_paths: Vec::new(),
    }
}

/// Render an Antigravity hook response (`allow`, or `deny`/`continue` with the gate reason).
fn agy_json(decision: &HookDecision, deny: &str) -> Value {
    if decision.decision == Decision::Allow {
        return agy_allow_json(&decision.reason);
    }
    json!({"decision": deny, "reason": deny_reason(decision)})
}

fn load_hook_state(state_path: &Path) -> Result<HookState, String> {
    if !state_path.exists() {
        return Ok(HookState::default());
    }
    fs::read_to_string(state_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .ok_or_else(|| format!("corrupt hook state file '{}'", state_path.display()))
}

fn record_deny(repo: &Path) {
    let state_path = repo.join(".storage/hook_state.json");
    let mut state = load_hook_state(&state_path).unwrap_or_default();
    state.total_denies = state.total_denies.saturating_add(1);
    state.recent_denies = state.recent_denies.saturating_add(1);
    write_hook_state(&state_path, &state);
}

fn write_hook_state(state_path: &Path, state: &HookState) {
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(state) {
        let _ = fs::write(state_path, serialized);
    }
}

/// PostToolUse hook: update the circuit breaker state file with the latest outcome.
fn run_hook_post(
    repo: &Path,
    failure_sig: Option<String>,
    ok: bool,
    payload: Option<&Value>,
) -> HookDecision {
    let state_path = repo.join(".storage/hook_state.json");
    let mut state = match load_hook_state(&state_path) {
        Ok(state) => state,
        Err(err) => {
            return HookDecision::deny(
                "HG-HOOK-CORRUPT-STATE",
                err,
                "Remove or repair .storage/hook_state.json before continuing.",
            )
        }
    };
    let resolved_sig = if ok {
        None
    } else if let Some(sig) = failure_sig {
        Some(sig)
    } else {
        payload.and_then(extract_post_failure_sig)
    };
    let decision = update_circuit_breaker(&mut state, resolved_sig.as_deref());
    write_hook_state(&state_path, &state);
    if resolved_sig.is_none() {
        crate::intel::refresh_jit_delta(repo, extract_touched_path(payload).as_deref());
    }
    decision
}

const TOUCHED_PATH_KEYS: &[&str] = &["Path", "TargetFile", "file_path", "path"];

/// Extract an optional touched file path from a PostToolUse payload.
fn extract_touched_path(payload: Option<&Value>) -> Option<String> {
    let val = payload?;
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

/// Stop hook: verify receipt integrity before delegating to the stop gate.
pub(crate) fn run_hook_stop(repo: &Path, max_age_secs: u64) -> HookDecision {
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

#[cfg(test)]
mod tests {
    use super::*;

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

    fn read_state(dir: &Path) -> HookState {
        let raw = fs::read_to_string(dir.join(".storage/hook_state.json")).unwrap_or_default();
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn agy_payload(cwd: &Path, tool: &str, path: &str) -> Value {
        json!({"hookEventName": "PreToolUse", "cwd": cwd.to_string_lossy(),
            "toolCall": {"name": tool, "args": {"Path": path}}})
    }

    fn pre(payload: &Value, host: HookHost) -> u8 {
        let repo = Path::new(".");
        dispatch_pre((None, None, None), repo, host, true, Some(payload))
    }

    #[test]
    fn test_agy_pre_denies_protected_write_records_deny_and_allows_read() {
        let dir = temp_repo("agy-pre");
        let write = agy_payload(&dir, "write_file", "data/bronze.csv");
        assert_eq!(pre(&write, HookHost::Auto), 0, "AGY must always exit 0");
        let state = read_state(&dir);
        assert_eq!((state.total_denies, state.recent_denies), (1, 1));
        assert_eq!(
            agy_json(&evaluate_pre(agy_pre_input(Some(&write)), &dir), "deny")["decision"],
            "deny"
        );

        let read = agy_payload(&dir, "read_file", "data/bronze.csv");
        assert_eq!(pre(&read, HookHost::Auto), 0);
        assert_eq!(
            agy_json(&evaluate_pre(agy_pre_input(Some(&read)), &dir), "deny")["decision"],
            "allow"
        );
        assert_eq!(read_state(&dir).total_denies, 1, "read must not deny");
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
            agy_stop_decision(&dir, Some(&ev), 3600)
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
}

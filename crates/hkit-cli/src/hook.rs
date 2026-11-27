//! Hook subcommands, working-tree hashing, and receipt integrity checks.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::loop_guard_state::{self, ContextSlot};
use crate::{agy_allow_json, canonical_repo, run_cmd_in, HookHost};
use chrono::Utc;
use hkit_core::{
    append_hook_event, evaluate_pre_tool_use, normalize_hook_payload, should_agy_stop_continue,
    validate_struct_decision, Decision, HookDecision, HookEvent, HookPhaseEvent, HostKind,
    NormalizedHookPayload, PreToolInput,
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

/// Resolve the host family from the explicit flag or a normalized payload.
fn host_kind(host: HookHost, payload: Option<&Value>) -> HostKind {
    if host == HookHost::Antigravity {
        return HostKind::Agy;
    }
    if is_antigravity(host, payload) {
        return HostKind::Agy;
    }
    match host {
        HookHost::Claude => HostKind::Claude,
        HookHost::Codex => HostKind::Codex,
        HookHost::Standard => HostKind::Standard,
        HookHost::Auto | HookHost::Antigravity => payload
            .map(|val| normalize_hook_payload(val).host)
            .unwrap_or_default(),
    }
}

/// Resolve the host from the explicit flag or Antigravity payload fingerprints.
fn is_antigravity(host: HookHost, payload: Option<&Value>) -> bool {
    match host {
        HookHost::Antigravity => true,
        HookHost::Claude | HookHost::Codex | HookHost::Standard => false,
        HookHost::Auto => payload.is_some_and(|val| {
            normalize_hook_payload(val).host == HostKind::Agy
                || AGY_KEYS.iter().any(|k| val.get(k).is_some())
        }),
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

pub(crate) fn deny_reason(d: &HookDecision) -> String {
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

pub(crate) fn emit_standard(decision: &HookDecision) -> u8 {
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
/// The response contains only keys permitted by the host's output schema.
fn no_harness(
    root: &Path,
    require: bool,
    host: HookHost,
    payload: Option<&Value>,
    rule_id: &str,
    empty: bool,
) -> Option<u8> {
    if !require || root.join("harness.yaml").exists() {
        return None;
    }
    match host_kind(host, payload) {
        HostKind::Agy => {
            let body = if empty {
                json!({})
            } else {
                json!({"decision": "allow"})
            };
            println!("{body}");
        }
        HostKind::Codex | HostKind::Claude => println!("{}", json!({})),
        HostKind::Standard => {
            emit_standard(&HookDecision::allow(
                rule_id,
                "no harness.yaml in repo ancestry",
            ));
        }
    }
    Some(0)
}

/// Mask obvious credential literals before a command enters the append-only log.
fn redact_command(cmd: &str) -> String {
    cmd.split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            let sensitive = lower.starts_with("sk-")
                || lower.starts_with("ghp_")
                || lower.starts_with("bearer")
                || lower.contains("_token=")
                || lower.contains("_key=")
                || lower.contains("secret=")
                || lower.contains("password=");
            if sensitive {
                "[REDACTED]".to_string()
            } else {
                token.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

/// Allowlisted preview (R2): identity plus a redacted command only. Raw tool
/// args/outputs are never copied into the append-only event log.
fn payload_preview(payload: Option<&Value>) -> Option<String> {
    let raw = payload?;
    let norm = normalize_hook_payload(raw);
    let mut safe = serde_json::Map::new();
    if !norm.tool_name.is_empty() {
        safe.insert("tool_name".to_string(), json!(norm.tool_name));
    }
    if let Some(path) = norm
        .target_path
        .or_else(|| crate::hook_state::extract_touched_path(Some(raw)))
    {
        safe.insert("path".to_string(), json!(path));
    }
    if let Some(cmd) = norm
        .command
        .or_else(|| crate::hook_state::extract_pre_command(None, Some(raw)))
    {
        let redacted = redact_command(&cmd);
        if !redacted.is_empty() {
            safe.insert("redacted_cmd".to_string(), json!(redacted));
        }
    }
    if let Some(session_id) = norm.session_id {
        safe.insert("session_id".to_string(), json!(session_id));
    }
    safe.insert("event".to_string(), json!(norm.event.as_str()));
    serde_json::to_string(&Value::Object(safe))
        .ok()
        .filter(|s| s.len() < 500)
}

struct HookEventInputs<'a> {
    phase: &'a str,
    host: HookHost,
    payload: Option<&'a Value>,
    tool_name: Option<String>,
    target_path: Option<String>,
}

fn host_str(host: HookHost) -> &'static str {
    match host {
        HookHost::Auto => "auto",
        HookHost::Standard => "standard",
        HookHost::Claude => "claude",
        HookHost::Codex => "codex",
        HookHost::Antigravity => "antigravity",
    }
}

fn stop_inputs<'a>(host: HookHost, payload: Option<&'a Value>) -> HookEventInputs<'a> {
    HookEventInputs {
        phase: "stop",
        host,
        payload,
        tool_name: None,
        target_path: None,
    }
}

/// Record one append-only hook event for any phase, centralizing the shared
/// timestamp/host/trace/preview fields and the optional PostToolUse hint.
fn record_hook_event(
    root: &Path,
    inputs: HookEventInputs<'_>,
    decision: &HookDecision,
    hint: Option<Value>,
) {
    let HookEventInputs {
        phase,
        host,
        payload,
        tool_name,
        target_path,
    } = inputs;
    let event = HookEvent {
        timestamp_utc: Utc::now().to_rfc3339(),
        phase: phase.to_string(),
        tool_name,
        target_path,
        decision: decision.decision,
        rule_id: decision.rule_id.clone(),
        reason: decision.reason.clone(),
        remediation: decision.remediation.clone(),
        host: host_str(host).to_string(),
        repo_root: root.display().to_string(),
        payload_preview: payload_preview(payload),
        trace_id: std::env::var("TRACEPARENT")
            .ok()
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
        hint,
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
    let receipt_cmd = crate::hook_state::extract_pre_command(flags.0.as_deref(), payload);
    let (cmd, tool, path) = flags;
    let norm = payload.map(normalize_hook_payload);
    let session_id = norm
        .as_ref()
        .and_then(|n| n.session_id.as_deref())
        .unwrap_or("default");
    let agy = is_antigravity(host, payload);
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-PRE-NO-HARNESS",
        false,
    ) {
        return code;
    }
    crate::loop_guard_state::note_pre_command(&root, session_id, receipt_cmd.as_deref());
    let decision = if let Some(d) = crate::loop_guard_state::headless_question_decision(payload)
        .or_else(|| crate::loop_guard_state::pre_decision(&root, payload))
    {
        if d.decision == Decision::Deny {
            crate::hook_state::record_deny(&root, session_id);
        }
        d
    } else if agy {
        let d = evaluate_pre(agy_pre_input(payload), &root);
        if d.decision == Decision::Deny {
            crate::hook_state::record_deny(&root, session_id);
        }
        d
    } else {
        match parse_pre_tool_input(cmd, tool.clone(), path.clone(), payload) {
            Ok(input) => evaluate_pre(input, &root),
            Err(err) => bad_input(err),
        }
    };
    let decision = if decision.decision == Decision::Allow {
        receipt_cmd
            .as_deref()
            .and_then(|text| crate::hook_state::pre_receipt_gate(&root, text))
            .map_or(decision, |gated| {
                if gated.decision == Decision::Deny {
                    crate::hook_state::record_deny(&root, session_id);
                }
                gated
            })
    } else {
        decision
    };
    let tool_name = tool.or_else(|| {
        norm.as_ref()
            .filter(|n| !n.tool_name.is_empty())
            .and_then(|n| {
                n.raw_tool_name
                    .clone()
                    .or_else(|| Some(n.tool_name.clone()))
            })
    });
    let target_path = path
        .or_else(|| norm.as_ref().and_then(|n| n.target_path.clone()))
        .or_else(|| crate::hook_state::extract_touched_path(payload));
    let inputs = HookEventInputs {
        phase: "pre",
        host,
        payload,
        tool_name,
        target_path,
    };
    record_hook_event(&root, inputs, &decision, None);
    crate::tool_spans::on_pre(&root, norm.as_ref(), payload, &decision);
    if decision.decision == Decision::Allow {
        if let Some(text) = receipt_cmd.as_deref() {
            crate::loop_guard_state::harvest_worker_events(&root, text);
        }
    }
    crate::hook_state::emit_decision(&decision, host_kind(host, payload))
}

pub(crate) fn dispatch_post(
    failure_sig: Option<String>,
    ok: bool,
    repo: &Path,
    host: HookHost,
    require_harness_yaml: bool,
    payload: Option<&Value>,
) -> u8 {
    let root = resolve_repo_root(repo, payload);
    let hk = host_kind(host, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-POST-NO-HARNESS",
        true,
    ) {
        return code;
    }
    let norm = payload.map(normalize_hook_payload);
    // A completed compaction is a boundary event: reset only the session's loop
    // guard shard and return before breaker, hints or post-checks can fire.
    if norm
        .as_ref()
        .is_some_and(|n| n.event == HookPhaseEvent::Compact)
    {
        let session = norm
            .as_ref()
            .and_then(|n| n.session_id.clone())
            .unwrap_or_else(|| "default".to_string());
        crate::loop_guard_state::with_session_store(&root, &session, |store| {
            hkit_core::loop_guard::reset_session(store.session_mut(&session));
        });
        let decision = HookDecision::allow(
            "HG-POST-COMPACT",
            "compaction boundary: loop guard session reset",
        );
        let inputs = HookEventInputs {
            phase: "post",
            host,
            payload,
            tool_name: None,
            target_path: None,
        };
        record_hook_event(&root, inputs, &decision, None);
        println!("{}", json!({}));
        return 0;
    }
    // PreInvocation fires before every model call: deliver the advisory through
    // agy's injectSteps only, without recording a hook event or running the gate.
    if hk == HostKind::Agy
        && norm
            .as_ref()
            .is_some_and(|n| n.event == HookPhaseEvent::PreInvocation)
    {
        let session = loop_guard_state::session_key(payload);
        let text = norm
            .as_ref()
            .and_then(|n| loop_guard_state::context_line(&root, &session, n, ContextSlot::Agent));
        println!("{}", agy_invocation_output(text.as_deref()));
        return 0;
    }
    let (decision, hint) = crate::hook_state::run_hook_post_for_session(
        &root,
        &loop_guard_state::session_key(payload),
        failure_sig,
        ok,
        payload,
        hk,
    );
    let tool_name = norm.as_ref().filter(|n| !n.tool_name.is_empty()).map(|n| {
        n.raw_tool_name
            .clone()
            .unwrap_or_else(|| n.tool_name.clone())
    });
    let target_path = norm
        .as_ref()
        .and_then(|n| n.target_path.clone())
        .or_else(|| crate::hook_state::extract_touched_path(payload));
    let hint_value = hint
        .as_ref()
        .filter(|h| h.kind != "loop_guard")
        .map(|h| json!({"id": h.id, "kind": h.kind, "paths": h.paths}));
    let inputs = HookEventInputs {
        phase: "post",
        host,
        payload,
        tool_name,
        target_path,
    };
    record_hook_event(&root, inputs, &decision, hint_value);
    crate::tool_spans::on_post(&root, norm.as_ref(), payload, hint.as_ref(), &decision, hk);
    let code = crate::hook_state::emit_decision(&decision, hk);
    if code == 0 && matches!(hk, HostKind::Standard | HostKind::Claude) {
        if let Some(hint) = hint {
            println!(
                "{}",
                json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": hint.text}})
            );
        }
    }
    code
}

pub(crate) fn dispatch_stop(
    repo: &Path,
    max_age_secs: u64,
    host: HookHost,
    require_harness_yaml: bool,
    validate_struct: Option<&Path>,
    payload: Option<&Value>,
) -> u8 {
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-STOP-NO-HARNESS",
        false,
    ) {
        return code;
    }
    let norm = payload.map(normalize_hook_payload);
    let hk = host_kind(host, payload);
    let awaiting = norm
        .as_ref()
        .and_then(|n| n.session_id.as_deref())
        .filter(|sid| !sid.trim().is_empty())
        .is_some_and(|sid| crate::loop_guard_state::awaiting_answer(&root, sid));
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
            record_hook_event(&root, stop_inputs(host, payload), &decision, None);
            return crate::hook_state::emit_stop(&decision, hk);
        }
    }
    let decision = if awaiting {
        HookDecision::allow(
            "HG-STOP-AWAITING-ANSWER",
            "turn ended after `orca orchestration ask`; waiting for the coordinator reply",
        )
    } else if hk == HostKind::Agy {
        agy_stop_decision(&root, norm.as_ref(), payload, max_age_secs)
    } else {
        crate::hook_state::evaluate_stop_with_cap(&root, norm.as_ref(), max_age_secs)
    };
    record_hook_event(&root, stop_inputs(host, payload), &decision, None);
    crate::tool_spans::on_stop(&root);
    if hk == HostKind::Claude {
        if let (Some(rendered), 0) = crate::hook_state::stop_render(&decision, hk) {
            if rendered == json!({}) {
                let session = loop_guard_state::session_key(payload);
                let text = norm.as_ref().and_then(|n| {
                    loop_guard_state::context_line(&root, &session, n, ContextSlot::Owner)
                });
                if let Some(text) = text {
                    println!("{}", json!({"systemMessage": text}));
                    return 0;
                }
            }
        }
    }
    if hk == HostKind::Agy {
        println!("{}", agy_json(&decision, "continue"));
        return 0;
    }
    crate::hook_state::emit_stop(&decision, hk)
}

fn agy_stop_decision(
    root: &Path,
    norm: Option<&NormalizedHookPayload>,
    payload: Option<&Value>,
    max_age_secs: u64,
) -> HookDecision {
    let Some(n) = norm else {
        return run_hook_stop(root, max_age_secs);
    };
    let idle_false = payload
        .and_then(|val| val.get("fullyIdle"))
        .and_then(Value::as_bool)
        == Some(false);
    if idle_false || n.agy_termination_reason.as_deref() == Some("MAX_FORCED_INVOCATIONS") {
        return HookDecision::allow(
            "HG-AGY-STOP-ALLOW",
            "fully idle or forced-invocation termination: not eligible for continuation",
        );
    }
    let (ok, out) = run_cmd_in(root, "git", &["status", "--porcelain"]);
    let dirty = ok && !out.trim().is_empty();
    if !should_agy_stop_continue(
        n.agy_termination_reason.as_deref().unwrap_or(""),
        n.agy_continuation_active,
        dirty,
    ) {
        return HookDecision::allow("HG-AGY-STOP-ALLOW", "stop is not eligible for continuation");
    }
    crate::hook_state::evaluate_stop_with_cap(root, norm, max_age_secs)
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
            // Config unreadable: only built-in protected paths are known here.
            let guard = evaluate_pre_tool_use(&input);
            if guard.decision == Decision::Deny {
                return guard;
            }
            if hkit_core::shell_policy::recovery_allowed(&input.tool_name, input.command.as_deref())
            {
                return HookDecision::allow(
                    "HG-CONFIG-RECOVERY",
                    "harness.yaml is invalid; only recovery commands are allowed",
                );
            }
            return HookDecision::deny(
                "HG-CONFIG-INVALID",
                err,
                "Run `hkit doctor --repo .`; if harness.yaml uses keys this hkit does not know, rebuild with `cargo build --release -p hkit-cli`.",
            );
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
    let norm = normalize_hook_payload(val);
    PreToolInput {
        tool_name: crate::hook_state::extract_tool_name(Some(val))
            .or_else(|| (!norm.tool_name.is_empty()).then_some(norm.tool_name))
            .unwrap_or_else(|| "Bash".to_string()),
        command: norm
            .command
            .or_else(|| crate::hook_state::extract_pre_command(None, Some(val))),
        target_path: norm
            .target_path
            .or_else(|| crate::hook_state::extract_touched_path(Some(val))),
        protected_paths: Vec::new(),
    }
}

/// Antigravity's PreInvocation envelope: inject the advisory into both the
/// model message and the user-visible markdown, or emit an empty object.
pub(crate) fn agy_invocation_output(text: Option<&str>) -> Value {
    match text {
        Some(text) => json!({
            "injectSteps": [{"systemMessage": {
                "systemMessage": text,
                "metadata": {"user_markdown": text}
            }}]
        }),
        None => json!({}),
    }
}

/// Render an Antigravity hook response (`allow`, or `deny`/`continue` with the gate reason).
pub(crate) fn agy_json(decision: &HookDecision, deny: &str) -> Value {
    if decision.decision == Decision::Allow {
        return agy_allow_json(&decision.reason);
    }
    json!({"decision": deny, "reason": deny_reason(decision)})
}
pub(crate) use crate::hook_state::{compute_working_tree_hash, run_hook_stop};

#[cfg(test)]
#[path = "hook_tests.rs"]
mod tests;

//! Hook event building helpers for SPEC-H38 T02b.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::HookHost;
use chrono::Utc;
use hkit_core::{normalize_hook_payload, HookDecision, HookEvent, HostKind};
use serde_json::{json, Value};
use std::path::Path;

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
pub(crate) fn payload_preview(payload: Option<&Value>) -> Option<String> {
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

#[derive(Clone)]
pub(crate) struct HookEventInputs<'a> {
    pub(crate) phase: &'a str,
    pub(crate) host: HookHost,
    pub(crate) payload: Option<&'a Value>,
    pub(crate) tool_name: Option<String>,
    pub(crate) target_path: Option<String>,
}

/// SPEC-H27 AC-5/AC-6: TRACEPARENT first, else the same `conversationId` hash
/// the AGY tool spans use, so `hook_events.jsonl` joins the run trace.
fn agy_trace_id(host: HookHost, payload: Option<&Value>) -> Option<String> {
    if host != HookHost::Antigravity {
        return None;
    }
    let norm = normalize_hook_payload(payload?);
    let conv = norm
        .session_id
        .filter(|_| norm.host == HostKind::Agy)
        .filter(|id| !id.is_empty())?;
    Some(blake3::hash(conv.as_bytes()).to_hex()[..32].to_string())
}

fn host_str(host: HookHost) -> &'static str {
    match host {
        HookHost::Auto => "auto",
        HookHost::Standard => "standard",
        HookHost::Claude => "claude",
        HookHost::Codex => "codex",
        HookHost::Antigravity => "antigravity",
        HookHost::Opencode => "opencode",
    }
}

pub(crate) fn stop_inputs<'a>(host: HookHost, payload: Option<&'a Value>) -> HookEventInputs<'a> {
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
pub(crate) fn build_hook_event(
    root: &Path,
    inputs: HookEventInputs<'_>,
    decision: &HookDecision,
    hint: Option<Value>,
) -> HookEvent {
    let HookEventInputs {
        phase,
        host,
        payload,
        tool_name,
        target_path,
    } = inputs;
    HookEvent {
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
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp))
            .or_else(|| agy_trace_id(host, payload)),
        hint,
        shadow_of: None,
        shadow_basis: None,
        features_profile: Some(crate::loop_guard_state::shadow_state::profile(root)),
    }
}

/// Append a hook event to the append-only `.storage/harness/hook_events.jsonl`.
pub(crate) fn append_hook_event(repo_root: &Path, event: &HookEvent) {
    if let Ok(line) = serde_json::to_string(event) {
        let _ =
            crate::util::append_line(&repo_root.join(".storage/harness/hook_events.jsonl"), &line);
    }
}

pub(crate) fn record_hook_event(
    root: &Path,
    inputs: HookEventInputs<'_>,
    decision: &HookDecision,
    hint: Option<Value>,
) {
    let event = build_hook_event(root, inputs, decision, hint);
    append_hook_event(root, &event);
}

#[cfg(test)]
#[path = "hook_event_tests.rs"]
mod tests;

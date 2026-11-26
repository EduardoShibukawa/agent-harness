//! Rust-owned `tool.call` OTLP spans for every hook host (`SPEC-H05` S2b / T07).
//!
//! `hkit hook pre` opens `.storage/spans/open/<call_id>.json` with `create_new`,
//! `post` closes it (or emits an instant span) and appends one OTLP
//! `resourceSpans` line to `HKIT_OTEL_JSONL`, and `stop` sweeps stale opens as
//! `hkit.orphan` spans. Telemetry is best-effort: a missing sink, hostile
//! payload or I/O error never changes a hook decision.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::state_store;
use hkit_core::{normalize_hook_payload, Decision, HookDecision, HostKind, NormalizedHookPayload};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const OPEN_DIR: &str = ".storage/spans/open";
const ORPHAN_MAX_AGE_SECS: u64 = 5 * 60;
const MAX_ERROR_CHARS: usize = 200;
const ZERO_PARENT: &str = "0000000000000000";

/// In-flight span persisted between the `pre` and `post` hook processes.
/// `#[serde(default)]` keeps old and new open files mutually readable.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct OpenSpan {
    span_id: String,
    trace_id: String,
    parent_span_id: String,
    flags: u8,
    tracestate: String,
    start_ns: String,
    tool_name: String,
    read_mode: String,
    session_id: String,
    call_key: String,
}

/// Resolved W3C parent for one span. A fresh (non-seeded) trace is derived from
/// a nanosecond timestamp so `pre` and `post` need no shared in-memory state.
#[derive(Clone)]
struct TraceCtx {
    trace_id: String,
    parent_span_id: String,
    flags: u8,
    tracestate: String,
}

fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `None` is the no-op fast path: no sink means no spans and no files.
fn sink() -> Option<PathBuf> {
    std::env::var("HKIT_OTEL_JSONL")
        .ok()
        .map(|raw| raw.trim().to_string())
        .filter(|raw| !raw.is_empty())
        .map(PathBuf::from)
}

fn trace_context(norm: Option<&NormalizedHookPayload>) -> TraceCtx {
    let tracestate = std::env::var("TRACESTATE").unwrap_or_default();
    if let Ok(traceparent) = std::env::var("TRACEPARENT") {
        let parts: Vec<&str> = traceparent.trim().split('-').collect();
        if parts.len() >= 4 && parts[0] == "00" && parts[1].len() == 32 && parts[2].len() == 16 {
            if let Some(trace_id) = hkit_core::otel::trace_id_from_traceparent(&traceparent) {
                let flags = u8::from_str_radix(parts[3], 16).unwrap_or(1);
                return TraceCtx {
                    trace_id,
                    parent_span_id: parts[2].to_ascii_lowercase(),
                    flags: if flags == 0 { 1 } else { flags },
                    tracestate,
                };
            }
        }
    }
    // Antigravity has no TRACEPARENT: seed a stable trace from conversationId.
    let agy_conv = norm
        .filter(|n| n.host == HostKind::Agy)
        .and_then(|n| n.session_id.as_deref())
        .filter(|id| !id.is_empty());
    let digest = match agy_conv {
        Some(conv) => blake3::hash(conv.as_bytes()),
        None => blake3::hash(
            format!(
                "{}:{}:{}",
                now_ns(),
                std::process::id(),
                norm.map(|n| n.tool_name.as_str()).unwrap_or("")
            )
            .as_bytes(),
        ),
    };
    TraceCtx {
        trace_id: digest.to_hex()[..32].to_string(),
        parent_span_id: ZERO_PARENT.to_string(),
        flags: 1,
        tracestate,
    }
}

/// Safe file-key from `call_id`; hostile or missing ids are hashed so a payload
/// can never escape `.storage/spans/open/`.
fn call_key(norm: Option<&NormalizedHookPayload>) -> String {
    let raw = norm.and_then(|n| n.call_id.as_deref()).unwrap_or("").trim();
    let safe = !raw.is_empty()
        && raw.len() <= 128
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if safe {
        return raw.to_string();
    }
    let seed = norm
        .map(|n| {
            format!(
                "{}|{}|{}|{}|{}|{}",
                n.session_id.as_deref().unwrap_or(""),
                n.tool_name,
                n.target_path.as_deref().unwrap_or(""),
                n.command.as_deref().unwrap_or(""),
                n.raw_tool_name.as_deref().unwrap_or(""),
                raw
            )
        })
        .unwrap_or_else(|| "fallback".to_string());
    format!("fb{}", &blake3::hash(seed.as_bytes()).to_hex()[..16])
}

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        before.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
            && after.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    })
}

/// `full` / `range` for read tools; `shell_full` / `shell_range` from the shared
/// loop-guard shell parser, with a small command-text fallback when shell read
/// tracking is disabled. Empty means "not a read call".
fn read_mode(repo: &Path, norm: &NormalizedHookPayload, payload: Option<&Value>) -> String {
    if matches!(norm.tool_name.as_str(), "read" | "view_file") {
        return if norm.limit.is_some() || norm.offset.unwrap_or(0) > 0 {
            "range"
        } else {
            "full"
        }
        .to_string();
    }
    if norm.tool_name != "shell" {
        return String::new();
    }
    let sigs = crate::loop_guard_state::signatures_from_payload(repo, payload);
    if sigs.iter().any(|sig| {
        sig.limit.is_some()
            || sig.offset.is_some()
            || sig
                .pattern
                .as_deref()
                .is_some_and(|p| p.starts_with("tail"))
    }) {
        return "shell_range".to_string();
    }
    if !sigs.is_empty() {
        return "shell_full".to_string();
    }
    let command = norm.command.as_deref().unwrap_or("");
    let cmd = command.split("<<").next().unwrap_or("");
    if contains_word(cmd, "head")
        || contains_word(cmd, "tail")
        || (contains_word(cmd, "sed") && cmd.contains("-n"))
    {
        return "shell_range".to_string();
    }
    if contains_word(cmd, "cat") || contains_word(cmd, "bat") || contains_word(cmd, "nl") {
        return "shell_full".to_string();
    }
    String::new()
}

fn truncate(text: &str) -> String {
    text.chars().take(MAX_ERROR_CHARS).collect()
}

fn attr_str(key: &str, value: &str) -> Value {
    json!({"key": key, "value": {"stringValue": value}})
}

fn base_attributes(tool: &str, mode: &str, session: Option<&str>, phase: &str) -> Vec<Value> {
    let mut attrs = vec![
        attr_str("code.function", tool),
        attr_str("code.namespace", "agent.tools"),
        attr_str("hkit.phase", phase),
        attr_str("tool.error", ""),
    ];
    if let Some(id) = session.filter(|id| !id.is_empty()) {
        attrs.push(attr_str("orca.session_id", id));
    }
    if !mode.is_empty() {
        attrs.push(attr_str("hkit.read_mode", mode));
    }
    attrs
}

fn event(name: &str, time_ns: u128, pairs: &[(&str, &str)]) -> Value {
    let attributes: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| attr_str(key, value))
        .collect();
    json!({"name": name, "timeUnixNano": time_ns.to_string(), "attributes": attributes})
}

/// One closed span, built exactly like `read_otlp_jsonl` expects to read it.
struct SpanSpec {
    trace_id: String,
    span_id: String,
    parent_span_id: String,
    flags: u8,
    tracestate: String,
    start_ns: u128,
    end_ns: u128,
    attributes: Vec<Value>,
    events: Vec<Value>,
    status: i32,
}

fn append_line(path: &Path, line: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|_| ())
    else {
        return false;
    };
    file.write_all(format!("{line}\n").as_bytes()).is_ok()
}

/// Append one `resourceSpans` JSON line with a single O_APPEND write.
fn append_span(path: &Path, spec: SpanSpec) -> bool {
    let parent = if spec.parent_span_id.is_empty() {
        ZERO_PARENT.to_string()
    } else {
        spec.parent_span_id
    };
    let mut span = json!({
        "name": "tool.call",
        "kind": 1,
        "traceId": spec.trace_id,
        "spanId": spec.span_id,
        "parentSpanId": parent,
        "flags": if spec.flags == 0 { 1 } else { spec.flags },
        "startTimeUnixNano": spec.start_ns.to_string(),
        "endTimeUnixNano": spec.end_ns.to_string(),
        "attributes": spec.attributes,
        "events": spec.events,
        "status": {"code": spec.status},
    });
    if !spec.tracestate.is_empty() {
        span["traceState"] = json!(spec.tracestate);
    }
    let payload = json!({
        "resourceSpans": [{
            "resource": {"attributes": [attr_str("service.name", "hkit-cli")]},
            "scopeSpans": [{
                "scope": {"name": "hkit-cli", "version": "0.1.0"},
                "spans": [span],
                "schemaUrl": "",
            }],
            "schemaUrl": "",
        }]
    });
    match serde_json::to_string(&payload) {
        Ok(line) => append_line(path, &line),
        Err(_) => false,
    }
}

fn display_tool(norm: &NormalizedHookPayload) -> String {
    norm.raw_tool_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&norm.tool_name)
        .to_string()
}

/// PreToolUse: deny closes a span immediately; allow persists an in-flight one.
pub(crate) fn on_pre(
    repo: &Path,
    norm: Option<&NormalizedHookPayload>,
    payload: Option<&Value>,
    decision: &HookDecision,
) {
    let Some(path) = sink() else {
        return;
    };
    let owned = norm
        .cloned()
        .or_else(|| payload.map(normalize_hook_payload));
    let Some(norm) = owned.as_ref() else {
        return;
    };
    let key = call_key(Some(norm));
    let ctx = trace_context(Some(norm));
    let start = now_ns();
    let span_id = crate::derive_span_id(&ctx.parent_span_id, &key);
    let mode = read_mode(repo, norm, payload);
    let tool = display_tool(norm);

    if decision.decision == Decision::Deny {
        let reason = truncate(&format!("{}: {}", decision.rule_id, decision.reason));
        let mut attrs = base_attributes(&tool, &mode, norm.session_id.as_deref(), "pre");
        attrs.push(attr_str("hkit.error", &reason));
        attrs.push(attr_str("tool.error", &reason));
        let events = vec![event("hook.pre", start, &[("hkit.decision", "deny")])];
        append_span(
            &path,
            SpanSpec {
                trace_id: ctx.trace_id,
                span_id,
                parent_span_id: ctx.parent_span_id,
                flags: ctx.flags,
                tracestate: ctx.tracestate,
                start_ns: start,
                end_ns: start,
                attributes: attrs,
                events,
                status: 2,
            },
        );
        return;
    }

    let open = OpenSpan {
        span_id,
        trace_id: ctx.trace_id,
        parent_span_id: ctx.parent_span_id,
        flags: ctx.flags,
        tracestate: ctx.tracestate,
        start_ns: start.to_string(),
        tool_name: tool,
        read_mode: mode,
        session_id: norm.session_id.clone().unwrap_or_default(),
        call_key: key.clone(),
    };
    let dir = repo.join(OPEN_DIR);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let open_path = dir.join(format!("{key}.json"));
    let Ok(mut file) = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&open_path)
    else {
        return;
    };
    if let Ok(json) = serde_json::to_string(&open) {
        let _ = file.write_all(json.as_bytes());
    }
}

/// `(claimed, delivered, loop_warned)` from the post hint and host envelope.
fn hint_flags(hint: Option<&crate::hints::HintDelivery>, host: HostKind) -> (bool, bool, bool) {
    let Some(hint) = hint else {
        return (false, false, false);
    };
    if hint.kind == "loop_guard" {
        return (false, false, true);
    }
    (
        true,
        matches!(host, HostKind::Standard | HostKind::Claude),
        false,
    )
}

/// PostToolUse: close the in-flight span and append its final OTLP line.
pub(crate) fn on_post(
    repo: &Path,
    norm: Option<&NormalizedHookPayload>,
    payload: Option<&Value>,
    hint: Option<&crate::hints::HintDelivery>,
    decision: &HookDecision,
    host: HostKind,
) {
    let Some(path) = sink() else {
        return;
    };
    let owned = norm
        .cloned()
        .or_else(|| payload.map(normalize_hook_payload));
    let Some(norm) = owned.as_ref() else {
        return;
    };
    let key = call_key(Some(norm));
    let open_path = repo.join(OPEN_DIR).join(format!("{key}.json"));
    let open = fs::read_to_string(&open_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<OpenSpan>(&raw).ok());
    let _ = fs::remove_file(&open_path);

    let end = now_ns();
    let is_error = norm.is_error || decision.decision == Decision::Deny;
    let reason = norm
        .failure_sig
        .as_deref()
        .filter(|sig| !sig.is_empty())
        .unwrap_or(&decision.reason);
    let error = if is_error {
        truncate(reason)
    } else {
        String::new()
    };
    let (span_id, trace_id, parent_span_id, flags, tracestate, start, tool, mode, paired) =
        match &open {
            Some(o) => (
                o.span_id.clone(),
                o.trace_id.clone(),
                o.parent_span_id.clone(),
                o.flags,
                o.tracestate.clone(),
                o.start_ns.parse::<u128>().unwrap_or(end),
                o.tool_name.clone(),
                o.read_mode.clone(),
                true,
            ),
            None => {
                let ctx = trace_context(Some(norm));
                (
                    crate::derive_span_id(&ctx.parent_span_id, &key),
                    ctx.trace_id,
                    ctx.parent_span_id,
                    ctx.flags,
                    ctx.tracestate,
                    end,
                    display_tool(norm),
                    read_mode(repo, norm, payload),
                    false,
                )
            }
        };

    let mut attrs = base_attributes(&tool, &mode, norm.session_id.as_deref(), "post");
    attrs.push(attr_str("tool.error", &error));
    if is_error {
        attrs.push(attr_str("hkit.error", &error));
    }
    let (claimed, delivered, loop_warned) = hint_flags(hint, host);
    attrs.push(attr_str(
        "hkit.hint_claimed",
        if claimed { "true" } else { "false" },
    ));
    attrs.push(attr_str(
        "hkit.hint_delivered",
        if delivered { "true" } else { "false" },
    ));
    if loop_warned {
        attrs.push(attr_str("hkit.loop_warned", "true"));
    }

    let mut events = Vec::new();
    if paired {
        events.push(event("hook.pre", start, &[("hkit.decision", "allow")]));
    }
    let breaker = if is_error { "recorded" } else { "reset" };
    events.push(event(
        "hook.post",
        end,
        &[("hkit.circuit_breaker", breaker)],
    ));
    append_span(
        &path,
        SpanSpec {
            trace_id,
            span_id,
            parent_span_id,
            flags,
            tracestate,
            start_ns: start,
            end_ns: end,
            attributes: attrs,
            events,
            status: if is_error { 2 } else { 1 },
        },
    );
}

/// Stop: emit stale in-flight spans as orphans, remove them, and GC shards.
pub(crate) fn on_stop(repo: &Path) {
    state_store::gc(repo, state_store::DEFAULT_MAX_AGE_SECS);
    let Some(path) = sink() else {
        return;
    };
    let dir = repo.join(OPEN_DIR);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let now = now_ns();
    let cutoff_ns = now.saturating_sub(ORPHAN_MAX_AGE_SECS as u128 * 1_000_000_000);
    let cutoff_secs = now_secs().saturating_sub(ORPHAN_MAX_AGE_SECS);
    for entry in entries.flatten() {
        let open_path = entry.path();
        if open_path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&open_path) else {
            continue;
        };
        let Ok(open) = serde_json::from_str::<OpenSpan>(&raw) else {
            continue;
        };
        let start = open.start_ns.parse::<u128>().unwrap_or(0);
        let stale_by_start = start > 0 && start < cutoff_ns;
        let stale_by_mtime = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .is_some_and(|age| age.as_secs() < cutoff_secs);
        if !stale_by_start && !stale_by_mtime {
            continue;
        }
        let mut attrs = base_attributes(
            &open.tool_name,
            &open.read_mode,
            if open.session_id.is_empty() {
                None
            } else {
                Some(&open.session_id)
            },
            "post",
        );
        attrs.push(attr_str("hkit.orphan", "true"));
        attrs.push(attr_str("tool.error", ""));
        let events = vec![event(
            "hook.post",
            now,
            &[("hkit.circuit_breaker", "reset")],
        )];
        append_span(
            &path,
            SpanSpec {
                trace_id: open.trace_id,
                span_id: open.span_id,
                parent_span_id: open.parent_span_id,
                flags: open.flags,
                tracestate: open.tracestate,
                start_ns: if start == 0 { now } else { start },
                end_ns: now,
                attributes: attrs,
                events,
                status: 1,
            },
        );
        let _ = fs::remove_file(&open_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::ENV_LOCK;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-spans-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn with_sink<F: FnOnce(&Path, &Path)>(tag: &str, traceparent: Option<&str>, f: F) {
        let _guard = match ENV_LOCK.lock() {
            Ok(guard) => guard,
            Err(err) => err.into_inner(),
        };
        let dir = temp_dir(tag);
        let sink_path = dir.join("trace.otlp.json");
        std::env::set_var("HKIT_OTEL_JSONL", &sink_path);
        match traceparent {
            Some(tp) => std::env::set_var("TRACEPARENT", tp),
            None => std::env::remove_var("TRACEPARENT"),
        }
        std::env::remove_var("TRACESTATE");
        f(&dir, &sink_path);
        std::env::remove_var("HKIT_OTEL_JSONL");
        std::env::remove_var("TRACEPARENT");
        let _ = fs::remove_dir_all(&dir);
    }

    fn read_spans(path: &Path) -> Vec<Value> {
        hkit_core::otel::read_otlp_jsonl(path).unwrap_or_default()
    }

    fn attr_of<'a>(span: &'a Value, key: &str) -> Option<&'a str> {
        hkit_core::otel::attr(span, key)
    }

    fn event_named<'a>(span: &'a Value, name: &str) -> Option<&'a Value> {
        span.get("events")
            .and_then(Value::as_array)
            .and_then(|events| {
                events
                    .iter()
                    .find(|e| e.get("name").and_then(Value::as_str) == Some(name))
            })
    }

    #[test]
    fn pre_deny_emits_closed_error_span_and_no_open_file() {
        with_sink("deny", None, |dir, sink_path| {
            let payload = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
                "tool_input": {"command": "ls"}, "tool_use_id": "call-deny", "session_id": "s-deny"});
            let norm = normalize_hook_payload(&payload);
            let decision = HookDecision::deny("HG-TEST-DENY", "blocked", "fix it");
            on_pre(dir, Some(&norm), Some(&payload), &decision);
            let spans = read_spans(sink_path);
            assert_eq!(spans.len(), 1);
            assert_eq!(spans[0]["name"], "tool.call");
            assert_eq!(spans[0]["status"]["code"], 2);
            assert_eq!(
                attr_of(&spans[0], "hkit.error"),
                Some("HG-TEST-DENY: blocked")
            );
            let pre = event_named(&spans[0], "hook.pre").unwrap_or(&Value::Null);
            assert_eq!(hkit_core::otel::attr(pre, "hkit.decision"), Some("deny"));
            assert!(!dir.join(OPEN_DIR).join("call-deny.json").exists());
        });
    }

    #[test]
    fn pre_and_post_pair_into_one_closed_span() {
        let tp = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        with_sink("pair", Some(tp), |dir, sink_path| {
            let allow = HookDecision::allow("HG-OK", "ok");
            let pre_payload = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
                "tool_input": {"command": "head -n 5 src/main.rs"},
                "tool_use_id": "call-pair", "session_id": "s-pair"});
            let norm = normalize_hook_payload(&pre_payload);
            on_pre(dir, Some(&norm), Some(&pre_payload), &allow);
            let open_path = dir.join(OPEN_DIR).join("call-pair.json");
            assert!(open_path.exists(), "create_new open file");
            assert!(
                read_spans(sink_path).is_empty(),
                "pre emits no span on allow"
            );

            let post_payload = json!({"hook_event_name": "PostToolUse", "tool_name": "Bash",
                "tool_input": {"command": "head -n 5 src/main.rs"},
                "tool_use_id": "call-pair", "session_id": "s-pair", "is_error": true,
                "tool_response": {"is_error": true, "error": "boom"}});
            let norm = normalize_hook_payload(&post_payload);
            on_post(
                dir,
                Some(&norm),
                Some(&post_payload),
                None,
                &allow,
                HostKind::Standard,
            );
            assert!(!open_path.exists(), "post removes the open file");
            let spans = read_spans(sink_path);
            assert_eq!(spans.len(), 1);
            assert_eq!(spans[0]["traceId"], "4bf92f3577b34da6a3ce929d0e0e4736");
            assert_eq!(spans[0]["parentSpanId"], "00f067aa0ba902b7");
            assert_eq!(attr_of(&spans[0], "hkit.phase"), Some("post"));
            assert_eq!(attr_of(&spans[0], "hkit.read_mode"), Some("shell_range"));
            assert_eq!(attr_of(&spans[0], "hkit.error"), Some("boom"));
            assert_eq!(spans[0]["status"]["code"], 2);
            let post = event_named(&spans[0], "hook.post").unwrap_or(&Value::Null);
            assert_eq!(
                hkit_core::otel::attr(post, "hkit.circuit_breaker"),
                Some("recorded")
            );
            assert!(
                event_named(&spans[0], "hook.pre").is_some(),
                "paired pre event"
            );
        });
    }

    #[test]
    fn stop_sweeps_stale_open_span_as_orphan() {
        with_sink("orphan", None, |dir, sink_path| {
            let open_dir = dir.join(OPEN_DIR);
            let _ = fs::create_dir_all(&open_dir);
            let stale_start = now_ns().saturating_sub(10 * 1_000_000_000 * 1_000_000);
            let open = json!({"span_id": "aaaabbbbccccdddd",
                "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
                "parent_span_id": ZERO_PARENT, "start_ns": stale_start.to_string(),
                "tool_name": "Read", "read_mode": "full", "call_key": "stale-call"});
            let path = open_dir.join("stale-call.json");
            let _ = fs::write(&path, open.to_string());
            on_stop(dir);
            assert!(!path.exists(), "orphan file removed");
            let spans = read_spans(sink_path);
            assert_eq!(spans.len(), 1);
            assert_eq!(attr_of(&spans[0], "hkit.orphan"), Some("true"));
            assert_eq!(attr_of(&spans[0], "hkit.phase"), Some("post"));
        });
    }

    #[test]
    fn agy_without_traceparent_derives_trace_from_conversation_id() {
        let _guard = match ENV_LOCK.lock() {
            Ok(guard) => guard,
            Err(err) => err.into_inner(),
        };
        std::env::remove_var("TRACEPARENT");
        let payload = json!({
            "conversationId": "agy-conv-123",
            "tool_name": "Bash",
            "toolCall": {"id": "agy-call-1", "name": "Bash"},
        });
        let norm = normalize_hook_payload(&payload);
        let ctx = trace_context(Some(&norm));
        let expected = &blake3::hash(b"agy-conv-123").to_hex()[..32];
        assert_eq!(ctx.trace_id, expected);
        assert_eq!(ctx.parent_span_id, ZERO_PARENT);
    }
}

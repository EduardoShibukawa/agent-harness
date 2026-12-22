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
    crate::tool_spans::read_otlp_jsonl(path).unwrap_or_default()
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

// SPEC-H24:AC-5
#[test]
fn tool_call_uses_canonical_name_and_keeps_raw_host_name() {
    with_sink("canonical", None, |dir, sink_path| {
        let payload = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_input": {"command": "ls"}, "tool_use_id": "call-canonical", "session_id": "s-canonical"});
        let norm = normalize_hook_payload(&payload);
        assert_eq!(norm.tool_name, "shell");
        assert_eq!(norm.raw_tool_name.as_deref(), Some("Bash"));
        let decision = HookDecision::allow("HG-OK", "ok");
        on_pre(dir, Some(&norm), Some(&payload), &decision);
        let post_payload = json!({"hook_event_name": "PostToolUse", "tool_name": "Bash",
            "tool_input": {"command": "ls"}, "tool_use_id": "call-canonical", "session_id": "s-canonical"});
        let norm = normalize_hook_payload(&post_payload);
        on_post(
            dir,
            Some(&norm),
            Some(&post_payload),
            None,
            &decision,
            HostKind::Claude,
        );
        let spans = read_spans(sink_path);
        assert_eq!(spans.len(), 1);
        assert_eq!(attr_of(&spans[0], "code.function"), Some("shell"));
        assert_eq!(attr_of(&spans[0], "hkit.tool.raw_name"), Some("Bash"));
    });
}

#[test]
fn read_otlp_jsonl_errors_on_a_missing_file() {
    let dir = temp_dir("missing-trace");
    let missing = dir.join("missing.json");
    let result = crate::tool_spans::read_otlp_jsonl(&missing);
    assert!(
        matches!(&result, Err(err) if err.contains("missing.json")),
        "{result:?}"
    );
}

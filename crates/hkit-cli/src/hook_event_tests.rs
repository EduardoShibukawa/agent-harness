use super::*;
use hkit_core::HookDecision;
use serde_json::json;

#[test]
// SPEC-H27:AC-5
fn agy_trace_id_hashes_the_conversation_id() {
    let payload = json!({"hookEventName": "PostToolUse", "conversationId": "agy-conv-123"});
    let expected = blake3::hash(b"agy-conv-123").to_hex()[..32].to_string();
    assert_eq!(
        agy_trace_id(HookHost::Antigravity, Some(&payload)),
        Some(expected)
    );
    assert_eq!(agy_trace_id(HookHost::Standard, Some(&payload)), None);
    let missing = json!({"hookEventName": "PostToolUse"});
    assert_eq!(agy_trace_id(HookHost::Antigravity, Some(&missing)), None);
}

#[test]
// SPEC-H27:AC-6
fn hook_event_uses_the_agy_trace_when_traceparent_is_absent() {
    if std::env::var("TRACEPARENT")
        .ok()
        .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp))
        .is_some()
    {
        return;
    }
    let payload = json!({"hookEventName": "PostToolUse", "conversationId": "agy-conv-123"});
    let decision = HookDecision::allow("test", "allowed");
    let inputs = HookEventInputs {
        phase: "post",
        host: HookHost::Antigravity,
        payload: Some(&payload),
        tool_name: None,
        target_path: None,
    };
    let event = build_hook_event(std::path::Path::new("."), inputs, &decision, None);
    assert_eq!(
        event.trace_id,
        agy_trace_id(HookHost::Antigravity, Some(&payload))
    );
}

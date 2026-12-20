use super::*;

// SPEC-H27:AC-1
// SPEC-H27:AC-2
#[test]
fn skips_sidechain_and_synthetic() {
    let tail = r#"{"type":"assistant","isSidechain":true,"message":{"model":"m","usage":{"input_tokens":1,"output_tokens":2}},"timestamp":"2026-01-01T00:00:00Z"}
{"type":"assistant","message":{"model":"<synthetic>","usage":{"input_tokens":1,"output_tokens":2}},"timestamp":"2026-01-01T00:00:00Z"}
{"type":"assistant","message":{"model":"m","usage":{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3}},"timestamp":"2026-01-01T00:00:00Z"}"#;
    let calls = parse_llm_calls(tail);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].input_tokens, 1 + 3);
    assert_eq!(calls[0].output_tokens, 2);
}

// SPEC-H27:AC-2
#[test]
fn skips_lines_without_usage_or_timestamp() {
    let tail = r#"{"type":"assistant","message":{"model":"m","usage":{"input_tokens":1,"output_tokens":2}}}
{"type":"user","message":{"content":"hi"}}"#;
    let calls = parse_llm_calls(tail);
    assert!(calls.is_empty());
}

// SPEC-H27:AC-2
// SPEC-H27:AC-4
#[test]
fn captures_finish_reason_and_id() {
    let tail = r#"{"type":"assistant","message":{"id":"resp_1","model":"m","usage":{"input_tokens":1,"output_tokens":2},"stop_reason":"end_turn"},"timestamp":"2026-01-01T00:00:00Z"}"#;
    let calls = parse_llm_calls(tail);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].finish_reason.as_deref(), Some("end_turn"));
    assert_eq!(calls[0].response_id.as_deref(), Some("resp_1"));
}

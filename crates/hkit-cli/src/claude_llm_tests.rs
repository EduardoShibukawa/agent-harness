use super::*;
use std::io::Write;

// SPEC-H27:AC-3
// SPEC-H27:AC-8
#[test]
fn no_sink_is_noop() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    std::env::remove_var("HKIT_OTEL_JSONL");
    let dir = std::env::temp_dir().join(format!("claude_llm_no_sink-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let payload = serde_json::json!({"transcript_path": "/nope"});
    emit(&dir, Some(&payload));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H27:AC-3
// SPEC-H27:AC-4
#[test]
fn parses_and_dedupes_with_sink() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let dir = std::env::temp_dir().join(format!("claude_llm_sink-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let transcript = dir.join("t.jsonl");
    if let Ok(mut f) = fs::File::create(&transcript) {
        let _ = writeln!(
            f,
            r#"{{"type":"assistant","message":{{"id":"r1","model":"m","usage":{{"input_tokens":1,"output_tokens":2}}}},"timestamp":"2026-01-01T00:00:00Z"}}"#
        );
    }
    let sink = dir.join("trace.otlp.json");
    std::env::set_var("HKIT_OTEL_JSONL", &sink);
    let payload = serde_json::json!({"transcript_path": transcript.to_str().unwrap_or("")});
    emit(&dir, Some(&payload));
    std::env::remove_var("HKIT_OTEL_JSONL");
    let content = fs::read_to_string(&sink).unwrap_or_default();
    assert!(content.contains("llm.call"));
    std::env::set_var("HKIT_OTEL_JSONL", &sink);
    emit(&dir, Some(&payload));
    std::env::remove_var("HKIT_OTEL_JSONL");
    let content2 = fs::read_to_string(&sink).unwrap_or_default();
    assert_eq!(
        content.matches("llm.call").count(),
        content2.matches("llm.call").count()
    );
    let _ = fs::remove_dir_all(&dir);
}

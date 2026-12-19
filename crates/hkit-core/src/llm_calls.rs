//! Parse a Claude transcript tail into `llm.call` span records (SPEC-H27 AC-1/AC-2).
//!
//! Sans-IO: pure parsing, no IO. The caller reads a bounded tail of the
//! transcript and decides where to write the resulting spans.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct LlmCall {
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub finish_reason: Option<String>,
    pub start_unix_nanos: Option<i64>,
    pub end_unix_nanos: Option<i64>,
    pub response_id: Option<String>,
}

/// Parse a transcript tail (JSONL) into `llm.call` records.
///
/// A qualifying line is a Claude assistant line with a `message.model`,
/// `message.usage` object, and timestamps. Sidechain / API-error / synthetic
/// lines are skipped. Input tokens sum the three counters.
pub fn parse_llm_calls(tail: &str) -> Vec<LlmCall> {
    let mut out = Vec::new();
    for line in tail.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(message) = crate::context_budget::qualifying_assistant_message(&value) else {
            continue;
        };
        let Some(model) = message.get("model").and_then(Value::as_str) else {
            continue;
        };
        let Some(usage) = message.get("usage") else {
            continue;
        };
        let counter = |key: &str| -> i64 { usage.get(key).and_then(Value::as_i64).unwrap_or(0) };
        let input_tokens = counter("input_tokens")
            .saturating_add(counter("cache_read_input_tokens"))
            .saturating_add(counter("cache_creation_input_tokens"));
        let output_tokens = counter("output_tokens");
        if input_tokens == 0 && output_tokens == 0 {
            continue;
        }
        let finish_reason = message
            .get("stop_reason")
            .and_then(Value::as_str)
            .map(|s| s.to_string());
        let response_id = message
            .get("id")
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .or_else(|| {
                value
                    .get("uuid")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
            });
        // timestamps: accept RFC3339 "timestamp" on the line
        let (start, end) = parse_timestamps(&value);
        if start.is_none() && end.is_none() {
            // require at least one timestamp per AC-2
            continue;
        }
        out.push(LlmCall {
            model: model.to_string(),
            input_tokens,
            output_tokens,
            finish_reason,
            start_unix_nanos: start,
            end_unix_nanos: end,
            response_id,
        });
    }
    out
}

fn parse_timestamps(value: &Value) -> (Option<i64>, Option<i64>) {
    // Claude transcript lines carry a single "timestamp" RFC3339 field.
    let ts = value
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(rfc3339_to_nanos);
    (ts, ts)
}

fn rfc3339_to_nanos(s: &str) -> Option<i64> {
    // Minimal RFC3339 -> unix nanos. Use chrono if available.
    use chrono::{DateTime, Utc};
    s.parse::<DateTime<Utc>>()
        .ok()
        .map(|dt| dt.timestamp_nanos_opt().unwrap_or(0))
}

#[cfg(test)]
mod tests {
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
}

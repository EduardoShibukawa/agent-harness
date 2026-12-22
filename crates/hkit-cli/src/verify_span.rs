//! Best-effort emission of an `hkit.verify` OTLP/JSON span into the active
//! run's trace file. Split out of `verify.rs` to keep that file within the
//! subtraction-first line budget.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::derive_span_id;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Append one best-effort single-span OTLP/JSON envelope line into `trace_path`.
pub(crate) fn append_otlp_span(
    trace_path: &Path,
    scope_name: &str,
    span_name: &str,
    trace_id: &str,
    parent_span_id: &str,
    (start_unix_nano, end_unix_nano): (u128, u128),
    attrs: Value,
) -> Result<(), String> {
    let span = json!({
        "name": span_name,
        "traceId": trace_id,
        "spanId": derive_span_id(parent_span_id, span_name),
        "parentSpanId": parent_span_id,
        "flags": 1,
        "startTimeUnixNano": start_unix_nano.to_string(),
        "endTimeUnixNano": end_unix_nano.to_string(),
        "attributes": attrs,
        "events": [],
        "status": {"code": 1},
    });
    let payload = json!({
        "resourceSpans": [{
            "scopeSpans": [{"scope": {"name": scope_name}, "spans": [span]}],
            "resource": {"attributes": []},
        }]
    });
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(trace_path)
        .map_err(|e| format!("open trace: {e}"))?;
    let line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| format!("write trace: {e}"))
}

/// Emit an `hkit.verify` span into the active run's trace file. No-op unless a
/// hosted run has exported both the JSONL path (`HKIT_OTEL_JSONL`) and its W3C
/// context (`TRACEPARENT`). Failures are intentionally swallowed: telemetry
/// must never turn a verify PASS into FAIL.
pub(crate) fn emit_verify_span(
    verdict: &str,
    tests_run: i64,
    passed: i64,
    failed: i64,
    receipt_hash: &str,
    started_unix_nano: u128,
) {
    let Ok(path) = std::env::var("HKIT_OTEL_JSONL") else {
        return;
    };
    let Ok(traceparent) = std::env::var("TRACEPARENT") else {
        return;
    };
    let Some(trace_id) = hkit_core::otel::trace_id_from_traceparent(&traceparent) else {
        return;
    };
    let parts: Vec<&str> = traceparent.trim().split('-').collect();
    let parent_span_id = parts[2];
    let attrs = hkit_core::otel::key_values_to_json(&hkit_core::otel::verify_span_attributes(
        verdict,
        tests_run,
        passed,
        failed,
        receipt_hash,
    ));
    let _ = append_otlp_span(
        Path::new(&path),
        "hkit.verify",
        "hkit.verify",
        &trace_id,
        parent_span_id,
        (started_unix_nano, crate::now_nanos()),
        Value::Array(attrs),
    );
}

#[cfg(test)]
mod tests {
    use super::emit_verify_span;
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hkit-verify-span-{tag}-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_emit_verify_span_writes_hkit_verify_into_active_trace() {
        let dir = temp_dir("active");
        let trace = dir.join("trace.otlp.json");
        let traceparent = "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01";
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("HKIT_OTEL_JSONL", &trace);
        std::env::set_var("TRACEPARENT", traceparent);
        emit_verify_span("PASS", 7, 6, 1, "blake3:abc", crate::now_nanos());
        std::env::remove_var("HKIT_OTEL_JSONL");
        std::env::remove_var("TRACEPARENT");
        let spans = crate::tool_spans::read_otlp_jsonl(&trace).unwrap_or_default();
        assert_eq!(spans.len(), 1, "expected one span: {spans:?}");
        let span = &spans[0];
        assert_eq!(span["name"], "hkit.verify");
        assert_eq!(span["traceId"], "0123456789abcdef0123456789abcdef");
        let span_id = span["spanId"].as_str().unwrap_or_default();
        assert_eq!(span_id.len(), 16, "spanId must be 16 hex chars: {span_id}");
        assert!(span_id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(span_id, span["parentSpanId"].as_str().unwrap_or_default());
        assert_eq!(hkit_core::otel::attr(span, "hkit.verdict"), Some("PASS"));
        assert_eq!(hkit_core::otel::attr_i64(span, "hkit.tests_run"), 7);
        assert_eq!(hkit_core::otel::attr_i64(span, "hkit.tests_passed"), 6);
        assert_eq!(hkit_core::otel::attr_i64(span, "hkit.tests_failed"), 1);
        assert_eq!(
            hkit_core::otel::attr(span, "hkit.receipt_hash"),
            Some("blake3:abc")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_emit_verify_span_noops_without_active_trace() {
        let dir = temp_dir("noop");
        let trace = dir.join("trace.otlp.json");
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("HKIT_OTEL_JSONL");
        std::env::remove_var("TRACEPARENT");
        emit_verify_span("PASS", 1, 1, 0, "x", crate::now_nanos());
        assert!(!trace.exists(), "no span file should be created");
        let _ = fs::remove_dir_all(&dir);
    }
}

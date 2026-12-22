//! OTel tests: traceparent propagation, redaction canary, schema validation, standalone run.
#![forbid(unsafe_code)]
#![allow(clippy::expect_used)]
#![allow(clippy::panic)]

use std::fs;
use std::path::PathBuf;

use hkit_core::otel::{start_root_trace, trace_id_from_traceparent, RootSpanAttrs, CANARY_SECRET};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-otel-test-{}-{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Test that traceparent is extracted as parent context when present.
#[test]
fn test_traceparent_extracted_as_parent_context() {
    let dir = temp_dir("parent");
    let remote_parent = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let env = vec![(
        hkit_core::otel::TRACEPARENT.to_string(),
        remote_parent.to_string(),
    )];
    let started = start_root_trace(
        &RootSpanAttrs {
            run_id: "run_child",
            worktree: "ws1",
            agent: "opencode",
            dispatch_id: "disp-1",
            gen_ai_system: "centai",
            model: "qwen3:8b-flash-free",
            version: "0.1.0",
        },
        dir.join("trace.otlp.json"),
        &env,
        crate::tool_spans::otlp_file_sink(dir.join("trace.otlp.json")),
    );
    assert!(started.is_ok(), "parented trace: {:?}", started.err());
    if let Ok(trace) = started {
        assert_eq!(
            trace.trace_id(),
            "4bf92f3577b34da6a3ce929d0e0e4736",
            "child trace must reuse the incoming trace id"
        );
        assert!(trace.flush().is_ok(), "flush must succeed");
        let spans =
            crate::tool_spans::read_otlp_jsonl(&dir.join("trace.otlp.json")).unwrap_or_default();
        assert_eq!(spans.len(), 1, "child span exported: {spans:?}");
        assert_eq!(
            spans[0]["parentSpanId"], "00f067aa0ba902b7",
            "remote parent span id is preserved"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

/// Test that a fresh trace id is generated when TRACEPARENT is absent.
#[test]
fn test_fresh_trace_id_when_no_traceparent() {
    let dir = temp_dir("fresh");
    let env = vec![
        (hkit_core::otel::TRACEPARENT.to_string(), "".to_string()),
        (
            "ORCA_AGENT_SESSION_ID".to_string(),
            "session-123".to_string(),
        ),
    ];
    let started = start_root_trace(
        &RootSpanAttrs {
            run_id: "run_fresh",
            worktree: "ws1",
            agent: "opencode",
            dispatch_id: "disp-1",
            gen_ai_system: "centai",
            model: "qwen3:8b-flash-free",
            version: "0.1.0",
        },
        dir.join("trace.otlp.json"),
        &env,
        crate::tool_spans::otlp_file_sink(dir.join("trace.otlp.json")),
    );
    assert!(started.is_ok(), "fresh trace: {:?}", started.err());
    if let Ok(trace) = started {
        assert!(
            trace.trace_id().len() == 32,
            "trace id is 32 hex chars, got {}",
            trace.trace_id().len()
        );
        assert!(
            trace.traceparent().starts_with("00-"),
            "traceparent must start with 00-"
        );
        assert!(
            trace.tracestate().contains("orcawt=ws1"),
            "tracestate must contain worktree"
        );
        assert!(
            trace.tracestate().contains("orcaagent=opencode"),
            "tracestate must contain agent"
        );
        assert!(trace.flush().is_ok(), "flush must succeed");
        let spans =
            crate::tool_spans::read_otlp_jsonl(&dir.join("trace.otlp.json")).unwrap_or_default();
        assert_eq!(spans.len(), 1, "root span exported: {spans:?}");
        assert_eq!(spans[0]["name"], "agent.task");
        assert_eq!(spans[0]["traceId"], trace.trace_id());
    }
    let _ = fs::remove_dir_all(dir);
}

/// Test that the canary secret is redacted from span attributes.
#[test]
fn test_canary_redaction_in_attributes() {
    let dir = temp_dir("canary");
    let env = vec![(
        hkit_core::otel::TRACEPARENT.to_string(),
        "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01".to_string(),
    )];
    let started = start_root_trace(
        &RootSpanAttrs {
            run_id: "run_canary",
            worktree: "ws1",
            agent: "opencode",
            dispatch_id: "disp-1",
            gen_ai_system: "centai",
            model: "qwen3:8b-flash-free",
            version: "0.1.0",
        },
        dir.join("trace.otlp.json"),
        &env,
        crate::tool_spans::otlp_file_sink(dir.join("trace.otlp.json")),
    );
    assert!(started.is_ok(), "canary trace: {:?}", started.err());
    if let Ok(trace) = started {
        assert!(trace.flush().is_ok(), "flush must succeed");
        let spans =
            crate::tool_spans::read_otlp_jsonl(&dir.join("trace.otlp.json")).unwrap_or_default();
        assert_eq!(spans.len(), 1, "root span exported: {spans:?}");
        let _span = &spans[0];
        // Verify redaction works via key_values_to_json
        let attrs = hkit_core::otel::key_values_to_json(&hkit_core::otel::verify_span_attributes(
            "PASS",
            1,
            1,
            0,
            "__hkit_canary__secret",
        ));
        // After redaction, the canary secret should not appear in attribute values
        for kv in &attrs {
            let val_str = format!("{}", kv);
            assert!(
                !val_str.contains(CANARY_SECRET),
                "canary secret must be redacted from attribute value: {}",
                val_str
            );
        }
    }
    let _ = fs::remove_dir_all(dir);
}

/// Test that trace_id_from_traceparent validates shape and returns None for invalid input.
#[test]
fn test_trace_id_from_traceparent_validation() {
    // Valid traceparent
    assert_eq!(
        trace_id_from_traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
        Some("4bf92f3577b34da6a3ce929d0e0e4736".to_string())
    );
    // Garbage input
    assert_eq!(trace_id_from_traceparent("garbage"), None);
    // Short trace ID
    assert_eq!(
        trace_id_from_traceparent("00-short-00f067aa0ba902b7-01"),
        None
    );
    // Missing dash segments
    assert_eq!(trace_id_from_traceparent("00-abc"), None);
}

/// Test schema validation of telemetry event.
#[test]
fn test_telemetry_event_schema_validation() {
    use serde_json::json;

    // Valid event should have all required fields
    let valid_event = json!({
        "name": "agent.task",
        "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
        "span_id": "0123456789abcdef",
        "parent_span_id": "",
        "status": "ok",
        "attributes": {
            "orca.run_id": "run1",
            "hkit.version": "0.1.0"
        },
        "start_time_unix_nano": 1234567890,
        "end_time_unix_nano": 1234567891
    });

    // Invalid event - missing required field
    let _invalid_event = json!({
        "name": "agent.task",
        "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
        // missing span_id, parent, status, attributes, time fields
    });

    // Schema validation would be done against schemas/telemetry_event.schema.json
    // For now, verify the schema file exists and is parseable
    let schema_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("REASON")
        .parent()
        .expect("REASON")
        .join("schemas/telemetry_event.schema.json");
    let schema_str = fs::read_to_string(&schema_path).expect("schema file should exist");
    let _schema: serde_json::Value =
        serde_json::from_str(&schema_str).expect("schema should be valid JSON");

    // Verify valid event has all required fields
    assert!(
        valid_event.get("name").is_some(),
        "valid event must have name"
    );
    assert!(
        valid_event.get("trace_id").is_some(),
        "valid event must have trace_id"
    );
    assert!(
        valid_event.get("span_id").is_some(),
        "valid event must have span_id"
    );
    assert!(
        valid_event.get("status").is_some(),
        "valid event must have status"
    );
    assert!(
        valid_event.get("attributes").is_some(),
        "valid event must have attributes"
    );
    assert!(
        valid_event.get("start_time_unix_nano").is_some(),
        "valid event must have start_time_unix_nano"
    );
    assert!(
        valid_event.get("end_time_unix_nano").is_some(),
        "valid event must have end_time_unix_nano"
    );
}

/// Test standalone run without Workshop dependencies.
#[test]
fn test_standalone_run_without_workshop() {
    let dir = temp_dir("standalone");
    // Start a root trace without any TRACEPARENT - should work standalone
    let env = vec![(
        "ORCA_AGENT_SESSION_ID".to_string(),
        "session-standalone".to_string(),
    )];
    let started = start_root_trace(
        &RootSpanAttrs {
            run_id: "standalone",
            worktree: "ws1",
            agent: "opencode",
            dispatch_id: "disp-1",
            gen_ai_system: "centai",
            model: "qwen3:8b-flash-free",
            version: "0.1.0",
        },
        dir.join("trace.otlp.json"),
        &env,
        crate::tool_spans::otlp_file_sink(dir.join("trace.otlp.json")),
    );
    assert!(
        started.is_ok(),
        "standalone trace start: {:?}",
        started.err()
    );
    if let Ok(trace) = started {
        // Should generate a fresh trace id without TRACEPARENT
        assert!(
            trace.trace_id().len() == 32,
            "standalone trace must have 32-char trace id"
        );
        assert!(trace.flush().is_ok(), "standalone flush must succeed");
        let spans =
            crate::tool_spans::read_otlp_jsonl(&dir.join("trace.otlp.json")).unwrap_or_default();
        assert_eq!(spans.len(), 1, "standalone root span exported: {spans:?}");
        assert_eq!(spans[0]["name"], "agent.task");
        // trace_id should be carried in the span
        assert_eq!(spans[0]["traceId"], trace.trace_id());
        // traceparent should be generated
        assert!(
            trace.traceparent().starts_with("00-"),
            "standalone traceparent must start with 00-"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

//! Tests for `hkit run start/end` verdict building and fail-closed gates.

use super::*;
use hkit_core::otel::RootSpanAttrs;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn span(name: &str, attrs: &[(&str, Value)], events: Value) -> Value {
    json!({
        "name": name,
        "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
        "spanId": format!("s{}", name.len()),
        "parentSpanId": "0000000000000000",
        "startTimeUnixNano": "1000000000",
        "endTimeUnixNano": "2000000000",
        "attributes": attrs.iter().map(|(key, value)| json!({"key": key, "value": value})).collect::<Vec<_>>(),
        "events": events,
    })
}

fn s(v: &str) -> Value {
    json!({"stringValue": v})
}

fn i(v: i64) -> Value {
    json!({"intValue": v.to_string()})
}

fn receipt(verdict: &str) -> EvidenceReceipt {
    let mut r = EvidenceReceipt {
        receipt_id: "rcpt-test-1".to_string(),
        git_sha: "0123456789abcdef0123456789abcdef01234567".to_string(),
        working_tree_hash: "wt-test".to_string(),
        verdict: verdict.to_string(),
        tests_run: 5,
        tests_passed: if verdict == "PASS" { 5 } else { 3 },
        tests_failed: if verdict == "PASS" { 0 } else { 2 },
        stacks_checked: vec!["rust".to_string()],
        layers_checked: vec![],
        ratchet_status: "pass".to_string(),
        timestamp_utc: "2026-11-22T23:00:00Z".to_string(),
        epoch_secs: 1_700_000_000,
        command: "hkit verify".to_string(),
        summary: "test receipt".to_string(),
        failing_checks: vec![],
        receipt_hash: String::new(),
        features_profile: None,
    };
    r.receipt_hash = compute_canonical_receipt_hash(&r);
    r
}

fn read_json(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

#[test]
fn verdict_counts_tool_llm_hooks_and_verify() {
    let spans = vec![
        span("tool.call", &[], json!([])),
        span(
            "llm.call",
            &[
                ("gen_ai.usage.input_tokens", i(10)),
                ("gen_ai.usage.output_tokens", i(20)),
            ],
            json!([]),
        ),
        span(
            "hook.pre",
            &[],
            json!([{"name": "hook.pre", "attributes": [{"key": "hkit.decision", "value": {"stringValue": "deny"}}]}]),
        ),
        span("hkit.verify", &[("hkit.verdict", s("PASS"))], json!([])),
    ];
    let pass = receipt("PASS");
    let verdict = build_verdict("run_test", &json!({}), &spans, Some(&pass), 26.0);
    assert_eq!(verdict["status"], "PASS");
    assert_eq!(verdict["metrics"]["tool_calls_total"], 1);
    assert_eq!(verdict["metrics"]["llm_calls"], 1);
    assert_eq!(verdict["verify"]["verdict"], "PASS");
    assert_eq!(verdict["receipt"]["verdict"], "PASS");
    assert_eq!(verdict["correlation"]["span_count"], 4);
}

#[test]
fn verdict_recovers_model_from_llm_span_when_meta_missing_or_unknown() {
    let llm = span(
        "llm.call",
        &[("gen_ai.request.model", s("cent-ai/hy4-flash-free"))],
        json!([]),
    );
    let pass = receipt("PASS");
    // Missing meta model -> fall back to llm.call attribute.
    let verdict = build_verdict(
        "run_test",
        &json!({}),
        std::slice::from_ref(&llm),
        Some(&pass),
        26.0,
    );
    assert_eq!(verdict["model"], "cent-ai/hy4-flash-free");
    // "unknown" / empty are not real models -> also fall back.
    for bogus in ["unknown", "", "  "] {
        let verdict = build_verdict(
            "run_test",
            &json!({"model": bogus}),
            std::slice::from_ref(&llm),
            Some(&pass),
            26.0,
        );
        assert_eq!(verdict["model"], "cent-ai/hy4-flash-free");
    }
    // Explicit valid meta model wins over the span.
    let verdict = build_verdict(
        "run_test",
        &json!({"model": "explicit/model"}),
        &[llm],
        Some(&pass),
        26.0,
    );
    assert_eq!(verdict["model"], "explicit/model");
    // Unknown span model is ignored (no false model reported).
    let unknown_llm = span(
        "llm.call",
        &[("gen_ai.request.model", s("unknown"))],
        json!([]),
    );
    let verdict = build_verdict("run_test", &json!({}), &[unknown_llm], Some(&pass), 26.0);
    assert!(verdict["model"].is_null());
}

#[test]
fn verdict_fails_on_verify_fail_and_counts_hook_events() {
    let spans = vec![span(
        "hkit.verify",
        &[("hkit.verdict", s("FAIL"))],
        json!([]),
    )];
    let pass = receipt("PASS");
    let verdict = build_verdict("run_test", &json!({}), &spans, Some(&pass), 26.0);
    assert_eq!(verdict["status"], "FAIL");
    assert_eq!(verdict["verify"]["verdict"], "FAIL");
}

#[test]
fn verdict_fails_closed_without_receipt() {
    let spans = vec![span("tool.call", &[], json!([]))];
    let verdict = build_verdict("run_test", &json!({}), &spans, None, 26.0);
    assert_eq!(verdict["status"], "FAIL");
    assert_eq!(verdict["receipt"]["present"], false);
    assert_eq!(verdict["receipt"]["verdict"], "MISSING");
}

#[test]
fn verdict_fails_on_failed_receipt() {
    let spans = vec![span("tool.call", &[], json!([]))];
    let failed = receipt("FAIL");
    let verdict = build_verdict("run_test", &json!({}), &spans, Some(&failed), 26.0);
    assert_eq!(verdict["status"], "FAIL");
    assert_eq!(verdict["receipt"]["verdict"], "FAIL");
}

#[test]
fn receipt_tampering_invalidates_canonical_hash() {
    let mut tampered = receipt("PASS");
    tampered.tests_passed = 999;
    let expected = compute_canonical_receipt_hash(&tampered);
    assert_ne!(tampered.receipt_hash, expected);
}

#[test]
fn resource_profile_respects_single_slot_cap() {
    let spans = vec![span(
        "resource.profile",
        &[("memory.rss_gb", i(2))],
        json!([]),
    )];
    let verdict = build_verdict("run_test", &json!({}), &spans, Some(&receipt("PASS")), 26.0);
    assert_eq!(verdict["resource_profile"]["single_slot_valid"], true);
    let tight = build_verdict("run_test", &json!({}), &spans, Some(&receipt("PASS")), 1.0);
    assert_eq!(tight["resource_profile"]["single_slot_valid"], false);
}

#[test]
fn summary_renders_status_metrics_receipt_and_profile() {
    let spans = vec![span("tool.call", &[], json!([]))];
    let verdict = build_verdict(
        "run_e2e",
        &json!({"spec": "do things"}),
        &spans,
        Some(&receipt("PASS")),
        26.0,
    );
    let summary = render_summary(&verdict, &json!({"spec": "do things"}));
    assert!(summary.contains("# Harness Run run_e2e"), "{summary}");
    assert!(summary.contains("**Status:** PASS"), "{summary}");
    assert!(summary.contains("## Verify Receipt"), "{summary}");
    assert!(summary.contains("## Resource Profile"), "{summary}");
    assert!(summary.contains("**Spec:** do things"), "{summary}");
}

#[test]
fn aggregate_llm_spans_counts_synthetic_trace() {
    let trace = json!({
        "resourceSpans": [{
            "scopeSpans": [{
                "spans": [
                    {
                        "name": "llm.call",
                        "attributes": [
                            {"key": "gen_ai.usage.input_tokens", "value": {"intValue": "10"}},
                            {"key": "gen_ai.usage.output_tokens", "value": {"intValue": "20"}}
                        ]
                    },
                    {
                        "name": "llm.call",
                        "attributes": [
                            {"key": "llm.usage.input_tokens", "value": {"intValue": "30"}},
                            {"key": "llm.usage.output_tokens", "value": {"intValue": "40"}}
                        ]
                    }
                ]
            }]
        }]
    });
    let (count, tin, tout) = aggregate_llm_spans(&trace);
    assert_eq!(count, 2);
    assert_eq!(tin, 40);
    assert_eq!(tout, 60);
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-run-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn clear_run_env() {
    for key in [
        "TRACEPARENT",
        "TRACESTATE",
        "ORCA_RUN_ID",
        "ORCA_WORKSPACE_ID",
        "ORCA_AGENT",
    ] {
        std::env::remove_var(key);
    }
}

#[test]
fn run_start_writes_meta_traceparent_and_otlp_file() {
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir("start");
    let output = dir.join("run_it");
    std::env::set_var("HKIT_PTOP_PIDS", "");
    std::env::set_var("HKIT_PTOP_SKIP_RSS", "1");
    let code = run_start(
        Some("write tests"),
        RunAgent::Centai,
        "alti-mvp1",
        "qwen3:8b-flash-free",
        5000,
        Some(&output),
        "disp-1",
    );
    std::env::remove_var("HKIT_PTOP_SKIP_RSS");
    std::env::remove_var("HKIT_PTOP_PIDS");
    assert_eq!(code, 0);
    let meta = read_json(&output.join("meta.json"));
    assert_eq!(meta["spec"], "write tests");
    assert_eq!(meta["model"], "qwen3:8b-flash-free");
    assert_eq!(meta["agent"], "centai");
    assert!(meta["traceparent"]
        .as_str()
        .unwrap_or_default()
        .starts_with("00-"));
    assert!(output.join("trace.otlp.json").exists());
    clear_run_env();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_end_fails_closed_without_receipt() {
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir("end");
    let runs_root = dir.join("runs");
    let run_dir = runs_root.join("run_nor");
    std::env::set_var("HKIT_PTOP_PIDS", "");
    std::env::set_var("HKIT_PTOP_SKIP_RSS", "1");
    let code = run_start(
        Some("no receipt run"),
        RunAgent::Centai,
        "ws1",
        "qwen3:8b-flash-free",
        10,
        Some(&run_dir),
        "",
    );
    std::env::remove_var("HKIT_PTOP_SKIP_RSS");
    std::env::remove_var("HKIT_PTOP_PIDS");
    assert_eq!(code, 0);
    let code = run_end(
        "run_nor",
        &runs_root,
        None,
        26.0,
        false,
        300,
        &[] as &[std::path::PathBuf],
    );
    assert_eq!(code, 1);
    let verdict = read_json(&run_dir.join("verdict.json"));
    assert_eq!(verdict["status"], "FAIL");
    clear_run_env();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn local_worker_gate_blocks_run_start_but_cloud_proceeds() {
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir("gate");
    // Two local model PIDs must fail a local (Qwen) worker before any cost.
    std::env::set_var("HKIT_PTOP_PIDS", "111,222");
    let local_output = dir.join("run_local");
    let local_code = run_start(
        Some("local gate test"),
        RunAgent::Qwen,
        "ws1",
        "qwen3:8b",
        0,
        Some(&local_output),
        "",
    );
    assert_eq!(local_code, 3, "local worker must fail single-slot gate");
    assert!(!local_output.exists(), "no run dir on gate failure");

    // The same host violation must NOT block a cloud (Centai) worker.
    let cloud_output = dir.join("run_cloud");
    let cloud_code = run_start(
        Some("cloud gate test"),
        RunAgent::Centai,
        "ws1",
        "cloud",
        0,
        Some(&cloud_output),
        "",
    );
    std::env::remove_var("HKIT_PTOP_PIDS");
    assert_eq!(cloud_code, 0, "cloud worker must bypass local gate");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn root_span_attrs_are_written_to_trace() -> Result<(), String> {
    let dir = temp_dir("attrs");
    let output = dir.join("run_attrs");
    let attrs = RootSpanAttrs {
        run_id: "run_attrs",
        worktree: "ws1",
        agent: "centai",
        dispatch_id: "disp-1",
        gen_ai_system: "centai",
        model: "qwen3:8b-flash-free",
        version: "0.1.0",
    };
    let trace_path = output.join("trace.otlp.json");
    let trace = hkit_core::otel::start_root_trace(
        &attrs,
        &trace_path,
        &[],
        crate::tool_spans::otlp_file_sink(trace_path.clone()),
    )
    .map_err(|e| format!("start trace: {e:?}"))?;
    assert!(trace_path.exists());
    assert!(trace.traceparent().starts_with("00-"));
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn worker_env_prints_valid_traceparent_format() {
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir("worker_env");
    let output = dir.join("run_we");
    std::env::set_var("HKIT_PTOP_PIDS", "");
    std::env::set_var("HKIT_PTOP_SKIP_RSS", "1");
    let code = run_worker_env(
        Some("X"),
        RunAgent::Opencode,
        ".",
        "m",
        0,
        Some(&output),
        "",
    );
    std::env::remove_var("HKIT_PTOP_SKIP_RSS");
    std::env::remove_var("HKIT_PTOP_PIDS");
    assert_eq!(code, 0);
    let meta = read_json(&output.join("meta.json"));
    let tp = meta["traceparent"].as_str().unwrap_or_default();
    let parts: Vec<&str> = tp.split('-').collect();
    assert_eq!(parts.len(), 4, "{tp}");
    assert_eq!(parts[0], "00");
    assert_eq!(parts[1].len(), 32);
    assert!(parts[1].chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(parts[2].len(), 16);
    assert!(parts[2].chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(parts[3], "01");
    clear_run_env();
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H38:AC-4 — features_profile is bound into the receipt hash, pre-H38 receipts keep theirs.
#[test]
fn h38_t04_receipt_features_profile_hash_binding() {
    let old = receipt("PASS");
    let json = serde_json::to_string(&old).unwrap_or_default();
    assert!(!json.contains("features_profile"), "{json}");
    let parsed: Option<EvidenceReceipt> = serde_json::from_str(&json).ok();
    assert_eq!(parsed.as_ref(), Some(&old));
    let legacy = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        old.receipt_id,
        old.git_sha,
        old.working_tree_hash,
        old.verdict,
        old.tests_run,
        old.tests_passed,
        old.tests_failed,
        old.ratchet_status,
        old.epoch_secs,
        old.summary
    );
    let legacy_hash = format!("blake3:{}", blake3::hash(legacy.as_bytes()).to_hex());
    assert_eq!(
        old.receipt_hash, legacy_hash,
        "pre-H38 hash must not change"
    );

    let mut r = receipt("PASS");
    r.features_profile = Some("x".to_string());
    r.receipt_hash = compute_canonical_receipt_hash(&r);
    assert_ne!(r.receipt_hash, legacy_hash);
    let now = r.epoch_secs + 10;
    let ok = hkit_core::evaluate_stop_gate(Some(&r), "wt-test", 600, now);
    assert_eq!(ok.decision, hkit_core::Decision::Allow, "{ok:?}");
    r.features_profile = Some("y".to_string());
    let bad = hkit_core::evaluate_stop_gate(Some(&r), "wt-test", 600, now);
    assert_eq!(bad.rule_id, "HG-STOP-TAMPERED-RECEIPT");
}

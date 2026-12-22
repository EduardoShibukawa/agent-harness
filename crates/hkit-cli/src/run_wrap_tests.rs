use super::*;
use serde_json::json;
use std::path::Path;

fn cmd(args: &[&str]) -> Vec<String> {
    std::iter::once("agent")
        .chain(args.iter().copied())
        .map(str::to_string)
        .collect()
}

fn llm_span(model: &str) -> String {
    json!({
        "resourceSpans": [{
            "scopeSpans": [{
                "spans": [{
                    "name": "llm.call",
                    "traceId": "tid",
                    "startTimeUnixNano": "1",
                    "endTimeUnixNano": "2",
                    "attributes": [{
                        "key": "gen_ai.request.model",
                        "value": {"stringValue": model}
                    }]
                }]
            }]
        }]
    })
    .to_string()
}

fn trace_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-runwrap-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn model_from_args_supports_separate_equals_and_short_flags() {
    assert_eq!(
        model_from_args(&cmd(&["--model", "cent-ai/hy4-flash-free"])),
        Some("cent-ai/hy4-flash-free".to_string())
    );
    assert_eq!(
        model_from_args(&cmd(&["--model=cent-ai/hy4-flash-free"])),
        Some("cent-ai/hy4-flash-free".to_string())
    );
    assert_eq!(
        model_from_args(&cmd(&["-m", "cent-ai/hy4-flash-free"])),
        Some("cent-ai/hy4-flash-free".to_string())
    );
    assert_eq!(model_from_args(&cmd(&["run", "task"])), None);
    assert_eq!(model_from_args(&cmd(&["--model", ""])), None);
}

#[test]
fn patch_root_times_updates_only_matching_root_span() {
    let dir = trace_dir("times");
    let path = dir.join("trace.otlp.json");
    let other = json!({
        "resourceSpans": [{"scopeSpans": [{"spans": [{
            "name": "llm.call", "traceId": "tid", "startTimeUnixNano": "1", "endTimeUnixNano": "2"
        }]}]}]
    });
    let root = json!({
        "resourceSpans": [{"scopeSpans": [{"spans": [{
            "name": "agent.task", "traceId": "tid", "startTimeUnixNano": "1", "endTimeUnixNano": "2"
        }]}]}]
    });
    fs::write(
        &path,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&other).unwrap_or_default(),
            serde_json::to_string(&root).unwrap_or_default()
        ),
    )
    .unwrap_or_default();
    patch_root_times(&path, 100, 200, "tid");
    let spans = crate::tool_spans::read_otlp_jsonl(&path).unwrap_or_default();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0]["startTimeUnixNano"], "1");
    assert_eq!(spans[0]["endTimeUnixNano"], "2");
    assert_eq!(spans[1]["startTimeUnixNano"], "100");
    assert_eq!(spans[1]["endTimeUnixNano"], "200");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H25:AC-6
#[test]
fn observed_model_picks_first_seen_on_tie() {
    let dir = trace_dir("tie");
    let path = dir.join("trace.otlp.json");
    let _ = fs::write(
        &path,
        format!("{}\n{}\n", llm_span("a/model"), llm_span("b/model")),
    );
    assert_eq!(observed_model(&path), Some("a/model".to_string()));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H25:AC-6
#[test]
fn observed_model_ignores_unknown_even_when_more_frequent() {
    let dir = trace_dir("unknown");
    let path = dir.join("trace.otlp.json");
    let _ = fs::write(
        &path,
        format!(
            "{}\n{}\n{}\n{}\n",
            llm_span("unknown"),
            llm_span(""),
            llm_span("real/model"),
            llm_span("unknown")
        ),
    );
    assert_eq!(observed_model(&path), Some("real/model".to_string()));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H25:AC-6
#[test]
fn observed_model_parses_pretty_multiline_object() {
    let dir = trace_dir("multiline");
    let path = dir.join("trace.otlp.json");
    let pretty = serde_json::to_string_pretty(&json!({
        "resourceSpans": [{
            "scopeSpans": [{
                "spans": [{
                    "name": "llm.call",
                    "attributes": [{
                        "key": "gen_ai.request.model",
                        "value": {"stringValue": "hy4-flash-free"}
                    }]
                }]
            }]
        }]
    }))
    .unwrap_or_default();
    let _ = fs::write(&path, pretty);
    assert_eq!(observed_model(&path), Some("hy4-flash-free".to_string()));
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H25:AC-6
#[test]
fn observed_model_none_without_llm_spans() {
    let dir = trace_dir("nospans");
    let path = dir.join("trace.otlp.json");
    let _ = fs::write(
        &path,
        json!({
            "resourceSpans": [{
                "scopeSpans": [{
                    "spans": [{"name": "tool.call"}]
                }]
            }]
        })
        .to_string(),
    );
    assert_eq!(observed_model(&path), None);
    let _ = fs::remove_dir_all(&dir);
}

fn with_wrap_env(body: impl FnOnce()) {
    let _env = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let saved: Vec<(&str, Option<String>)> = [
        "ORCA_AGENT_SESSION_ID",
        "ORCA_AGENT_MODEL",
        "ORCA_AGENT",
        "ORCA_WORKSPACE_ID",
    ]
    .into_iter()
    .map(|key| (key, env::var(key).ok()))
    .collect();
    std::env::set_var("ORCA_AGENT_SESSION_ID", "ac6-session");
    std::env::remove_var("ORCA_AGENT_MODEL");
    std::env::remove_var("ORCA_AGENT");
    std::env::remove_var("ORCA_WORKSPACE_ID");
    body();
    for (key, value) in saved {
        match value {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }
}

fn read_meta(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap_or_default()).unwrap_or_default()
}

// SPEC-H25:AC-6
#[test]
fn run_wrap_backfills_model_from_observed_llm_spans() {
    with_wrap_env(|| {
        let dir = trace_dir("backfill");
        let output = dir.join("wrap");
        let script = format!(
            "printf '%s\\n' '{}' '{}' '{}' >> \"$HKIT_OTEL_JSONL\"",
            llm_span("hy4-flash-free"),
            llm_span("hy4-flash-free"),
            llm_span("other")
        );
        let command = vec!["sh".to_string(), "-c".to_string(), script];
        let code = run_wrap(&command, Some(&output), None, None, None);
        assert_eq!(code, 0);
        let meta = read_meta(&output.join("meta.json"));
        assert_eq!(meta["model"], "hy4-flash-free");
        assert_eq!(meta["run_id"], "wrap_ac6-session");
        assert!(!meta["trace_id"].as_str().unwrap_or_default().is_empty());
        let _ = fs::remove_dir_all(&dir);
    });
}

// SPEC-H25:AC-6
#[test]
fn run_wrap_keeps_explicit_model() {
    with_wrap_env(|| {
        let dir = trace_dir("explicit");
        let output = dir.join("wrap");
        let command = vec!["sh".to_string(), "-c".to_string(), "true".to_string()];
        let code = run_wrap(&command, Some(&output), None, None, Some("x/y"));
        assert_eq!(code, 0);
        let meta = read_meta(&output.join("meta.json"));
        assert_eq!(meta["model"], "x/y");
        let _ = fs::remove_dir_all(&dir);
    });
}

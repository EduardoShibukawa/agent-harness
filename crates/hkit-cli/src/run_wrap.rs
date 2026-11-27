//! `hkit run wrap -- <command>`: wrap a command with a trace context derived
//! from the Orca session identity. Any Orca session launched through this
//! wrapper is traceable by default — no manual `hkit run start` required.
//!
//! Reads `ORCA_AGENT_SESSION_ID` (required), derives a `run_id` from it,
//! creates the root span via `start_root_trace` (which seeds `orcasess` from
//! the env), injects `TRACEPARENT`/`TRACESTATE`/`HKIT_OTEL_JSONL`/`ORCA_RUN_ID`/
//! `ORCA_WORKSPACE_ID`/`ORCA_AGENT` into the child process env, spawns the
//! command, waits for it, and flushes the root span.

use crate::now_nanos;
use crate::util::{format_utc_iso, now_epoch_secs};
use hkit_core::otel::RootSpanAttrs;
use serde_json::json;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolve the model from `--model <val>`, `--model=<val>` or `-m <val>` in the
/// wrapped command's args. The explicit `--model` CLI flag on `hkit run wrap`
/// and `ORCA_AGENT_MODEL` take precedence over these (checked by the caller).
fn model_from_args(command: &[String]) -> Option<String> {
    let mut args = command.iter().skip(1);
    while let Some(arg) = args.next() {
        if let Some(value) = arg.strip_prefix("--model=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        if arg == "--model" || arg == "-m" {
            if let Some(value) = args.next() {
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

/// Patch the matching root `agent.task` span in a single parsed OTLP line.
/// Returns whether a span was patched. Uses `let-else` early returns to keep
/// nesting shallow.
fn patch_root_in_line(
    value: &mut serde_json::Value,
    start_nanos: u128,
    end_nanos: u128,
    trace_id: &str,
) -> bool {
    let Some(spans) = value
        .get_mut("resourceSpans")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return false;
    };
    let mut patched = false;
    for group in spans.iter_mut() {
        let Some(scope_spans) = group
            .get_mut("scopeSpans")
            .and_then(serde_json::Value::as_array_mut)
        else {
            continue;
        };
        for scope in scope_spans.iter_mut() {
            let Some(spans) = scope
                .get_mut("spans")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for span in spans.iter_mut() {
                let is_root = span.get("name").and_then(serde_json::Value::as_str)
                    == Some("agent.task")
                    && span.get("traceId").and_then(serde_json::Value::as_str) == Some(trace_id);
                if is_root {
                    span["startTimeUnixNano"] = serde_json::Value::String(start_nanos.to_string());
                    span["endTimeUnixNano"] = serde_json::Value::String(end_nanos.to_string());
                    patched = true;
                }
            }
        }
    }
    patched
}

/// Patch the root `agent.task` span's `startTimeUnixNano` / `endTimeUnixNano`
/// in `trace.otlp.json` to the wrapped command's execution window. The root span
/// is flushed early (before spawning) for crash resilience, so its SDK times
/// predates the command; this post-processing corrects them once it exits.
/// Failures are intentionally swallowed: telemetry must never change the exit code.
fn patch_root_times(path: &Path, start_nanos: u128, end_nanos: u128, trace_id: &str) {
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let mut lines: Vec<String> = Vec::new();
    let mut patched = false;
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut value: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => {
                lines.push(line.to_string());
                continue;
            }
        };
        if !patched {
            patched = patch_root_in_line(&mut value, start_nanos, end_nanos, trace_id);
        }
        if let Ok(out) = serde_json::to_string(&value) {
            lines.push(out);
        }
    }
    if patched {
        let _ = fs::write(path, format!("{}\n", lines.join("\n")));
    }
}

fn gen_ai_system(agent: &str) -> &'static str {
    match agent {
        "centai" => "centai",
        "qwen" => "ollama",
        "dsh" => "deepseek",
        _ => "openai",
    }
}

fn default_runs_root() -> PathBuf {
    PathBuf::from(".storage/harness/runs")
}

pub(crate) fn run_wrap(
    command: &[String],
    output: Option<&Path>,
    agent: Option<&str>,
    worktree: Option<&str>,
    model: Option<&str>,
) -> u8 {
    if command.is_empty() {
        eprintln!("hkit run wrap: no command given (usage: hkit run wrap -- <command> [args...])");
        return 1;
    }
    let session_id = env::var("ORCA_AGENT_SESSION_ID").unwrap_or_default();
    if session_id.trim().is_empty() {
        eprintln!(
            "hkit run wrap: ORCA_AGENT_SESSION_ID not set (must be launched from an Orca session)"
        );
        return 1;
    }
    let session_id = session_id.trim().to_string();
    let run_id = format!("wrap_{session_id}");
    let agent_str = agent
        .map(|s| s.to_string())
        .or_else(|| env::var("ORCA_AGENT").ok())
        .unwrap_or_else(|| "opencode".to_string());
    let worktree_str = worktree
        .map(|s| s.to_string())
        .or_else(|| env::var("ORCA_WORKSPACE_ID").ok())
        .unwrap_or_else(|| ".".to_string());
    let model_str = model
        .map(|s| s.to_string())
        .or_else(|| {
            env::var("ORCA_AGENT_MODEL")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| model_from_args(command))
        .unwrap_or_else(|| "unknown".to_string());
    let output = output
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| default_runs_root().join(&run_id));
    let attrs = RootSpanAttrs {
        run_id: &run_id,
        worktree: &worktree_str,
        agent: &agent_str,
        dispatch_id: &session_id,
        gen_ai_system: gen_ai_system(&agent_str),
        model: &model_str,
        version: env!("CARGO_PKG_VERSION"),
    };
    let env_slice: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| {
            matches!(
                k.as_str(),
                "TRACEPARENT"
                    | "TRACESTATE"
                    | "ORCA_AGENT_SESSION_ID"
                    | "ORCA_AGENT_SESSION_SPAWN_TOKEN"
                    | "ORCA_RUN_ID"
                    | "ORCA_WORKSPACE_ID"
                    | "ORCA_AGENT"
            )
        })
        .collect();
    let trace =
        match hkit_core::otel::start_root_trace(&attrs, output.join("trace.otlp.json"), &env_slice)
        {
            Ok(trace) => trace,
            Err(err) => {
                eprintln!("hkit run wrap: failed to start trace: {err}");
                return 1;
            }
        };
    if let Err(err) = fs::create_dir_all(&output) {
        eprintln!("hkit run wrap: cannot create {}: {err}", output.display());
        return 1;
    }
    let meta = json!({
        "run_id": run_id,
        "trace_id": trace.trace_id(),
        "agent": agent_str,
        "worktree": worktree_str,
        "model": model_str,
        "session_id": session_id,
        "started_at": format_utc_iso(now_epoch_secs()),
        "traceparent": trace.traceparent(),
        "tracestate": trace.tracestate(),
    });
    if let Err(err) = fs::write(
        output.join("meta.json"),
        serde_json::to_string_pretty(&meta).unwrap_or_default(),
    ) {
        eprintln!("hkit run wrap: cannot write meta.json: {err}");
        return 1;
    }
    // Flush the root span so trace.otlp.json exists even if the child is killed.
    if let Err(err) = trace.flush() {
        eprintln!("hkit run wrap: flush failed: {err}");
        return 1;
    }
    // Inject the trace context into the child process env.
    let traceparent = trace.traceparent().to_string();
    let tracestate = trace.tracestate().to_string();
    let otel_jsonl = output.join("trace.otlp.json");
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..])
        .env("TRACEPARENT", &traceparent)
        .env("TRACESTATE", &tracestate)
        .env("HKIT_OTEL_JSONL", &otel_jsonl)
        .env("ORCA_RUN_ID", &run_id)
        .env("ORCA_WORKSPACE_ID", &worktree_str)
        .env("ORCA_AGENT", &agent_str)
        .env("ORCA_AGENT_SESSION_ID", &session_id);
    let start_nanos = now_nanos();
    let status = match cmd.status() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("hkit run wrap: failed to spawn command: {err}");
            return 1;
        }
    };
    let end_nanos = now_nanos();
    // Flush again so any spans the child appended are captured.
    let _ = trace.flush();
    // The root span was flushed before spawn (for crash resilience), so correct
    // its times to reflect the wrapped command's actual execution window.
    patch_root_times(&otel_jsonl, start_nanos, end_nanos, trace.trace_id());
    // An unresolved model can be recovered from the spans the child emitted.
    if model_str == "unknown" {
        if let Some(observed) = observed_model(&otel_jsonl) {
            let meta_path = output.join("meta.json");
            if let Ok(raw) = fs::read_to_string(&meta_path) {
                if let Ok(mut meta) = serde_json::from_str::<serde_json::Value>(&raw) {
                    meta["model"] = serde_json::Value::String(observed);
                    if let Ok(pretty) = serde_json::to_string_pretty(&meta) {
                        let _ = fs::write(&meta_path, pretty);
                    }
                }
            }
        }
    }
    let code = status.code().unwrap_or(1);
    println!(
        "run_id={run_id} trace_id={} output={} exit={code}",
        trace.trace_id(),
        output.display()
    );
    code as u8
}

/// Most frequent `gen_ai.request.model` among `llm.call` spans in a trace.
/// Streams concatenated/JSONL objects; ties go to the first seen model.
fn observed_model(trace: &Path) -> Option<String> {
    let raw = fs::read_to_string(trace).ok()?;
    let mut counts: Vec<(String, usize)> = Vec::new();
    for value in serde_json::Deserializer::from_str(&raw).into_iter::<serde_json::Value>() {
        let Ok(value) = value else { break };
        let Some(groups) = value
            .get("resourceSpans")
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };
        for group in groups {
            let Some(scopes) = group
                .get("scopeSpans")
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            for scope in scopes {
                let Some(spans) = scope.get("spans").and_then(serde_json::Value::as_array) else {
                    continue;
                };
                for span in spans {
                    if span.get("name").and_then(serde_json::Value::as_str) != Some("llm.call") {
                        continue;
                    }
                    let Some(model) = hkit_core::otel::attr(span, "gen_ai.request.model") else {
                        continue;
                    };
                    let model = model.trim();
                    if model.is_empty() || model == "unknown" {
                        continue;
                    }
                    if let Some(entry) = counts.iter_mut().find(|(m, _)| m == model) {
                        entry.1 += 1;
                    } else {
                        counts.push((model.to_string(), 1));
                    }
                }
            }
        }
    }
    let mut best: Option<&(String, usize)> = None;
    for entry in &counts {
        if best.is_none_or(|(_, n)| entry.1 > *n) {
            best = Some(entry);
        }
    }
    best.map(|(model, _)| model.clone())
}

#[cfg(test)]
#[path = "run_wrap_tests.rs"]
mod tests;

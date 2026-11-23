//! `hkit run wrap -- <command>`: wrap a command with a trace context derived
//! from the Orca session identity. Any Orca session launched through this
//! wrapper is traceable by default — no manual `hkit run start` required.
//!
//! Reads `ORCA_AGENT_SESSION_ID` (required), derives a `run_id` from it,
//! creates the root span via `start_root_trace` (which seeds `orcasess` from
//! the env), injects `TRACEPARENT`/`TRACESTATE`/`HKIT_OTEL_JSONL`/`ORCA_RUN_ID`/
//! `ORCA_WORKSPACE_ID`/`ORCA_AGENT` into the child process env, spawns the
//! command, waits for it, and flushes the root span.

use crate::util::{format_utc_iso, now_epoch_secs};
use hkit_core::otel::RootSpanAttrs;
use serde_json::json;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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
        .or_else(|| env::var("ORCA_AGENT_MODEL").ok())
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
    let status = match cmd.status() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("hkit run wrap: failed to spawn command: {err}");
            return 1;
        }
    };
    // Flush again so any spans the child appended are captured.
    let _ = trace.flush();
    let code = status.code().unwrap_or(1);
    println!(
        "run_id={run_id} trace_id={} output={} exit={code}",
        trace.trace_id(),
        output.display()
    );
    code as u8
}

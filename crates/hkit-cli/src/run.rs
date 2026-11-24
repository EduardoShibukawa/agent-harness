//! `hkit run start/end`: create a correlated OTel trace per agent run and
//! derive a receipt-gated verdict from the collected OTLP JSONL spans.

use crate::util::{format_utc_iso, now_epoch_secs};
use clap::ValueEnum;
use hkit_core::metrics::{resource_profile, RunMetrics};
use hkit_core::otel::{attr, attr_i64, read_otlp_jsonl, RootSpanAttrs};
use hkit_core::{compute_canonical_receipt_hash, correlate_spans, EvidenceReceipt};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum RunAgent {
    Opencode,
    Pi,
    Dsh,
    Centai,
    Ornith,
    Qwen,
}

impl RunAgent {
    fn as_str(self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::Pi => "pi",
            Self::Dsh => "dsh",
            Self::Centai => "centai",
            Self::Ornith => "ornith",
            Self::Qwen => "qwen",
        }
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

/// `hkit run start` - create `.storage/harness/runs/<run_id>/` with `meta.json`,
/// start the root span and print the propagation environment
/// (`TRACEPARENT`/`TRACESTATE`). When `output` is omitted the run directory
/// defaults to `.storage/harness/runs/<generated run_id>`.
/// Arguments for `hkit run start`/`worker-env`: one struct instead of an
/// eight-parameter signature.
pub(crate) struct RunStartArgs<'a> {
    spec: Option<&'a str>,
    agent: RunAgent,
    worktree: &'a str,
    model: &'a str,
    budget_cents: i64,
    output: Option<&'a Path>,
    dispatch_id: &'a str,
    print_run_id: bool,
}

fn run_start_impl(args: RunStartArgs<'_>) -> u8 {
    let RunStartArgs {
        spec,
        agent,
        worktree,
        model,
        budget_cents,
        output,
        dispatch_id,
        print_run_id,
    } = args;
    // WS5: gate the single local GPU slot BEFORE starting any trace or writing
    // any artifact, so a violation fails closed with zero cost/side effects.
    // Cloud workers (centai/deepseek) bypass the local-slot gate.
    let gate_reason = if crate::ptop::is_local_worker(agent) {
        let (ok, reason) = crate::ptop::check_single_slot_with(None);
        if !ok {
            eprintln!("hkit run start: single-slot gate FAILED: {reason}");
            return 3;
        }
        Some(reason)
    } else {
        None
    };
    let (run_id, output) = match output {
        Some(path) => (
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("run")
                .to_string(),
            path.to_path_buf(),
        ),
        None => {
            let run_id = generate_run_id();
            (run_id.clone(), default_runs_root().join(run_id))
        }
    };
    let agent_str = agent.as_str();
    let attrs = RootSpanAttrs {
        run_id: &run_id,
        worktree,
        agent: agent_str,
        dispatch_id,
        gen_ai_system: gen_ai_system(agent_str),
        model,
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
                eprintln!("hkit run start: failed to start trace: {err}");
                return 1;
            }
        };
    let mut meta = json!({
        "run_id": run_id,
        "trace_id": trace.trace_id(),
        "spec": spec.unwrap_or_default(),
        "agent": agent_str,
        "worktree": worktree,
        "model": model,
        "budget_cents": budget_cents,
        "started_at": format_utc_iso(now_epoch_secs()),
        "traceparent": trace.traceparent(),
        "tracestate": trace.tracestate(),
    });
    if let Err(err) = fs::create_dir_all(&output) {
        eprintln!("hkit run start: cannot create {}: {err}", output.display());
        return 1;
    }
    if let Some(reason) = gate_reason {
        meta["single_slot_gate"] = json!({"status": "PASS", "reason": reason});
    }
    // WS5: capture ptop in the background while the run executes. A missing
    // ollama process (cloud worker / idle host) is a no-op, not a failure.
    let capture_path = output.join("resource_profile_raw.json");
    match crate::ptop::launch_capture(&capture_path) {
        Ok(pid) => {
            meta["ptop_capture_pid"] = json!(pid);
            meta["ptop_capture_duration"] = json!(crate::ptop::capture_duration());
        }
        Err(err) => {
            meta["ptop_capture_error"] = json!(err);
        }
    }
    if let Err(err) = fs::write(
        output.join("meta.json"),
        serde_json::to_string_pretty(&meta).unwrap_or_default(),
    ) {
        eprintln!("hkit run start: cannot write meta.json: {err}");
        return 1;
    }
    // Flush the root span so `trace.otlp.json` exists even if the run is killed.
    if let Err(err) = trace.flush() {
        eprintln!("hkit run start: flush failed: {err}");
        return 1;
    }
    // A wrapper launched from `hkit run start` must be parented by the root
    // span. Publish the full W3C headers so the child adapter extracts them.
    env::set_var("TRACEPARENT", trace.traceparent());
    env::set_var("TRACESTATE", trace.tracestate());
    env::set_var("ORCA_RUN_ID", &run_id);
    env::set_var("ORCA_WORKSPACE_ID", worktree);
    env::set_var("ORCA_AGENT", agent_str);
    if agent == RunAgent::Dsh {
        env::set_var("ORCA_RUN_ID", &run_id);
        env::set_var("ORCA_WORKSPACE_ID", worktree);
        env::set_var("DSH_MODEL", model);
        env::set_var(
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            env::var("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")
                .unwrap_or_else(|_| "http://localhost:4318/v1/traces".to_owned()),
        );
        if let Err(err) = launch_dsh_with_otel(worktree, &output) {
            eprintln!("hkit run start: {err}");
            return 1;
        }
    }
    let traceparent = trace.traceparent().to_string();
    let tracestate = trace.tracestate().to_string();
    let trace_id = trace.trace_id().to_string();
    println!("export TRACEPARENT={}", traceparent);
    println!("export TRACESTATE={}", tracestate);
    if print_run_id {
        println!(
            "run_id={run_id} trace_id={trace_id} output={}",
            output.display()
        );
    }
    0
}

/// `hkit run start` - create a correlated OTel trace per agent run.
pub(crate) fn run_start(
    spec: Option<&str>,
    agent: RunAgent,
    worktree: &str,
    model: &str,
    budget_cents: i64,
    output: Option<&Path>,
    dispatch_id: &str,
) -> u8 {
    run_start_impl(RunStartArgs {
        spec,
        agent,
        worktree,
        model,
        budget_cents,
        output,
        dispatch_id,
        print_run_id: true,
    })
}

/// `hkit run worker-env` - print W3C trace propagation exports for worker specs.
pub(crate) fn run_worker_env(
    spec: Option<&str>,
    agent: RunAgent,
    worktree: &str,
    model: &str,
    budget_cents: i64,
    output: Option<&Path>,
    dispatch_id: &str,
) -> u8 {
    run_start_impl(RunStartArgs {
        spec,
        agent,
        worktree,
        model,
        budget_cents,
        output,
        dispatch_id,
        print_run_id: false,
    })
}

/// Generated run id when `--output` is omitted: monotonic per process.
fn generate_run_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("run_{secs}_{:x}", std::process::id())
}

/// Default run directory root (relative to the invoking worktree).
fn default_runs_root() -> PathBuf {
    PathBuf::from(".storage/harness/runs")
}

/// Resolve the dsh wrapper: `$DSH_WRAPPER_PATH`, then `<worktree>/adapters/dsh_wrapper.py`,
/// then the repo-root copy resolved at compile time.
fn dsh_wrapper_path(worktree: &str) -> PathBuf {
    if let Ok(path) = env::var("DSH_WRAPPER_PATH") {
        return PathBuf::from(path);
    }
    let in_worktree = PathBuf::from(worktree).join("adapters/dsh_wrapper.py");
    if in_worktree.is_file() {
        return in_worktree;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../adapters/dsh_wrapper.py")
}

/// Launch the dsh adapter wrapper with the run's trace context (WS3c).
///
/// The wrapper is `adapters/dsh_wrapper.py` — looked up first relative to the
/// worktree argument, then relative to the repo root resolved at compile time
/// (override with `DSH_WRAPPER_PATH`). It opens an `agent.task` span parented
/// by the hkit root span, propagates `TRACEPARENT`/`TRACESTATE` to `dsh-tui`
/// and appends its span to the same `trace.otlp.json`.
fn launch_dsh_with_otel(worktree: &str, output: &Path) -> Result<(), String> {
    let wrapper = dsh_wrapper_path(worktree);
    if !wrapper.is_file() {
        return Err(format!(
            "dsh adapter wrapper not found at {} (set DSH_WRAPPER_PATH)",
            wrapper.display()
        ));
    }

    let status = Command::new(env::var("DSH_PYTHON").unwrap_or_else(|_| "python3".to_owned()))
        .arg(&wrapper)
        .arg("--repo")
        .arg(worktree)
        .arg("--trace-file")
        .arg(output.join("trace.otlp.json"))
        .status()
        .map_err(|e| format!("spawn dsh adapter: {e}"))?;
    if !status.success() {
        return Err(format!("dsh adapter exited with {status}"));
    }
    Ok(())
}

/// `hkit run end` - read the run's OTLP JSONL, correlate and aggregate spans,
/// verify the `hkit verify` receipt from `--receipt-repo` (fail-closed) and
/// write `verdict.json`, `resource_profile.json` and `summary.md`.
pub(crate) fn run_end<W, P>(
    run_id: &str,
    runs_root: &Path,
    receipt_repo: Option<&str>,
    single_slot_max_gb: f64,
    no_resource_profile: bool,
    ptop_seconds: u64,
    worker_run: W,
) -> u8
where
    W: AsRef<[P]>,
    P: AsRef<Path>,
{
    let dir = runs_root.join(run_id);
    let trace_path = dir.join("trace.otlp.json");
    let meta: Value = fs::read_to_string(dir.join("meta.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({"run_id": run_id}));
    // WS5: promote the background capture (if it finished) to the run's
    // resource profile and append a correlated OTel span before aggregation.
    // `--no-resource-profile` / `--ptop-seconds 0` skip capture entirely (G2).
    let capture_path = dir.join("resource_profile_raw.json");
    let raw_capture = if no_resource_profile || ptop_seconds == 0 {
        None
    } else {
        crate::ptop::collect_capture(&dir).or_else(|| {
            // The wrapper runs in the background; `run end` must wait for it so a
            // short run still produces a complete profile rather than an empty file.
            // Only wait when a capture was actually launched for this run.
            if let Some(pid) = meta.get("ptop_capture_pid").and_then(Value::as_u64) {
                let duration = meta.get("ptop_capture_duration").and_then(Value::as_str);
                crate::ptop::wait_for_capture(&capture_path, Some(pid as u32), duration);
            }
            let raw = fs::read_to_string(&capture_path).ok()?;
            let value: Value = serde_json::from_str(&raw).ok()?;
            value.get("memory.rss_gb").and_then(Value::as_f64)?;
            Some(value)
        })
    };
    if let Some(profile) = &raw_capture {
        let _ = fs::write(
            dir.join("resource_profile.json"),
            serde_json::to_string_pretty(profile).unwrap_or_default(),
        );
        let traceparent = meta
            .get("traceparent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !traceparent.is_empty() {
            if let Err(err) = crate::ptop::append_resource_span(&dir, traceparent, profile) {
                eprintln!("hkit run end: cannot emit resource.profile span: {err}");
            }
        }
    }
    // Merge worker spans (dedupe by span id) before aggregating.
    let worker_paths: Vec<PathBuf> = worker_run
        .as_ref()
        .iter()
        .map(|p| p.as_ref().to_path_buf())
        .collect();
    for wp in &worker_paths {
        if !wp.exists() {
            eprintln!(
                "hkit run end: worker-run path does not exist: {}",
                wp.display()
            );
            return 2;
        }
        let wtrace = wp.join("trace.otlp.json");
        if !wtrace.is_file() {
            eprintln!(
                "hkit run end: no trace.otlp.json in worker-run path: {}",
                wp.display()
            );
            return 2;
        }
    }
    // Collect existing span ids in the orchestrator trace.
    let mut seen: std::collections::HashSet<String> = read_otlp_jsonl(&trace_path)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|sp| sp.get("spanId").and_then(Value::as_str).map(str::to_string))
        .collect();
    for wp in &worker_paths {
        let wtrace = wp.join("trace.otlp.json");
        let wspans = match read_otlp_jsonl(&wtrace) {
            Ok(v) => v,
            Err(err) => {
                eprintln!("hkit run end: {err}");
                return 2;
            }
        };
        let mut file = match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&trace_path)
        {
            Ok(f) => f,
            Err(err) => {
                eprintln!("hkit run end: cannot open trace: {err}");
                return 1;
            }
        };
        for span in wspans {
            let sid = span
                .get("spanId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !sid.is_empty() && seen.contains(&sid) {
                continue;
            }
            if !sid.is_empty() {
                seen.insert(sid);
            }
            let payload = json!({
                "resourceSpans": [{
                    "resource": {"attributes": [], "droppedAttributesCount": 0},
                    "scopeSpans": [{
                        "scope": {"name": "", "version": "", "attributes": [], "droppedAttributesCount": 0},
                        "spans": [span],
                        "schemaUrl": ""
                    }],
                    "schemaUrl": ""
                }]
            });
            if let Err(err) = writeln!(
                file,
                "{}",
                serde_json::to_string(&payload).unwrap_or_default()
            ) {
                eprintln!("hkit run end: cannot append worker span: {err}");
                return 1;
            }
        }
    }
    let spans = match read_otlp_jsonl(&trace_path) {
        Ok(spans) => spans,
        Err(err) => {
            eprintln!("hkit run end: {err}");
            return 2;
        }
    };
    let receipt = load_receipt(receipt_repo);
    if let Err(err) = &receipt {
        eprintln!("hkit run end: {err}");
    }
    let receipt = receipt.ok();
    let verdict = build_verdict(run_id, &meta, &spans, receipt.as_ref(), single_slot_max_gb);
    if let Err(err) = fs::write(
        dir.join("verdict.json"),
        serde_json::to_string_pretty(&verdict).unwrap_or_default(),
    ) {
        eprintln!("hkit run end: cannot write verdict.json: {err}");
        return 1;
    }
    let profile = verdict.get("resource_profile").unwrap_or(&Value::Null);
    if !profile.is_null() {
        let _ = fs::write(
            dir.join("resource_profile.json"),
            serde_json::to_string_pretty(profile).unwrap_or_default(),
        );
    }
    if let Err(err) = fs::write(dir.join("summary.md"), render_summary(&verdict, &meta)) {
        eprintln!("hkit run end: cannot write summary.md: {err}");
        return 1;
    }
    println!(
        "{}",
        serde_json::to_string(&verdict).unwrap_or_else(|_| "{}".to_string())
    );
    if verdict["status"] == "PASS" {
        0
    } else {
        1
    }
}

/// Load and hash-verify the latest evidence receipt from the worktree.
/// Missing, malformed or tampered receipts are errors (fail-closed).
fn load_receipt(repo: Option<&str>) -> Result<EvidenceReceipt, String> {
    let Some(repo) = repo else {
        return Err("receipt gate: no --receipt-repo given; refusing to PASS".to_string());
    };
    let path = Path::new(repo).join(".storage/receipts/latest.json");
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("receipt gate: {} unreadable: {e}", path.display()))?;
    let receipt: EvidenceReceipt = serde_json::from_str(&raw)
        .map_err(|e| format!("receipt gate: {} malformed: {e}", path.display()))?;
    let expected = compute_canonical_receipt_hash(&receipt);
    if receipt.receipt_hash != expected {
        return Err(format!(
            "receipt gate: hash mismatch: stored '{}' != computed '{expected}'",
            receipt.receipt_hash
        ));
    }
    Ok(receipt)
}

/// Aggregate a run's spans into the verdict document. Pure so it stays testable.
/// `status` is PASS only when spans exist, the `hkit.verify` span did not fail
/// and a valid receipt with `verdict == PASS` is attached.
pub(crate) fn build_verdict(
    run_id: &str,
    meta: &Value,
    spans: &[Value],
    receipt: Option<&EvidenceReceipt>,
    single_slot_max_gb: f64,
) -> Value {
    let correlation = correlate_spans(spans);
    let verify_cost = spans
        .iter()
        .find(|span| span.get("name").and_then(Value::as_str) == Some("hkit.verify"))
        .map(|span| attr_i64(span, "hkit.cost_cents"))
        .unwrap_or(0);
    let llm_cost: i64 = spans
        .iter()
        .filter(|span| span.get("name").and_then(Value::as_str) == Some("llm.call"))
        .map(llm_span_cost_cents)
        .sum();
    let cost_cents = if verify_cost != 0 {
        verify_cost
    } else {
        llm_cost
    };
    let (llm_calls, tokens_input, tokens_output) = aggregate_llm_spans(spans);
    let metrics = RunMetrics::from_spans(spans, cost_cents);
    let mut metrics_json = metrics.to_json();
    if let Some(obj) = metrics_json.as_object_mut() {
        obj.insert("llm_calls".to_string(), json!(llm_calls));
        obj.insert("tokens_input".to_string(), json!(tokens_input));
        obj.insert("tokens_output".to_string(), json!(tokens_output));
        obj.insert("cost_cents".to_string(), json!(cost_cents));
        obj.insert("cost_per_task".to_string(), json!(cost_cents));
    }
    let mut verify = json!({
        "verdict": "", "tests_run": 0, "tests_passed": 0, "tests_failed": 0, "receipt_hash": "",
    });
    for span in spans {
        if span.get("name").and_then(Value::as_str) == Some("hkit.verify") {
            verify = json!({
                "verdict": attr(span, "hkit.verdict").unwrap_or_default(),
                "tests_run": attr_i64(span, "hkit.tests_run"),
                "tests_passed": attr_i64(span, "hkit.tests_passed"),
                "tests_failed": attr_i64(span, "hkit.tests_failed"),
                "receipt_hash": attr(span, "hkit.receipt_hash").unwrap_or_default(),
            });
            break;
        }
    }
    let receipt_json = match receipt {
        Some(r) => json!({
            "present": true,
            "verdict": r.verdict,
            "tests_run": r.tests_run,
            "tests_passed": r.tests_passed,
            "tests_failed": r.tests_failed,
            "receipt_id": r.receipt_id,
            "receipt_hash": r.receipt_hash,
            "git_sha": r.git_sha,
            "timestamp_utc": r.timestamp_utc,
        }),
        None => json!({
            "present": false,
            "verdict": "MISSING",
            "error": "no valid hkit receipt (run `hkit verify --diff`)",
        }),
    };
    let receipt_ok = receipt.is_some_and(|r| r.verdict == "PASS");
    let verify_ok = verify["verdict"]
        .as_str()
        .is_none_or(|v| v.is_empty() || v == "PASS");
    let status = if spans.is_empty() || !verify_ok || !receipt_ok {
        "FAIL"
    } else {
        "PASS"
    };
    let profile_json = resource_profile(spans)
        .map(|profile| {
            let mut json = profile.to_json();
            json["single_slot_valid"] =
                json!(profile.samples > 0 && profile.memory_rss_gb < single_slot_max_gb);
            json
        })
        .unwrap_or(Value::Null);
    // Prefer the run's declared model; when absent, recover it from the first
    // `llm.call` span's GenAI attribute (adapters emit this even when meta.json
    // predates the --model flag). Empty / "unknown" values are not real models.
    let model = meta
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "unknown")
        .map(str::to_string)
        .or_else(|| {
            spans
                .iter()
                .find(|span| span.get("name").and_then(Value::as_str) == Some("llm.call"))
                .and_then(|span| attr(span, "gen_ai.request.model"))
                .map(str::trim)
                .filter(|m| !m.is_empty() && *m != "unknown")
                .map(str::to_string)
        });
    let correlation_json = json!({
        "run_id": correlation.run_id,
        "trace_id": correlation.trace_id,
        "root_span_id": correlation.root_span_id,
        "span_count": correlation.span_count,
        "span_kinds": correlation
            .span_kinds
            .iter()
            .map(|(name, count)| json!({"name": name, "count": count}))
            .collect::<Vec<_>>(),
        "orphan_spans": correlation.orphan_spans,
        "cycle_spans": correlation.cycle_spans,
        "time_gap_ms": correlation.time_gap_ms,
        "trace_ids": correlation.trace_ids,
    });
    json!({
        "run_id": run_id,
        "status": status,
        "trace_id": meta.get("trace_id").cloned().unwrap_or(Value::Null),
        "agent": meta.get("agent").cloned().unwrap_or(Value::Null),
        "worktree": meta.get("worktree").cloned().unwrap_or(Value::Null),
        "model": model.map(Value::String).unwrap_or(Value::Null),
        "budget_cents": meta.get("budget_cents").cloned().unwrap_or(Value::Null),
        "started_at": meta.get("started_at").cloned().unwrap_or(Value::Null),
        "duration_ms": correlation.duration_ms,
        "spans_total": spans.len(),
        "metrics": metrics_json,
        "verify": verify,
        "receipt": receipt_json,
        "resource_profile": profile_json,
        "correlation": correlation_json,
    })
}

pub(crate) use crate::run_llm::{aggregate_llm_spans, llm_span_cost_cents};

/// Render the human-readable `summary.md` from the verdict document.
fn render_summary(verdict: &Value, meta: &Value) -> String {
    let run_id = verdict["run_id"].as_str().unwrap_or("?");
    let mut out = format!("# Harness Run {run_id}\n\n");
    out.push_str(&format!(
        "- **Status:** {}\n",
        verdict["status"].as_str().unwrap_or("?")
    ));
    out.push_str(&format!(
        "- **Trace:** {}\n",
        verdict["trace_id"].as_str().unwrap_or("-")
    ));
    out.push_str(&format!("- **Duration:** {} ms\n", verdict["duration_ms"]));
    out.push_str(&format!(
        "- **Spec:** {}\n",
        meta["spec"].as_str().unwrap_or("-")
    ));
    out.push_str(&format!(
        "- **Agent/Worktree/Model:** {} / {} / {}\n",
        verdict["agent"].as_str().unwrap_or("-"),
        verdict["worktree"].as_str().unwrap_or("-"),
        verdict["model"].as_str().unwrap_or("-")
    ));
    out.push_str(&format!(
        "- **Budget:** {} cents\n\n",
        verdict["budget_cents"]
    ));
    out.push_str("## Metrics\n\n| metric | value |\n|---|---|\n");
    if let Some(metrics) = verdict["metrics"].as_object() {
        for (key, value) in metrics {
            out.push_str(&format!("| {key} | {value} |\n"));
        }
    }
    let correlation = &verdict["correlation"];
    out.push_str(&format!(
        "\n## Correlation\n\n- spans: {}\n- orphan spans: {}\n- cycle spans: {}\n- max time gap: {} ms\n",
        correlation["span_count"],
        correlation["orphan_spans"],
        correlation["cycle_spans"],
        correlation["time_gap_ms"]
    ));
    let receipt = &verdict["receipt"];
    out.push_str(&format!(
        "\n## Verify Receipt\n\n- verdict: {}\n- tests: {}/{} passed\n- hash: {}\n",
        receipt["verdict"],
        receipt["tests_passed"],
        receipt["tests_run"],
        receipt["receipt_hash"].as_str().unwrap_or("-")
    ));
    let profile = &verdict["resource_profile"];
    if profile.is_null() {
        out.push_str("\n## Resource Profile\n\n- no ptop samples collected\n");
    } else {
        out.push_str(&format!(
            "\n## Resource Profile\n\n- cpu: {}%\n- rss: {} GB\n- gpu: {} GB\n- single-slot valid: {}\n",
            profile["cpu_utilization_percent"],
            profile["memory_rss_gb"],
            profile["gpu_vram_gb"],
            profile["single_slot_valid"]
        ));
    }
    out
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;

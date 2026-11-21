#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clap::{Parser, Subcommand, ValueEnum};
use hkit_core::{
    evaluate_curation_hotspot, evaluate_escalation_policy, evaluate_etl_layer,
    evaluate_pre_tool_use, evaluate_slop_ratchet, evaluate_stop_gate, evaluate_ui_api_surface,
    extract_public_symbols, format_verify_output, select_model_route, update_circuit_breaker,
    Decision, DiscoveredModel, EtlLayerMetrics, EvidenceReceipt, HookDecision, HookState, ModelPool,
    PreToolInput, SlopMetrics, MAX_FAIL_OUTPUT_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::env;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

const CLAUDE_SETTINGS_TEMPLATE: &str = include_str!("../../../adapters/claude_settings.json");
const OPENCODE_PLUGIN_TEMPLATE: &str = include_str!("../../../adapters/opencode_plugin.ts");
const PI_EXTENSION_TEMPLATE: &str = include_str!("../../../adapters/pi_extension.ts");
const ROUTE_CACHE_TTL_SECS: u64 = 300;

#[derive(Parser)]
#[command(name = "hkit", version, about = "Thin imperative shell for agent-harness")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Hook {
        #[command(subcommand)]
        phase: HookPhase,
    },
    Verify {
        #[arg(long)]
        diff: bool,
        #[arg(long)]
        ratchet: bool,
        #[arg(long)]
        update_ratchet: bool,
        #[arg(long, value_enum, default_value_t = LayerArg::All)]
        layer: LayerArg,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Intel {
        #[arg(long)]
        diff: bool,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    Route {
        #[arg(long, value_enum)]
        pool: PoolArg,
        #[arg(long = "failed-slug")]
        failed_slugs: Vec<String>,
        #[arg(long)]
        discovered_json: Option<String>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Attach {
        repo_path: PathBuf,
    },
    Detach {
        repo_path: PathBuf,
    },
    Curate {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        escalate_check: bool,
    },
}

#[derive(Subcommand)]
enum HookPhase {
    Pre {
        #[arg(long)]
        cmd: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Post {
        #[arg(long)]
        failure_sig: Option<String>,
        #[arg(long)]
        ok: bool,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Stop {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value_t = 3600)]
        max_age_secs: u64,
    },
}

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
enum PoolArg {
    #[value(alias = "frontier-reasoner")]
    FrontierReasoner,
    #[value(alias = "arch-reviewer")]
    ArchReviewer,
    #[value(alias = "bulk-coder")]
    BulkCoder,
    #[value(alias = "fast-scout")]
    FastScout,
}

impl From<PoolArg> for ModelPool {
    fn from(value: PoolArg) -> Self {
        match value {
            PoolArg::FrontierReasoner => Self::FrontierReasoner,
            PoolArg::ArchReviewer => Self::ArchReviewer,
            PoolArg::BulkCoder => Self::BulkCoder,
            PoolArg::FastScout => Self::FastScout,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum LayerArg {
    All,
    Etl,
    Api,
    Ui,
}

impl LayerArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Etl => "etl",
            Self::Api => "api",
            Self::Ui => "ui",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct RouteCache {
    epoch_secs: u64,
    models: Vec<DiscoveredModel>,
}

#[derive(Serialize, Deserialize)]
struct AttachManifest {
    existed_storage_before: bool,
    installed_files: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Hook { phase } => run_hook(phase),
        Commands::Verify {
            diff,
            ratchet,
            update_ratchet,
            layer,
            repo,
        } => run_verify(diff, ratchet, update_ratchet, layer, &repo),
        Commands::Intel { diff, repo, file } => run_intel(diff, &repo, file.as_deref()),
        Commands::Route {
            pool,
            failed_slugs,
            discovered_json,
            repo,
        } => run_route(pool.into(), &failed_slugs, discovered_json.as_deref(), &repo),
        Commands::Attach { repo_path } => run_attach(&repo_path),
        Commands::Detach { repo_path } => run_detach(&repo_path),
        Commands::Curate { repo, escalate_check } => run_curate(&repo, escalate_check),
    };
    ExitCode::from(code)
}

fn run_hook(phase: HookPhase) -> u8 {
    let decision = match phase {
        HookPhase::Pre {
            cmd,
            tool,
            path,
            repo,
        } => {
            let _ = repo;
            match parse_pre_tool_input(cmd, tool, path) {
                Ok(input) => evaluate_pre_tool_use(&input),
                Err(err) => deny_decision("HG-HOOK-BAD-INPUT", err, "Provide valid JSON or --cmd/--tool flags."),
            }
        }
        HookPhase::Post {
            failure_sig,
            ok,
            repo,
        } => run_hook_post(&repo, failure_sig, ok),
        HookPhase::Stop { repo, max_age_secs } => run_hook_stop(&repo, max_age_secs),
    };

    if let Ok(json) = serde_json::to_string(&decision) {
        println!("{json}");
    }
    if decision.decision == Decision::Deny {
        let hint = decision.remediation.as_deref().unwrap_or("resolve gate failure");
        eprintln!("[hkit {}] {} | Hint: {}", decision.rule_id, decision.reason, hint);
        return 2;
    }
    0
}

fn deny_decision(rule_id: &str, reason: String, remediation: &str) -> HookDecision {
    HookDecision {
        decision: Decision::Deny,
        exit_code: 2,
        rule_id: rule_id.to_string(),
        reason,
        remediation: Some(remediation.to_string()),
    }
}

fn read_stdin_if_piped() -> Result<Option<String>, String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut buf = String::new();
    stdin
        .read_to_string(&mut buf)
        .map_err(|e| format!("failed to read stdin: {e}"))?;
    if buf.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(buf))
    }
}

fn parse_pre_tool_input(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
) -> Result<PreToolInput, String> {
    if cmd.is_some() || tool.is_some() || path.is_some() {
        return Ok(PreToolInput {
            tool_name: tool.unwrap_or_else(|| "Bash".to_string()),
            command: cmd,
            target_path: path,
            protected_paths: Vec::new(),
        });
    }

    let raw = read_stdin_if_piped()?
        .ok_or_else(|| "empty stdin payload in PreToolUse hook".to_string())?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("malformed PreToolUse JSON: {e}"))?;

    if let Ok(direct) = serde_json::from_value::<PreToolInput>(val.clone()) {
        if direct.command.is_some() || direct.target_path.is_some() {
            return Ok(direct);
        }
    }

    let tool_name = val
        .get("tool_name")
        .or_else(|| val.get("tool"))
        .and_then(Value::as_str)
        .unwrap_or("Bash")
        .to_string();
    let nested = val.get("tool_input").or_else(|| val.get("input")).unwrap_or(&val);
    let command = nested
        .get("command")
        .or_else(|| nested.get("cmd"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let target_path = nested
        .get("target_path")
        .or_else(|| nested.get("file_path"))
        .or_else(|| nested.get("path"))
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(PreToolInput {
        tool_name,
        command,
        target_path,
        protected_paths: Vec::new(),
    })
}

fn run_hook_post(repo: &Path, failure_sig: Option<String>, ok: bool) -> HookDecision {
    let state_path = repo.join(".storage/hook_state.json");
    let mut state = if state_path.exists() {
        match fs::read_to_string(&state_path)
            .ok()
            .and_then(|s| serde_json::from_str::<HookState>(&s).ok())
        {
            Some(st) => st,
            None => {
                return deny_decision(
                    "HG-HOOK-CORRUPT-STATE",
                    format!("corrupt hook state file '{}'", state_path.display()),
                    "Remove or repair .storage/hook_state.json before continuing.",
                );
            }
        }
    } else {
        HookState::default()
    };

    let resolved_sig = if ok {
        None
    } else if let Some(sig) = failure_sig {
        Some(sig)
    } else if let Ok(Some(raw)) = read_stdin_if_piped() {
        extract_post_failure_sig(&raw)
    } else {
        None
    };

    let decision = update_circuit_breaker(&mut state, resolved_sig.as_deref());
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(&state) {
        let _ = fs::write(&state_path, serialized);
    }
    decision
}

fn extract_post_failure_sig(raw: &str) -> Option<String> {
    let val: Value = serde_json::from_str(raw).ok()?;
    if let Some(sig) = val.get("failure_signature").and_then(Value::as_str) {
        if !sig.trim().is_empty() {
            return Some(sig.to_string());
        }
    }
    if let Some(err) = val.get("error").and_then(Value::as_str) {
        if !err.trim().is_empty() {
            return Some(err.to_string());
        }
    }
    let is_err = val.get("is_error").and_then(Value::as_bool).unwrap_or(false)
        || val
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|c| c != 0);
    if is_err {
        return val
            .get("content")
            .or_else(|| val.get("tool_response"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("tool execution error".to_string()));
    }
    None
}

fn run_hook_stop(repo: &Path, max_age_secs: u64) -> HookDecision {
    let tree_hash = compute_working_tree_hash(repo);
    let receipt_path = repo.join(".storage/receipts/latest.json");
    let receipt: Option<EvidenceReceipt> = if receipt_path.exists() {
        fs::read_to_string(&receipt_path)
            .ok()
            .and_then(|s| serde_json::from_str::<EvidenceReceipt>(&s).ok())
    } else {
        None
    };
    evaluate_stop_gate(receipt.as_ref(), &tree_hash, max_age_secs, now_epoch_secs())
}

fn run_verify(
    diff_only: bool,
    ratchet: bool,
    update_ratchet: bool,
    layer: LayerArg,
    repo: &Path,
) -> u8 {
    let mut stacks = detect_repo_stacks(repo);
    if stacks.is_empty() {
        eprintln!("FAIL [no-stack] no Cargo.toml or data-ml/pyproject.toml found in {}", repo.display());
        return 1;
    }

    if diff_only {
        let changed = collect_changed_paths(repo);
        let touches_rust = changed
            .iter()
            .any(|p| p.ends_with(".rs") || p.ends_with("Cargo.toml") || p.ends_with("Cargo.lock"));
        let touches_py = changed.iter().any(|p| p.starts_with("data-ml/") || p.ends_with(".py"));
        let touches_shared = changed
            .iter()
            .any(|p| p.starts_with("schemas/") || p.starts_with("adapters/"));

        if !changed.is_empty() && !touches_shared && (touches_rust || touches_py) {
            let mut filtered = Vec::new();
            if touches_rust && stacks.iter().any(|s| s == "rust") {
                filtered.push("rust".to_string());
            }
            if touches_py && stacks.iter().any(|s| s == "python") {
                filtered.push("python".to_string());
            }
            if !filtered.is_empty() {
                stacks = filtered;
            }
        }
    }

    let mut all_ok = true;
    let mut total_passed: u64 = 0;
    let mut total_failed: u64 = 0;
    let mut logs = String::new();
    let mut cmds_ran = Vec::new();

    for stack in &stacks {
        match stack.as_str() {
            "rust" => {
                cmds_ran.push("cargo clippy --all-targets -- -D warnings && cargo test");
                let (clippy_ok, clippy_out) =
                    run_cmd_in(repo, "cargo", &["clippy", "--all-targets", "--", "-D", "warnings"]);
                logs.push_str(&clippy_out);
                if !clippy_ok {
                    all_ok = false;
                }
                let (test_ok, test_out) = run_cmd_in(repo, "cargo", &["test"]);
                logs.push_str(&test_out);
                let (p, f) = parse_rust_test_counts(&test_out);
                total_passed += p;
                total_failed += f;
                if !test_ok {
                    all_ok = false;
                }
            }
            "python" => {
                let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
                    repo.join("data-ml")
                } else {
                    repo.to_path_buf()
                };
                cmds_ran.push("uv run ruff check . && uv run pytest -q");
                let (ruff_ok, ruff_out) = run_cmd_in(&py_dir, "uv", &["run", "ruff", "check", "."]);
                logs.push_str(&ruff_out);
                if !ruff_ok {
                    all_ok = false;
                }
                let (pytest_ok, pytest_out) = run_cmd_in(&py_dir, "uv", &["run", "pytest", "-q"]);
                logs.push_str(&pytest_out);
                let (p, f) = parse_pytest_counts(&pytest_out);
                total_passed += p;
                total_failed += f;
                if !pytest_ok {
                    all_ok = false;
                }
            }
            _ => {}
        }
    }

    let (ratchet_ok, ratchet_log) = check_slop_ratchet(repo, ratchet || update_ratchet, update_ratchet);
    if !ratchet_log.is_empty() {
        logs.push_str(&ratchet_log);
    }
    if !ratchet_ok {
        all_ok = false;
    }
    let ratchet_status = if ratchet_ok { "PASS" } else { "FAIL" };

    let (layers_ok, layer_log) = check_layers(repo, layer);
    if !layer_log.is_empty() {
        logs.push_str(&layer_log);
    }
    if !layers_ok {
        all_ok = false;
    }

    let tests_run = total_passed + total_failed;
    let passed = all_ok && tests_run > 0 && total_failed == 0;
    let verdict = if passed { "PASS" } else { "FAIL" };

    let git_sha = git_head_sha(repo);
    let tree_hash = compute_working_tree_hash(repo);
    let epoch_secs = now_epoch_secs();
    let timestamp_utc = format_utc_iso(epoch_secs);
    let receipt_id = format!("rcpt-{epoch_secs}-{}", &git_sha[..git_sha.len().min(7)]);
    let command = if diff_only {
        format!("hkit verify --diff --layer {} ({})", layer.as_str(), cmds_ran.join("; "))
    } else {
        format!("hkit verify --layer {} ({})", layer.as_str(), cmds_ran.join("; "))
    };
    let summary = format!(
        "verdict={verdict}, stacks={}, layer={}, ratchet={ratchet_status}, tests_run={tests_run}, passed={total_passed}, failed={total_failed}",
        stacks.join("+"),
        layer.as_str()
    );

    let canonical = format!(
        "{receipt_id}|{git_sha}|{tree_hash}|{verdict}|{tests_run}|{total_passed}|{total_failed}|{ratchet_status}|{epoch_secs}|{summary}"
    );
    let receipt_hash = format!("blake3:{}", blake3::hash(canonical.as_bytes()).to_hex());

    let receipt = EvidenceReceipt {
        receipt_id,
        git_sha,
        working_tree_hash: tree_hash,
        receipt_hash: receipt_hash.clone(),
        verdict: verdict.to_string(),
        tests_run,
        tests_passed: total_passed,
        tests_failed: total_failed,
        stacks_checked: stacks,
        layers_checked: vec![layer.as_str().to_string()],
        ratchet_status: ratchet_status.to_string(),
        timestamp_utc,
        epoch_secs,
        command,
        summary,
    };

    let receipts_dir = repo.join(".storage/receipts");
    if let Err(e) = fs::create_dir_all(&receipts_dir) {
        eprintln!("failed to create receipts dir: {e}");
        return 1;
    }
    let receipt_path = receipts_dir.join("latest.json");
    match serde_json::to_string_pretty(&receipt) {
        Ok(json) => {
            if let Err(e) = fs::write(&receipt_path, json) {
                eprintln!("failed to write receipt: {e}");
                return 1;
            }
        }
        Err(e) => {
            eprintln!("failed to serialize receipt: {e}");
            return 1;
        }
    }

    println!("{}", format_verify_output(passed, &logs, &receipt_hash));
    if passed {
        0
    } else {
        1
    }
}

fn check_slop_ratchet(repo: &Path, enforce: bool, update_baseline: bool) -> (bool, String) {
    let metrics = collect_slop_metrics(repo);
    let baseline_path = repo.join(".storage/slop-baseline.json");
    let baseline = if baseline_path.exists() {
        fs::read_to_string(&baseline_path)
            .ok()
            .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok())
    } else {
        None
    };

    if baseline.is_none() || update_baseline {
        if let Some(parent) = baseline_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&metrics) {
            let _ = fs::write(&baseline_path, json);
        }
    }

    if !enforce {
        return (true, String::new());
    }

    let decision = evaluate_slop_ratchet(&metrics, baseline.as_ref());
    if decision.decision == Decision::Deny {
        (
            false,
            format!(
                "\n[{}] {} (hint: {})\n",
                decision.rule_id,
                decision.reason,
                decision.remediation.unwrap_or_default()
            ),
        )
    } else {
        (true, String::new())
    }
}

fn collect_slop_metrics(repo: &Path) -> SlopMetrics {
    let claude_md_lines = fs::read_to_string(repo.join("CLAUDE.md"))
        .map(|s| s.lines().count() as u32)
        .unwrap_or(0);

    let mut crate_count = 0u32;
    if let Ok(entries) = fs::read_dir(repo.join("crates")) {
        for entry in entries.flatten() {
            if entry.path().join("Cargo.toml").exists() {
                crate_count += 1;
            }
        }
    }

    let mut suppression_count = 0u32;
    let mut max_file_lines = 0u32;
    for path in collect_repo_source_files(repo) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let line_count = src.lines().count() as u32;
        if line_count > max_file_lines {
            max_file_lines = line_count;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        for line in src.lines() {
            let t = line.trim();
            let is_suppressed = match ext {
                "rs" => t.starts_with("#[allow(") || t.starts_with("#![allow("),
                "py" => {
                    (t.contains("# noqa") || t.contains("# type: ignore"))
                        && !t.contains("\"# ")
                        && !t.contains("'# ")
                }
                "ts" | "tsx" | "js" | "jsx" => {
                    t.starts_with("// @ts-expect-error") || t.starts_with("// @ts-ignore")
                }
                _ => false,
            };
            if is_suppressed {
                suppression_count += 1;
            }
        }
    }

    SlopMetrics {
        claude_md_lines,
        suppression_count,
        max_file_lines,
        crate_count,
    }
}

fn check_layers(repo: &Path, layer: LayerArg) -> (bool, String) {
    let mut ok = true;
    let mut logs = String::new();

    if matches!(layer, LayerArg::All | LayerArg::Etl) {
        let silver_p = repo.join(".storage/medallion/silver/records.parquet");
        let quar_p = repo.join(".storage/medallion/silver/quarantine.parquet");
        if silver_p.exists() && quar_p.exists() {
            let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
                repo.join("data-ml")
            } else {
                repo.to_path_buf()
            };
            let script = "import json, duckdb; from hkit_data.medallion import _contains_unredacted_secret; c=duckdb.connect(); s=c.execute(\"SELECT COUNT(*) FROM read_parquet('../.storage/medallion/silver/records.parquet')\").fetchone()[0]; q=c.execute(\"SELECT COUNT(*) FROM read_parquet('../.storage/medallion/silver/quarantine.parquet')\").fetchone()[0]; l1=sum(1 for (r,) in c.execute(\"SELECT content_redacted FROM read_parquet('../.storage/medallion/silver/records.parquet')\").fetchall() if _contains_unredacted_secret(r)); l2=sum(1 for (r,) in c.execute(\"SELECT raw_excerpt_redacted FROM read_parquet('../.storage/medallion/silver/quarantine.parquet')\").fetchall() if _contains_unredacted_secret(r)); print(json.dumps({'s':s,'q':q,'leaks':l1+l2}))";
            let (py_ok, py_out) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", script]);
            if py_ok {
                if let Some(val) = py_out
                    .lines()
                    .rev()
                    .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                {
                    let silver_rows = val.get("s").and_then(Value::as_u64).unwrap_or(0);
                    let quarantine_rows = val.get("q").and_then(Value::as_u64).unwrap_or(0);
                    let unredacted_leaks = val.get("leaks").and_then(Value::as_u64).unwrap_or(0);
                    let metrics = EtlLayerMetrics {
                        bronze_rows: silver_rows.saturating_add(quarantine_rows),
                        silver_rows,
                        quarantine_rows,
                        unredacted_leaks,
                        max_quarantine_bps: 100,
                    };
                    let dec = evaluate_etl_layer(&metrics);
                    if dec.decision == Decision::Deny {
                        ok = false;
                        logs.push_str(&format!("\n[{}] {}\n", dec.rule_id, dec.reason));
                    }
                } else {
                    ok = false;
                    logs.push_str("\n[HG-LAYER-ETL-PARSE] failed to parse ETL metrics JSON\n");
                }
            } else {
                ok = false;
                logs.push_str(&py_out);
            }
        } else if layer == LayerArg::Etl {
            ok = false;
            logs.push_str("\n[HG-LAYER-ETL-MISSING] .storage/medallion/silver/*.parquet not found\n");
        }
    }

    if matches!(layer, LayerArg::All | LayerArg::Api | LayerArg::Ui) {
        for path in collect_repo_source_files(repo) {
            let s_path = path.to_string_lossy();
            let is_surface = s_path.ends_with(".ts")
                || s_path.ends_with(".tsx")
                || s_path.ends_with(".html")
                || s_path.ends_with(".jsx");
            if !is_surface || s_path.contains("test_") || s_path.contains("/tests/") {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                let dec = evaluate_ui_api_surface(&content);
                if dec.decision == Decision::Deny {
                    ok = false;
                    logs.push_str(&format!(
                        "\n[{}] {} in {}\n",
                        dec.rule_id,
                        dec.reason,
                        path.display()
                    ));
                }
            }
        }
    }

    (ok, logs)
}

fn collect_repo_source_files(repo: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![repo.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            let n = name.to_string_lossy();
            if p.is_dir() {
                if !matches!(
                    n.as_ref(),
                    ".git" | "target" | ".storage" | ".venv" | "node_modules" | "__pycache__" | ".claude" | ".opencode" | ".pi"
                ) {
                    stack.push(p);
                }
            } else if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "html")
            ) {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn run_intel(diff_only: bool, repo: &Path, single_file: Option<&Path>) -> u8 {
    let target_paths: Vec<PathBuf> = if let Some(rel) = single_file {
        let joined = if rel.is_absolute() {
            rel.to_path_buf()
        } else {
            repo.join(rel)
        };
        if !joined.exists() {
            eprintln!("file not found: {}", joined.display());
            return 1;
        }
        vec![joined]
    } else if diff_only {
        let mut changed = collect_changed_paths(repo);
        if changed.is_empty() {
            let (_, last_commit) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD~1..HEAD"]);
            changed.extend(
                last_commit
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            );
        }
        changed
            .into_iter()
            .map(|rel| repo.join(rel))
            .filter(|p| p.exists() && p.is_file())
            .collect()
    } else {
        collect_repo_source_files(repo)
    };

    let mut lines = Vec::new();
    for path in target_paths {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(repo)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        for sym in extract_public_symbols(&rel, &src) {
            lines.push(format!("{}:{} [{}] {}", sym.path, sym.line, sym.kind, sym.signature));
        }
    }

    let mut output = String::new();
    for line in lines {
        if output.len() + line.len() + 1 > MAX_FAIL_OUTPUT_BYTES {
            break;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&line);
    }
    if output.is_empty() {
        println!("(no public symbols in target scope)");
    } else {
        println!("{output}");
    }
    0
}

fn detect_repo_stacks(repo: &Path) -> Vec<String> {
    let mut stacks = Vec::new();
    if repo.join("Cargo.toml").exists() {
        stacks.push("rust".to_string());
    }
    if repo.join("data-ml/pyproject.toml").exists() || repo.join("pyproject.toml").exists() {
        stacks.push("python".to_string());
    }
    stacks
}

fn collect_changed_paths(repo: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    for line in status.lines() {
        if line.len() > 3 {
            out.push(line[3..].trim().to_string());
        }
    }
    let (_, diff_names) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD"]);
    for line in diff_names.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

fn parse_rust_test_counts(output: &str) -> (u64, u64) {
    let mut passed = 0u64;
    let mut failed = 0u64;
    for line in output.lines() {
        if !line.contains("test result:") {
            continue;
        }
        for seg in line.split(';') {
            let parts: Vec<&str> = seg.split_whitespace().collect();
            for win in parts.windows(2) {
                if let Ok(n) = win[0].parse::<u64>() {
                    if win[1] == "passed" {
                        passed += n;
                    } else if win[1] == "failed" {
                        failed += n;
                    }
                }
            }
        }
    }
    (passed, failed)
}

fn parse_pytest_counts(output: &str) -> (u64, u64) {
    let mut passed = 0u64;
    let mut failed = 0u64;
    for line in output.lines().rev() {
        if line.contains(" passed") || line.contains(" failed") {
            let cleaned = line.replace(',', " ");
            let parts: Vec<&str> = cleaned.split_whitespace().collect();
            for win in parts.windows(2) {
                if let Ok(n) = win[0].parse::<u64>() {
                    if win[1] == "passed" {
                        passed = n;
                    } else if win[1] == "failed" || win[1] == "error" || win[1] == "errors" {
                        failed += n;
                    }
                }
            }
            if passed > 0 || failed > 0 {
                break;
            }
        }
    }
    (passed, failed)
}

/// Load per-model hit rates from the gold routing outcomes parquet, if present.
/// Silently returns an empty map when the dataset or tooling is unavailable.
fn load_hit_rate_bps(repo: &Path) -> std::collections::HashMap<String, u16> {
    let mut out = std::collections::HashMap::new();
    let parquet = repo.join(".storage/medallion/gold/routing_outcomes.parquet");
    if !parquet.exists() {
        return out;
    }
    let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    };
    let parquet_literal = parquet
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let script = format!(
        "import json, duckdb; c=duckdb.connect(); rows=c.execute(\"SELECT model_slug, MAX(hit_rate_bps) FROM read_parquet('{parquet_literal}') WHERE hit_rate_bps IS NOT NULL GROUP BY 1\").fetchall(); print(json.dumps([[s, int(v)] for s, v in rows if v is not None]))"
    );
    let (ok, raw) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
    if !ok {
        return out;
    }
    if let Some(Value::Array(entries)) = raw
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    {
        for entry in entries {
            if let (Some(slug), Some(rate)) = (
                entry.get(0).and_then(Value::as_str),
                entry.get(1).and_then(Value::as_u64),
            ) {
                if rate <= u64::from(u16::MAX) {
                    out.insert(slug.to_string(), rate as u16);
                }
            }
        }
    }
    out
}

fn run_route(
    pool: ModelPool,
    failed_slugs: &[String],
    discovered_json: Option<&str>,
    repo: &Path,
) -> u8 {
    let mut models = match discovered_json {
        Some(spec) => match load_discovered_from_spec(spec) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("failed to load --discovered-json: {e}");
                return 2;
            }
        },
        None => discover_models_with_cache(repo),
    };

    // Normalize any hy4 model so cached low-tier classifications do not suppress it.
    for model in &mut models {
        if model.slug.to_ascii_lowercase().contains("hy4") {
            model.capability_tier = model.capability_tier.max(3);
        }
    }

    // Enrich models with observed hit rates from the gold layer when available.
    let hit_rates = load_hit_rate_bps(repo);
    if !hit_rates.is_empty() {
        for model in &mut models {
            if model.hit_rate_bps.is_none() {
                model.hit_rate_bps = hit_rates.get(&model.slug).copied();
            }
        }
    }

    match select_model_route(pool, &models, failed_slugs) {
        Ok(selection) => match serde_json::to_string_pretty(&selection) {
            Ok(json) => {
                println!("{json}");
                0
            }
            Err(e) => {
                eprintln!("serialization error: {e}");
                2
            }
        },
        Err(err) => {
            eprintln!("{err}");
            2
        }
    }
}

fn path_touches_security_or_schema(paths: &[String]) -> bool {
    paths.iter().any(|path| {
        let lower = path.to_ascii_lowercase();
        lower.contains("security")
            || lower.contains("schema")
            || lower.contains("auth")
            || lower.contains("credential")
            || lower.contains("secret")
            || lower.contains("migration")
            || lower.ends_with(".sql")
    })
}

fn load_module_health_hotspots(repo: &Path) -> Vec<serde_json::Value> {
    let mut hotspots = Vec::new();
    let parquet = repo.join(".storage/medallion/gold/module_health.parquet");
    if !parquet.exists() {
        return hotspots;
    }
    let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    };
    let parquet_literal = parquet
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let script = format!(
        "import json, duckdb; c=duckdb.connect(); rows=c.execute(\"SELECT module_key, avg_pain_score, total_rework, token_tax_index FROM read_parquet('{parquet_literal}') ORDER BY token_tax_index DESC LIMIT 8\").fetchall(); print(json.dumps([[str(a), float(b or 0), int(c or 0), int(d or 0)] for a,b,c,d in rows]))"
    );
    let (ok, raw) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
    if !ok {
        return hotspots;
    }
    let Some(Value::Array(rows)) = raw
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    else {
        return hotspots;
    };
    for row in rows {
        let Some(module) = row.get(0).and_then(Value::as_str) else {
            continue;
        };
        let pain_score = row
            .get(1)
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0) as u64;
        let rework_count = row.get(2).and_then(Value::as_u64).unwrap_or(0);
        let file_lines = if module.ends_with(".rs")
            || module.ends_with(".py")
            || module.ends_with(".ts")
            || module.ends_with(".tsx")
        {
            let candidate = if std::path::Path::new(module).is_absolute() {
                std::path::PathBuf::from(module)
            } else {
                repo.join(module)
            };
            fs::read_to_string(&candidate)
                .map(|s| s.lines().count() as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let decision = evaluate_curation_hotspot(pain_score, rework_count, file_lines);
        hotspots.push(serde_json::json!({
            "module": module,
            "pain_score": pain_score,
            "rework_count": rework_count,
            "file_lines": file_lines,
            "decision": decision.decision,
            "rule_id": decision.rule_id,
            "reason": decision.reason,
        }));
    }
    hotspots
}

fn file_line_hotspots(repo: &Path) -> Vec<serde_json::Value> {
    let mut files: Vec<(String, u32)> = collect_repo_source_files(repo)
        .into_iter()
        .filter_map(|path| {
            fs::read_to_string(&path)
                .ok()
                .map(|src| (path.to_string_lossy().to_string(), src.lines().count() as u32))
        })
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    files.truncate(5);
    files
        .into_iter()
        .map(|(path, lines)| {
            let decision = evaluate_curation_hotspot(0, 0, lines);
            serde_json::json!({
                "module": path,
                "pain_score": 0,
                "rework_count": 0,
                "file_lines": lines,
                "decision": decision.decision,
                "rule_id": decision.rule_id,
                "reason": decision.reason,
            })
        })
        .collect()
}

fn run_curate(repo: &Path, escalate_check: bool) -> u8 {
    let slop_metrics = if repo.join(".storage/slop-baseline.json").exists() {
        fs::read_to_string(repo.join(".storage/slop-baseline.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok())
            .unwrap_or_else(|| collect_slop_metrics(repo))
    } else {
        collect_slop_metrics(repo)
    };

    let state = if repo.join(".storage/hook_state.json").exists() {
        fs::read_to_string(repo.join(".storage/hook_state.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<HookState>(&s).ok())
            .unwrap_or_default()
    } else {
        HookState::default()
    };

    let changed = collect_changed_paths(repo);
    let touches_security = path_touches_security_or_schema(&changed);
    let recommended_pool = evaluate_escalation_policy(
        ModelPool::BulkCoder,
        state.consecutive_failures,
        changed.len() as u32,
        touches_security,
    );

    let mut hotspots = load_module_health_hotspots(repo);
    hotspots.extend(file_line_hotspots(repo));

    let output = serde_json::json!({
        "policy_mode": "escalate_only",
        "escalate_check": escalate_check,
        "recommended_pool": recommended_pool,
        "consecutive_failures": state.consecutive_failures,
        "diff_files_count": changed.len(),
        "touches_security_or_schema": touches_security,
        "slop_metrics": slop_metrics,
        "hotspots": hotspots,
    });
    match serde_json::to_string_pretty(&output) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(e) => {
            eprintln!("serialization error: {e}");
            2
        }
    }
}

fn load_discovered_from_spec(spec: &str) -> Result<Vec<DiscoveredModel>, String> {
    let trimmed = spec.trim();
    let raw = if trimmed.starts_with('[') {
        trimmed.to_string()
    } else {
        fs::read_to_string(trimmed).map_err(|e| format!("cannot read '{trimmed}': {e}"))?
    };
    serde_json::from_str::<Vec<DiscoveredModel>>(&raw)
        .map_err(|e| format!("invalid DiscoveredModel JSON array: {e}"))
}

fn discover_models_with_cache(repo: &Path) -> Vec<DiscoveredModel> {
    let cache_path = repo.join(".storage/route_cache.json");
    let now = now_epoch_secs();
    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(cache) = serde_json::from_str::<RouteCache>(&raw) {
            if now.saturating_sub(cache.epoch_secs) <= ROUTE_CACHE_TTL_SECS && !cache.models.is_empty()
            {
                return cache.models;
            }
        }
    }

    let mut models = Vec::new();
    let (ok_oc, oc_out) = run_cmd_in(repo, "opencode", &["models"]);
    if ok_oc {
        for line in oc_out.lines() {
            let slug = line.trim();
            if slug.is_empty() || !slug.contains('/') {
                continue;
            }
            let provider = slug.split('/').next().unwrap_or("unknown").to_string();
            models.push(classify_discovered_model(provider, slug.to_string(), 128_000, false));
        }
    }

    let (ok_pi, pi_out) = run_cmd_in(repo, "pi", &["--list-models"]);
    if ok_pi {
        for line in pi_out.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 5 || cols[0] == "provider" {
                continue;
            }
            let provider = cols[0].to_string();
            let raw_model = cols[1];
            let slug = if raw_model.contains('/') {
                raw_model.to_string()
            } else {
                format!("{provider}/{raw_model}")
            };
            if models.iter().any(|m| m.slug == slug) {
                continue;
            }
            let ctx = parse_context_window(cols[2]);
            let thinking = cols[4].eq_ignore_ascii_case("yes");
            models.push(classify_discovered_model(provider, slug, ctx, thinking));
        }
    }

    if !models.is_empty() {
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let cache = RouteCache {
            epoch_secs: now,
            models: models.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&cache) {
            let _ = fs::write(&cache_path, json);
        }
    }

    models
}

fn classify_discovered_model(
    provider: String,
    slug: String,
    context_window: u32,
    thinking: bool,
) -> DiscoveredModel {
    let lower = slug.to_ascii_lowercase();
    let cost_tier = if lower.contains("-free") || provider == "ollama" {
        0
    } else if lower.contains("flash") || lower.contains("mini") || lower.contains("lite") {
        1
    } else {
        2
    };

    let mut capability_tier: u8 = if lower.contains("550b") || lower.contains("ultra") || lower.contains("step-5") {
        4
    } else if lower.contains("120b") || lower.contains("coder") || lower.contains("35b") || lower.contains("32b") || lower.contains("30b") || lower.contains("hy4") {
        3
    } else if lower.contains("mini") || lower.contains("4b") || lower.contains("7b") || lower.contains("8b") {
        1
    } else {
        2
    };
    if thinking && capability_tier < 5 {
        capability_tier += 1;
    }

    DiscoveredModel {
        provider,
        slug,
        available: true,
        is_deprecated: false,
        status_code: Some(200),
        capability_tier,
        cost_tier,
        context_window,
        hit_rate_bps: None,
    }
}

fn parse_context_window(token: &str) -> u32 {
    let up = token.trim().to_ascii_uppercase();
    if let Some(num) = up.strip_suffix('M') {
        if let Ok(v) = num.parse::<f64>() {
            return (v * 1_000_000.0) as u32;
        }
    }
    if let Some(num) = up.strip_suffix('K') {
        if let Ok(v) = num.parse::<f64>() {
            return (v * 1_000.0) as u32;
        }
    }
    128_000
}

fn run_attach(repo_path: &Path) -> u8 {
    if !repo_path.exists() {
        eprintln!("target repo path does not exist: {}", repo_path.display());
        return 1;
    }

    let storage_dir = repo_path.join(".storage");
    let existed_storage_before = storage_dir.exists();
    for sub in ["receipts", "reports"] {
        if let Err(e) = fs::create_dir_all(storage_dir.join(sub)) {
            eprintln!("failed to create .storage/{sub}: {e}");
            return 1;
        }
    }

    let targets = [
        (".claude/settings.local.json", CLAUDE_SETTINGS_TEMPLATE),
        (".opencode/plugin/hkit.ts", OPENCODE_PLUGIN_TEMPLATE),
        (".pi/extensions/hkit.ts", PI_EXTENSION_TEMPLATE),
    ];

    let mut installed_files = Vec::new();
    for (rel, content) in targets {
        let dest = repo_path.join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("failed to create {}: {e}", parent.display());
                return 1;
            }
        }
        if let Err(e) = fs::write(&dest, content) {
            eprintln!("failed to write {}: {e}", dest.display());
            return 1;
        }
        installed_files.push(rel.to_string());
    }

    let manifest = AttachManifest {
        existed_storage_before,
        installed_files,
    };
    if let Ok(json) = serde_json::to_string_pretty(&manifest) {
        let _ = fs::write(storage_dir.join("attached.json"), json);
    }

    println!("attached hkit adapters and .storage/ to {}", repo_path.display());
    0
}

fn run_detach(repo_path: &Path) -> u8 {
    let storage_dir = repo_path.join(".storage");
    let manifest_path = storage_dir.join("attached.json");
    let manifest = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str::<AttachManifest>(&s).ok());

    let files_to_remove: Vec<String> = manifest
        .as_ref()
        .map(|m| m.installed_files.clone())
        .unwrap_or_else(|| {
            vec![
                ".claude/settings.local.json".to_string(),
                ".opencode/plugin/hkit.ts".to_string(),
                ".pi/extensions/hkit.ts".to_string(),
            ]
        });

    for rel in files_to_remove {
        let path = repo_path.join(&rel);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }

    for dir in [
        ".opencode/plugin",
        ".opencode",
        ".pi/extensions",
        ".pi",
        ".claude",
    ] {
        let d = repo_path.join(dir);
        if d.exists() {
            let _ = fs::remove_dir(&d);
        }
    }

    if let Some(m) = manifest {
        let _ = fs::remove_file(&manifest_path);
        if !m.existed_storage_before && storage_dir.exists() {
            let _ = fs::remove_dir_all(&storage_dir);
        }
    }

    println!("detached hkit adapters from {}", repo_path.display());
    0
}

fn enhanced_path() -> String {
    let home = env::var("HOME").unwrap_or_default();
    let existing = env::var("PATH").unwrap_or_default();
    format!("{home}/.cargo/bin:{home}/.opencode/bin:/opt/homebrew/bin:/usr/local/bin:{existing}")
}

fn run_cmd_in(dir: &Path, bin: &str, args: &[&str]) -> (bool, String) {
    let output = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env("PATH", enhanced_path())
        .output();
    match output {
        Ok(out) => {
            let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&err);
            }
            (out.status.success(), combined)
        }
        Err(e) => (false, format!("failed to spawn '{bin}': {e}\n")),
    }
}

fn git_head_sha(repo: &Path) -> String {
    let (ok, out) = run_cmd_in(repo, "git", &["rev-parse", "HEAD"]);
    let trimmed = out.trim();
    if ok && trimmed.len() >= 7 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        trimmed.to_string()
    } else {
        "0000000".to_string()
    }
}

fn compute_working_tree_hash(repo: &Path) -> String {
    let sha = git_head_sha(repo);
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    let (_, diff) = run_cmd_in(repo, "git", &["diff", "HEAD"]);
    let mut hasher = blake3::Hasher::new();
    hasher.update(sha.as_bytes());
    hasher.update(b"\0");
    hasher.update(status.as_bytes());
    hasher.update(b"\0");
    hasher.update(diff.as_bytes());
    format!("blake3:{}", hasher.finalize().to_hex())
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_utc_iso(epoch_secs: u64) -> String {
    let secs_of_day = epoch_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let days = (epoch_secs / 86_400) as i64 + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

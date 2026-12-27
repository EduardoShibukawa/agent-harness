#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod autoresearch;
mod baseline;
mod bots;
mod bronze_os;
mod claude_llm;
mod cli;
mod codeintel;
mod config;
mod contract;
mod curate;
mod graph;
#[cfg(test)]
mod graph_tests;
mod hints;
#[cfg(test)]
mod hints_tests;
mod hook;
mod hook_state;
#[cfg(test)]
mod injected_budget_tests;
mod intel;
mod layers;
mod loop_guard_state;
mod metrics_report;
mod mise;
mod mutation;
#[cfg(test)]
mod otel_tests;
mod output;
mod post_quality;
mod ratchet_base;
mod scoped_receipts;
mod slop_scope;
mod stop_quality;

mod agent_shim;
mod ast;
#[cfg(test)]
mod ast_tests;
mod ptop;
mod risk;
mod route;
mod run;
mod run_llm;
mod run_record;
mod run_wrap;
mod setup;
mod skills;
mod state_store;
mod tia;
mod tool_spans;
mod user_adapters;
mod util;
mod verify;
mod verify_cache;
mod verify_rules;
mod verify_span;
mod verify_stacks;

use clap::Parser;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use cli::*;
pub(crate) use util::{
    agy_allow_json, canonical_repo, collect_changed_paths, collect_repo_source_files, data_ml_dir,
    enhanced_path, format_utc_iso, git_head_sha, gold_dir, in_comment_or_string, installed_py_tool,
    now_epoch_secs, project_name, rel, renameable, run_cmd_bounded, run_cmd_in,
    run_cmd_unwrapped_in, source_ext, word_match_ranges,
};
pub(crate) use verify::{collect_slop_metrics, load_active_packs};

/// Unix time in nanoseconds, for OTLP `startTimeUnixNano` / `endTimeUnixNano`.
pub(crate) fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Derive a valid 16-hex-character OTLP spanId from a parent span id and a
/// stable discriminator. Concatenating a 32-hex traceId with a 16-hex parent
/// span id produces an invalid 48-char spanId; this keeps it schema-valid
/// while remaining deterministic for a given (parent, discriminator) pair.
pub(crate) fn derive_span_id(parent_span_id: &str, discriminator: &str) -> String {
    let digest = blake3::hash(format!("{parent_span_id}:{discriminator}").as_bytes());
    digest.to_hex()[..16].to_string()
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mode = output::resolve_output_mode(cli.output_mode, cli.compact);
    let code = run_command(cli, mode);
    ExitCode::from(code)
}

/// Dispatch a parsed CLI command to the appropriate subcommand handler.
/// Kept out of `main()` so the top-level function stays within the
/// slop-ratchet line budget.
fn run_command(cli: Cli, mode: hkit_core::OutputMode) -> u8 {
    match cli.command {
        Commands::Metrics { repo, json } => metrics_report::run_metrics(&repo, json),
        Commands::Hook { phase } => hook::run_hook(phase),
        Commands::Verify {
            diff,
            force,
            ratchet,
            update_ratchet,
            update_baseline,
            tier3,
            json,
            layer,
            layers,
            repo,
        } => run_verify(
            verify::VerifyOptions {
                diff,
                force,
                ratchet,
                update_ratchet,
                update_baseline,
                layer,
                layers: *layers,
            },
            tier3,
            &repo,
            if json {
                hkit_core::OutputMode::Json
            } else {
                mode
            },
        ),
        Commands::Intel {
            diff,
            repo,
            file,
            jit,
            refs,
            impact,
            rename,
            apply,
        } => intel::run_intel_dispatch(intel::IntelArgs {
            diff_only: diff,
            repo: &repo,
            single_file: file.as_deref(),
            jit,
            refs: refs.as_deref(),
            impact,
            rename: rename.as_deref(),
            apply,
        }),
        // SPEC-H31:AC-5 — `--setup` runs the config-driven per-worktree hook.
        Commands::SymbolMap {
            repo,
            out,
            max_files,
            max_chars,
            setup,
        } => {
            if setup {
                match config::load_harness_config(&repo) {
                    Ok(Some(cfg)) => config::run_symbol_map_setup(&repo, &cfg),
                    Ok(None) => 1,
                    Err(err) => {
                        eprintln!("FAIL [HG-CONFIG-INVALID] {err}");
                        1
                    }
                }
            } else {
                intel::run_symbol_map(
                    &repo,
                    &out.unwrap_or_else(|| repo.join(".storage/h30_map.md")),
                    max_files,
                    max_chars,
                )
            }
        }
        Commands::Route {
            pool,
            failed_slugs,
            discovered_json,
            quota_json,
            exclude_families,
            quota_threshold,
            repo,
            laya_escalate,
            free_only,
            cloud_free,
            cloud_free_only,
            runtime,
        } => route::run_route(route::RouteCliArgs {
            pool: pool.into(),
            failed_slugs: &failed_slugs,
            discovered_json: discovered_json.as_deref(),
            quota_json: quota_json.as_deref(),
            exclude_families: &exclude_families,
            quota_threshold,
            repo: &repo,
            laya_escalate,
            free_only,
            runtime_filter: runtime.as_deref(),
            cloud_free,
            cloud_free_only,
        }),
        Commands::Attach { repo_path } => config::run_attach(&repo_path),
        Commands::Detach { repo_path } => config::run_detach(&repo_path),
        Commands::BronzeProfile { cwd } => bronze_os::run_bronze_profile(
            &cwd.or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from(".")),
        ),
        Commands::Doctor { repo } => config::run_doctor_with_mode(&repo, None, mode),
        Commands::Risk {
            diff,
            base,
            json,
            repo,
        } => risk::run_risk(
            risk::RiskArgs {
                diff,
                base,
                json,
                repo,
            },
            mode,
        ),
        Commands::Curate {
            repo,
            escalate_check,
            digest,
            bots: bots_flag,
            approve_bots,
            bots_dir,
        } => {
            let dir = bots_dir.unwrap_or_else(bots::default_bots_dir);
            if approve_bots {
                bots::run_approve(&repo, &dir)
            } else if bots_flag {
                bots::run_bots(&repo, &dir)
            } else if digest {
                curate::run_curate_digest(&repo)
            } else {
                route::run_curate(&repo, escalate_check)
            }
        }
        Commands::Graph {
            repo,
            json,
            query,
            cycles,
            diag,
            incremental,
            max_files,
        } => graph::run_graph(
            &repo,
            json,
            graph::GraphOptions {
                query,
                cycles,
                diag,
                incremental,
                max_files,
            },
            match cli.output_mode {
                cli::OutputModeArg::Json => 2,
                cli::OutputModeArg::Compact => 1,
                _ => 0,
            },
        ),
        Commands::Mise { action } => match action {
            MiseAction::Sync { repo } => mise::run_mise_sync(&repo),
        },
        Commands::InstallUser => user_adapters::run_install_user(None),
        Commands::UninstallUser => user_adapters::run_uninstall_user(None),
        Commands::Init {
            repo,
            force,
            layers,
        } => config::run_init(&repo, force, layers.as_deref()),
        Commands::Setup(args) => setup::run_setup(&args),
        Commands::Run { action } => run_action(action),
        Commands::Baseline { action, repo } => baseline::run_baseline(action, &repo),
        Commands::RunRecord {
            repo,
            acceptance,
            attempt,
            provider,
            model,
            tokens_in,
            tokens_out,
            cached_tokens,
            reasoning_tokens,
            usd,
            latency,
            out,
            compare,
            parent,
            retry_count,
        } => run_record::run_run_record(run_record::RunRecordArgs {
            repo,
            acceptance,
            attempt,
            provider,
            model,
            tokens_in,
            tokens_out,
            cached_tokens,
            reasoning_tokens,
            usd,
            latency,
            out,
            compare,
            parent,
            retry_count,
        }),
        Commands::Autoresearch { action } => autoresearch::run(action),
        Commands::External(args) => {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hkit"));
            match dispatch(&exe, &cwd, &args, mode) {
                Ok(command) => run_plugin(command),
                Err(code) => code,
            }
        }
    }
}

/// Return true when tier3 should run: only when the flag is set AND verify passed.
pub(crate) fn should_run_tier3(tier3: bool, verify_code: u8) -> bool {
    tier3 && verify_code == 0
}

/// Run verification and, when opted in, the Tier-3 mutation gate. Kept out of
/// `main()` so the top-level match stays within the slop-ratchet line budget.
fn run_verify(
    options: verify::VerifyOptions,
    tier3: bool,
    repo: &std::path::Path,
    mode: hkit_core::OutputMode,
) -> u8 {
    let code = verify::run_verify_with_mode(options, repo, mode);
    if should_run_tier3(tier3, code) {
        code.max(mutation::run_tier3(repo))
    } else {
        code
    }
}

/// Dispatch a `Run` subcommand action to the appropriate handler.
fn run_action(action: RunAction) -> u8 {
    match action {
        RunAction::Start {
            spec,
            agent,
            worktree,
            model,
            budget_cents,
            output,
            dispatch_id,
        } => run::run_start(
            spec.as_deref(),
            agent,
            &worktree,
            &model,
            budget_cents,
            output.as_deref(),
            &dispatch_id,
        ),
        RunAction::End {
            run_id,
            runs_root,
            receipt_repo,
            single_slot_max_gb,
            no_resource_profile,
            ptop_seconds,
            worker_run,
        } => run::run_end(
            &run_id,
            &runs_root,
            receipt_repo.as_deref(),
            single_slot_max_gb,
            no_resource_profile,
            ptop_seconds,
            worker_run,
        ),
        RunAction::Wrap {
            command,
            output,
            agent,
            worktree,
            model,
        } => run_wrap::run_wrap(
            &command,
            output.as_deref(),
            agent.as_deref(),
            worktree.as_deref(),
            model.as_deref(),
        ),
        RunAction::WorkerEnv {
            spec,
            agent,
            worktree,
            model,
            budget_cents,
            output,
            dispatch_id,
        } => run::run_worker_env(
            spec.as_deref(),
            agent,
            &worktree,
            &model,
            budget_cents,
            output.as_deref(),
            &dispatch_id,
        ),
    }
}
/// Pure `dream_plugin` doctor report from a resolved source and its
/// `--contract-version`. No source means the plugin is absent, which never
/// fails `doctor` (spec §6.5).
pub(crate) fn dream_plugin_report(source: Option<&str>, version: Option<u32>) -> serde_json::Value {
    let compatible = source.is_some() && version == Some(hkit_core::DREAM_CONTRACT_MAJOR);
    serde_json::json!({
        "present": source.is_some(),
        "source": source,
        "contract_version": version,
        "compatible": compatible,
    })
}

/// True only when a present `hkit-dream` disagrees on the major contract.
pub(crate) fn dream_plugin_mismatch(report: &serde_json::Value) -> bool {
    report["present"].as_bool() == Some(true) && report["compatible"].as_bool() == Some(false)
}

/// Mismatch hint printed by `doctor` (only for a present, incompatible plugin).
pub(crate) fn dream_plugin_warning(report: &serde_json::Value) -> Option<String> {
    dream_plugin_mismatch(report).then(|| {
        format!(
            "hkit-dream contract v{} != core v{} (source: {})",
            report["contract_version"].as_u64().unwrap_or(0),
            hkit_core::DREAM_CONTRACT_MAJOR,
            report["source"].as_str().unwrap_or("unknown"),
        )
    })
}

/// Probe `hkit-dream --contract-version`, resolving the plugin like the
/// dispatcher: sibling of `current_exe()`, PATH, then
/// `uv run --project <data_ml_dir> hkit-dream`. No source -> absent report.
pub(crate) fn probe_dream_plugin(repo: &Path) -> serde_json::Value {
    let bin = "hkit-dream";
    let sibling = std::env::current_exe().ok().and_then(|exe| {
        exe.parent()
            .map(|dir| dir.join(bin))
            .filter(|path| path.is_file())
    });
    let resolved = match sibling {
        Some(path) => Some(("sibling", Command::new(path))),
        None => find_in_path(bin).map(|path| ("path", Command::new(path))),
    };
    let (source, mut command) = match resolved {
        Some(resolved) => resolved,
        None => match (data_ml_dir(repo), find_in_path("uv")) {
            (Some(project), Some(uv)) => {
                let mut command = Command::new(uv);
                command.args(["run", "--project"]).arg(project).arg(bin);
                ("data_ml_dir", command)
            }
            _ => return dream_plugin_report(None, None),
        },
    };
    let version = command
        .arg("--contract-version")
        .env("HKIT_NO_WRAP", "1")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .parse::<u32>()
                .ok()
        });
    dream_plugin_report(Some(source), version)
}

/// Resolve an `hkit-<name>` plugin into a ready-to-exec command. `Err` is the
/// exit code after the failure has been reported on stderr.
fn dispatch(
    exe: &Path,
    cwd: &Path,
    args: &[String],
    mode: hkit_core::OutputMode,
) -> Result<Command, u8> {
    let name = match args.first() {
        Some(name) => name.as_str(),
        None => return Err(plugin_fail("missing plugin name", 2)),
    };
    if let Some(suggestion) = suggest_typo(name) {
        return Err(plugin_fail(
            &format!("unknown command '{name}'; did you mean {suggestion}?"),
            2,
        ));
    }
    if !valid_plugin_name(name) {
        return Err(plugin_fail(
            &format!("invalid plugin name '{name}'; expected ^[a-z][a-z0-9-]*$"),
            2,
        ));
    }
    if let Ok(depth) = std::env::var("HKIT_DISPATCH_DEPTH") {
        if depth.parse::<u8>().map_or(true, |value| value >= 1) {
            return Err(plugin_fail(
                &format!("recursion guard: HKIT_DISPATCH_DEPTH={depth}"),
                1,
            ));
        }
    }
    let repo_flag = args
        .iter()
        .any(|arg| arg == "--repo" || arg.starts_with("--repo="));
    let bin_name = format!("hkit-{name}");
    let sibling = exe
        .parent()
        .map(|dir| dir.join(&bin_name))
        .filter(|candidate| candidate.is_file());
    let mut command = match sibling.or_else(|| find_in_path(&bin_name)) {
        Some(path) => {
            let mut command = Command::new(path);
            command.args(&args[1..]);
            command
        }
        None if name == "dream" => {
            let project = match data_ml_dir(cwd) {
                Some(dir) => dir,
                None => return Err(plugin_not_found(&bin_name)),
            };
            let uv = match find_in_path("uv") {
                Some(uv) => uv,
                None => return Err(plugin_not_found(&bin_name)),
            };
            let mut command = Command::new(uv);
            command
                .args(["run", "--project"])
                .arg(project)
                .arg("hkit-dream")
                .args(&args[1..]);
            command
        }
        None => return Err(plugin_not_found(&bin_name)),
    };
    let (compact, output) = match mode {
        hkit_core::OutputMode::Normal => ("0", "normal"),
        hkit_core::OutputMode::Compact => ("1", "compact"),
        hkit_core::OutputMode::Json => ("0", "json"),
    };
    command
        .env("HKIT_COMPACT", compact)
        .env("HKIT_OUTPUT", output)
        .env("HKIT_NO_WRAP", "1")
        .env("HKIT_DISPATCH_DEPTH", "1")
        .env("PATH", enhanced_path());
    if !repo_flag {
        command.env("HKIT_REPO", repo_root(cwd));
    }
    for key in ["TRACEPARENT", "TRACESTATE"] {
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
    Ok(command)
}

fn plugin_fail(message: &str, code: u8) -> u8 {
    eprintln!("FAIL [plugin] {message}");
    code
}

fn plugin_not_found(bin: &str) -> u8 {
    plugin_fail(
        &format!("'{bin}' not found\nHint: install {bin} on PATH or under ~/.local/bin (for dream: uv tool install --editable <agent-harness>/data-ml)"),
        127,
    )
}

/// Replace the process with the plugin on Unix (preserves stdin/TTY/signals);
/// elsewhere spawn and map signal termination to `128 + sig`.
fn run_plugin(mut command: Command) -> u8 {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // `exec` only returns on failure (Rust 1.100 signature: -> io::Error).
        let err = command.exec();
        plugin_fail(&format!("exec failed: {err}"), 127)
    }
    #[cfg(not(unix))]
    {
        match command.status() {
            Ok(status) => match status.code() {
                Some(code) => u8::try_from(code).unwrap_or(1),
                None => 128 + 15,
            },
            Err(err) => plugin_fail(&format!("spawn failed: {err}"), 127),
        }
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

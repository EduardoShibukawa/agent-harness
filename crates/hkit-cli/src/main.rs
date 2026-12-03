#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod bots;
mod cli;
mod codeintel;
mod config;
mod contract;
mod curate;
mod hints;
#[cfg(test)]
mod hints_tests;
mod hook;
mod hook_state;
mod intel;
mod layers;
mod loop_guard_state;
mod mise;
mod mutation;
mod output;
mod scoped_receipts;

mod agent_shim;
mod ast;
#[cfg(test)]
mod ast_tests;
mod ptop;
mod route;
mod run;
mod run_llm;
mod run_wrap;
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

use clap::Parser;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use cli::*;
pub(crate) use util::{
    agy_allow_json, canonical_repo, collect_changed_paths, collect_repo_source_files, data_ml_dir,
    enhanced_path, format_utc_iso, git_head_sha, gold_dir, in_comment_or_string, now_epoch_secs,
    project_name, rel, renameable, run_cmd_bounded, run_cmd_in, run_cmd_unwrapped_in, source_ext,
    word_match_ranges,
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
    let code = match cli.command {
        Commands::Hook { phase } => hook::run_hook(phase),
        Commands::Verify {
            diff,
            force,
            ratchet,
            update_ratchet,
            tier3,
            layer,
            layers,
            repo,
        } => run_verify(
            verify::VerifyOptions {
                diff,
                force,
                ratchet,
                update_ratchet,
                layer,
                layers: *layers,
            },
            tier3,
            &repo,
            mode,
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
        Commands::Doctor { repo } => config::run_doctor_with_mode(&repo, None, mode),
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
        Commands::Mise { action } => match action {
            MiseAction::Sync { repo } => mise::run_mise_sync(&repo),
        },
        Commands::InstallUser => user_adapters::run_install_user(None),
        Commands::UninstallUser => user_adapters::run_uninstall_user(None),
        Commands::Init { repo, force } => config::run_init(&repo, force),
        Commands::Run { action } => match action {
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
        },
        Commands::External(args) => {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hkit"));
            match dispatch(&exe, &cwd, &args, mode) {
                Ok(command) => run_plugin(command),
                Err(code) => code,
            }
        }
    };
    ExitCode::from(code)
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
    if tier3 {
        code.max(mutation::run_tier3(repo))
    } else {
        code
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
mod tests {
    use super::{Cli, Commands, LayerArg};
    use crate::{hook, verify};
    use clap::Parser;
    use hkit_core::{validate_language_pack, Decision, HookState, LanguagePack};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Serializes tests that mutate process-global environment variables.
    pub(crate) static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn verify_options(layer: LayerArg) -> verify::VerifyOptions {
        verify::VerifyOptions {
            diff: false,
            force: false,
            ratchet: false,
            update_ratchet: false,
            layer,
            layers: crate::layers::LayerInputs::default(),
        }
    }

    fn valid_ts_pack() -> LanguagePack {
        LanguagePack {
            language: "typescript".to_string(),
            extensions: vec![".ts".to_string(), ".tsx".to_string()],
            verify_commands: vec!["true".to_string()],
            symbol_prefixes: vec!["export ".to_string()],
            suppression_markers: vec![
                "// @ts-ignore".to_string(),
                "// @ts-expect-error".to_string(),
            ],
            red_assertion_markers: Vec::new(),
        }
    }

    #[test]
    fn cli_parses_mise_sync_with_repo() {
        let parsed = Cli::try_parse_from(["hkit", "mise", "sync", "--repo", "some/repo"]);
        assert!(parsed.is_ok(), "parse failed");
        if let Ok(cli) = parsed {
            assert!(matches!(
                cli.command,
                Commands::Mise {
                    action: super::MiseAction::Sync { ref repo }
                } if repo == &PathBuf::from("some/repo")
            ));
        }
    }

    #[test]
    fn dual_key_laya_weights_json_deserializes_without_duplicate_field_error() {
        let dual_key = r#"{"mode":"escalate_only","sample_size":1920,"error_weight":760,"error_weight_bps":760,"thrash_weight":513,"thrash_weight_bps":513,"deny_weight":506,"deny_weight_bps":506,"rework_weight":500,"rework_weight_bps":500,"escalate_threshold_bps":760}"#;
        let parsed: hkit_core::LayaWeights = serde_json::from_str(dual_key).unwrap_or_default();
        assert_eq!(parsed.sample_size, 1920);
        assert_eq!(parsed.error_weight_bps, 760);
        assert_eq!(parsed.escalate_threshold_bps, 760);
    }

    #[test]
    fn test_typescript_pack_detection_slop_markers_and_invalid_pack_fail_closed() {
        let dir = temp_dir("ts-pack");
        let _ = fs::write(dir.join("tsconfig.json"), "{}");
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::write(
            dir.join("packs/typescript.json"),
            serde_json::to_string_pretty(&valid_ts_pack()).unwrap_or_default(),
        );
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(
            dir.join("src/sample.ts"),
            "const a = 1;\n// @ts-ignore\nexport const b = 2;\n",
        );

        let packs = verify::load_active_packs(&dir).unwrap_or_default();
        assert_eq!(packs.len(), 1, "valid TypeScript pack must load");
        assert_eq!(packs[0].language, "typescript");
        let stacks = verify::detect_repo_stacks(&dir);
        assert!(stacks.iter().any(|s| s == "typescript"));
        let metrics = verify::collect_slop_metrics(&dir, &packs);
        assert!(
            metrics.suppression_count >= 1,
            "ts-ignore marker must be counted as suppression"
        );

        let invalid = LanguagePack {
            language: "typescript".to_string(),
            extensions: vec![".ts".to_string()],
            verify_commands: vec![],
            symbol_prefixes: vec!["export ".to_string()],
            suppression_markers: vec!["// @ts-ignore".to_string()],
            red_assertion_markers: Vec::new(),
        };
        assert_eq!(validate_language_pack(&invalid).decision, Decision::Deny);
        let _ = fs::write(
            dir.join("packs/typescript.json"),
            serde_json::to_string_pretty(&invalid).unwrap_or_default(),
        );
        let result = verify::load_active_packs(&dir);
        assert!(result.is_err(), "invalid pack must fail closed");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_untracked_file_changes_working_tree_hash_and_tampered_receipt_denied() {
        let dir = temp_dir("tree-hash");
        let _ = super::run_cmd_in(&dir, "git", &["init", "-q"]);
        let _ = super::run_cmd_in(&dir, "git", &["config", "user.email", "test@example.com"]);
        let _ = super::run_cmd_in(&dir, "git", &["config", "user.name", "Test"]);
        let _ = fs::write(dir.join("tracked.txt"), "v1");
        let _ = super::run_cmd_in(&dir, "git", &["add", "tracked.txt"]);
        let _ = super::run_cmd_in(&dir, "git", &["commit", "-q", "-m", "init"]);

        let before = hook::compute_working_tree_hash(&dir);
        let _ = fs::write(dir.join("untracked.txt"), "new");
        let after = hook::compute_working_tree_hash(&dir);
        assert_ne!(
            before, after,
            "untracked file must change the working tree hash"
        );

        let _ = fs::create_dir_all(dir.join(".storage/receipts"));
        let receipt = format!(
            r#"{{"receipt_id":"rcpt-test","git_sha":"0000000","working_tree_hash":"{after}","receipt_hash":"blake3:tampered","verdict":"PASS","tests_run":1,"tests_passed":1,"tests_failed":0,"stacks_checked":["typescript"],"layers_checked":["all"],"ratchet_status":"SKIPPED","timestamp_utc":"1970-01-01T00:00:00Z","epoch_secs":0,"command":"test","summary":"test"}}"#
        );
        let _ = fs::write(dir.join(".storage/receipts/latest.json"), receipt);
        let decision = hook::run_hook_stop(&dir, 3600);
        assert_eq!(decision.decision, Decision::Deny);
        assert_eq!(decision.rule_id, "HG-STOP-TAMPERED-RECEIPT");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_etl_layer_requires_manifest() {
        let dir = temp_dir("etl-layer");
        let (ok, log) =
            verify::check_layers(&dir, LayerArg::Etl, &crate::layers::LayerInputs::default());
        assert!(!ok, "ETL layer must fail closed without a manifest");
        assert!(
            log.contains("HG-LAYER-ETL-MANIFEST"),
            "expected HG-LAYER-ETL-MANIFEST in log, got: {log}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_verify_typescript_fixture_sets_skipped_ratchet_and_resets_hook_state() {
        let dir = temp_dir("ts-verify");
        let _ = fs::write(dir.join("tsconfig.json"), "{}");
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::write(
            dir.join("packs/typescript.json"),
            serde_json::to_string_pretty(&valid_ts_pack()).unwrap_or_default(),
        );
        let _ = fs::create_dir_all(dir.join(".storage"));
        let state = HookState {
            consecutive_failures: 3,
            last_failure_signature: Some("sig".to_string()),
            total_denies: 7,
            recent_denies: 4,
            thrash_count: 2,
            rework_count: 5,
        };
        let _ = fs::write(
            dir.join(".storage/hook_state.json"),
            serde_json::to_string_pretty(&state).unwrap_or_default(),
        );

        let code = verify::run_verify_with(verify_options(LayerArg::All), &dir);
        assert_eq!(code, 0, "verify on a valid TypeScript fixture must pass");

        let raw_receipt =
            fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default();
        let receipt: serde_json::Value = serde_json::from_str(&raw_receipt).unwrap_or_default();
        assert_eq!(receipt["ratchet_status"], "SKIPPED");

        let raw_state =
            fs::read_to_string(dir.join(".storage/hook_state.json")).unwrap_or_default();
        let after: HookState = serde_json::from_str(&raw_state).unwrap_or_default();
        assert_eq!(after.consecutive_failures, 0);
        assert_eq!(after.recent_denies, 0);
        assert_eq!(after.thrash_count, 0);
        assert_eq!(after.rework_count, 0);
        assert_eq!(after.total_denies, 7, "total_denies must be preserved");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_verify_appends_receipt_history_and_one_level_pyproject_detection() {
        let dir = temp_dir("receipt-history");
        let _ = fs::create_dir_all(dir.join("backend"));
        let _ = fs::write(
            dir.join("backend/pyproject.toml"),
            "[project]\nname='backend'\n",
        );
        let _ = fs::create_dir_all(dir.join("packs"));
        let python = LanguagePack {
            language: "python".to_string(),
            extensions: vec![".py".to_string()],
            verify_commands: vec!["echo 1 passed format".to_string()],
            symbol_prefixes: vec!["def ".to_string()],
            suppression_markers: vec!["# noqa".to_string()],
            red_assertion_markers: Vec::new(),
        };
        let _ = fs::write(
            dir.join("packs/python.json"),
            serde_json::to_string_pretty(&python).unwrap_or_default(),
        );
        assert!(
            verify::detect_repo_stacks(&dir)
                .iter()
                .any(|s| s == "python"),
            "1-level backend/pyproject.toml must be detected"
        );
        let _ = fs::write(
            dir.join("harness.yaml"),
            "version: 1\nproject_name: history\nverify_commands:\n  python:\n    - echo 1 passed format\n",
        );
        for expected in [1, 2] {
            let mut options = verify_options(LayerArg::Ui);
            options.force = true;
            let code = verify::run_verify_with(options, &dir);
            assert_eq!(code, 0, "python fixture verify must pass");
            let history =
                fs::read_to_string(dir.join(".storage/receipts/history.jsonl")).unwrap_or_default();
            assert_eq!(
                history.lines().count(),
                expected,
                "history must be append-only"
            );
        }
        let history =
            fs::read_to_string(dir.join(".storage/receipts/history.jsonl")).unwrap_or_default();
        let last: serde_json::Value =
            serde_json::from_str(history.lines().last().unwrap_or("{}")).unwrap_or_default();
        assert_eq!(last["verdict"], "PASS");
        assert_eq!(last["tests_run"], 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_count_test_outcomes_parses_rust_and_pytest_summaries() {
        let rust_out = "test result: ok. 6 passed; 0 failed; 0 ignored\ntest result: ok. 18 passed; 0 failed; 0 ignored";
        assert_eq!(verify::count_test_outcomes(rust_out, "failed"), (24, 0));
        assert_eq!(
            verify::count_test_outcomes("7 passed, 1 failed in 1.0s", "failed"),
            (7, 1)
        );
    }
}

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod bootstrap;
mod bots;
mod codeintel;
mod config;
mod curate;
mod dream_metrics;
mod dream_observability;
mod hook;
mod intel;
mod layers;
mod lsp;
mod mine;
mod mutation;
mod orchestrate_bot;
mod ptop;
mod route;
mod run;
mod run_wrap;
mod skills;
mod tia;
mod util;
mod verify;
mod verify_eval;

use clap::{Parser, Subcommand, ValueEnum};
use hkit_core::ModelPool;
use std::path::PathBuf;
use std::process::ExitCode;

pub(crate) use route::{file_line_hotspots, load_module_health_hotspots};
pub(crate) use util::{
    agy_allow_json, augment_pre_decision, canonical_repo, collect_changed_paths,
    collect_repo_source_files, enhanced_path, format_utc_iso, git_head_sha, in_comment_or_string,
    now_epoch_secs, project_name, rel, renameable, run_cmd_bounded, run_cmd_in, source_ext,
    word_match_ranges,
};
pub(crate) use verify::{collect_slop_metrics, load_active_packs};

#[derive(Parser)]
#[command(
    name = "hkit",
    version,
    about = "Thin imperative shell for agent-harness"
)]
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
        #[arg(long)]
        tier3: bool,
        #[arg(long, value_enum, default_value_t = LayerArg::All)]
        layer: LayerArg,
        #[command(flatten)]
        layers: layers::LayerInputs,
        #[arg(long)]
        eval: Option<PathBuf>,
        #[arg(long)]
        bot: Option<String>,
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
        #[arg(long)]
        lsp: bool,
        #[arg(long)]
        jit: bool,
        #[arg(long)]
        refs: Option<String>,
        #[arg(long)]
        impact: bool,
        #[arg(long, num_args = 2, value_names = ["OLD", "NEW"])]
        rename: Option<Vec<String>>,
        #[arg(long)]
        apply: bool,
    },
    Route {
        #[arg(long, value_enum)]
        pool: PoolArg,
        #[arg(long = "failed-slug")]
        failed_slugs: Vec<String>,
        #[arg(long, alias = "discovered_json")]
        discovered_json: Option<String>,
        #[arg(long, alias = "quota_json")]
        quota_json: Option<String>,
        #[arg(long = "exclude-family")]
        exclude_families: Vec<String>,
        #[arg(long)]
        quota_threshold: Option<u8>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        laya_escalate: bool,
        #[arg(long, alias = "free_only")]
        free_only: bool,
        #[arg(long, alias = "cloud_free")]
        cloud_free: bool,
        #[arg(long = "cloud-free-only", alias = "cloud_free_only")]
        cloud_free_only: bool,
        #[arg(long, env = "CENTAI_API_KEY")]
        centai_api_key: Option<String>,
        #[arg(long, env = "DEEPSEEK_API_KEY")]
        deepseek_api_key: Option<String>,
        #[arg(long)]
        runtime: Option<String>,
    },
    Bootstrap {
        #[command(subcommand)]
        action: BootstrapAction,
    },
    Orchestrate {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        bot: PathBuf,
    },
    Mine {
        #[command(subcommand)]
        action: MineAction,
    },
    DreamLoop {
        #[command(subcommand)]
        action: DreamLoopAction,
    },
    Attach {
        repo_path: PathBuf,
    },
    Detach {
        repo_path: PathBuf,
    },
    Doctor {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Curate {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        escalate_check: bool,
        #[arg(long)]
        digest: bool,
        #[arg(long)]
        bots: bool,
        #[arg(long)]
        approve_bots: bool,
        #[arg(long)]
        bots_dir: Option<PathBuf>,
    },
    InstallUser,
    UninstallUser,
    Init {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        force: bool,
    },
    Lsp {
        #[command(subcommand)]
        action: LspAction,
    },
    Run {
        #[command(subcommand)]
        action: RunAction,
    },
}

#[derive(Subcommand)]
pub(crate) enum RunAction {
    Start {
        #[arg(long)]
        spec: Option<String>,
        #[arg(long, value_enum)]
        agent: RunAgent,
        #[arg(long)]
        worktree: String,
        #[arg(long)]
        model: String,
        #[arg(long, default_value_t = 0)]
        budget_cents: i64,
        /// Run directory; defaults to `.storage/harness/runs/<generated run_id>`.
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "")]
        dispatch_id: String,
    },
    End {
        #[arg(long)]
        run_id: String,
        #[arg(long, default_value = ".storage/harness/runs")]
        runs_root: PathBuf,
        /// Repository whose `.storage/receipts/latest.json` gates the verdict.
        #[arg(long)]
        receipt_repo: Option<String>,
        /// RSS cap (GB) for the single-slot GPU policy on the verdict.
        #[arg(long, default_value_t = 26.0)]
        single_slot_max_gb: f64,
        /// Skip resource-profile capture entirely (G2 dogfood gap).
        #[arg(long)]
        no_resource_profile: bool,
        /// ptop capture duration in seconds (0 disables capture).
        #[arg(long, default_value_t = 300)]
        ptop_seconds: u64,
    },
    Wrap {
        /// Command to wrap (everything after `--`).
        #[arg(trailing_var_arg = true, required = true)]
        command: Vec<String>,
        /// Run directory; defaults to `.storage/harness/runs/<run_id>`.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Agent name (defaults to ORCA_AGENT or "opencode").
        #[arg(long)]
        agent: Option<String>,
        /// Worktree (defaults to ORCA_WORKSPACE_ID or ".").
        #[arg(long)]
        worktree: Option<String>,
        /// Model (defaults to ORCA_AGENT_MODEL or "unknown").
        #[arg(long)]
        model: Option<String>,
    },
}

#[derive(Subcommand)]
enum LspAction {
    Serve {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Status {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Stop {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Query {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        file: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum HookHost {
    Auto,
    Standard,
    Antigravity,
}

#[derive(Subcommand)]
pub(crate) enum HookPhase {
    Pre {
        #[arg(long)]
        cmd: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, value_enum, default_value_t = HookHost::Auto)]
        host: HookHost,
        #[arg(long)]
        require_harness_yaml: bool,
    },
    Post {
        #[arg(long)]
        failure_sig: Option<String>,
        #[arg(long)]
        ok: bool,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, value_enum, default_value_t = HookHost::Auto)]
        host: HookHost,
        #[arg(long)]
        require_harness_yaml: bool,
    },
    Stop {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value_t = 3600)]
        max_age_secs: u64,
        #[arg(long, value_enum, default_value_t = HookHost::Auto)]
        host: HookHost,
        #[arg(long)]
        require_harness_yaml: bool,
        #[arg(long)]
        validate_struct: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum BootstrapAction {
    DreamLoop {
        #[arg(long)]
        name: String,
        #[arg(long, default_value_t = 2)]
        level: u8,
        #[arg(long, default_value = "src/**")]
        fs_globs: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum MineAction {
    EvalCases {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum DreamLoopAction {
    Status {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Quality {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value = "7d")]
        since: String,
    },
    ArchitectReport {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Cost {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value = "30d")]
        since: String,
    },
    Trace {
        #[arg(long)]
        bot: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value_t = 1)]
        iteration: u32,
    },
}

pub(crate) use run::RunAgent;

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum PoolArg {
    #[value(alias = "frontier-reasoner")]
    FrontierReasoner,
    #[value(alias = "arch-reviewer")]
    ArchReviewer,
    #[value(alias = "bulk-coder")]
    BulkCoder,
    #[value(alias = "fast-scout")]
    FastScout,
    #[value(alias = "vision-judge")]
    VisionJudge,
}

impl From<PoolArg> for ModelPool {
    fn from(value: PoolArg) -> Self {
        match value {
            PoolArg::FrontierReasoner => Self::FrontierReasoner,
            PoolArg::ArchReviewer => Self::ArchReviewer,
            PoolArg::BulkCoder => Self::BulkCoder,
            PoolArg::FastScout => Self::FastScout,
            PoolArg::VisionJudge => Self::VisionJudge,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum LayerArg {
    All,
    Etl,
    Api,
    Ui,
}

impl LayerArg {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Etl => "etl",
            Self::Api => "api",
            Self::Ui => "ui",
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Hook { phase } => hook::run_hook(phase),
        Commands::Verify {
            diff,
            ratchet,
            update_ratchet,
            tier3,
            layer,
            layers,
            eval,
            bot,
            repo,
        } => {
            if let Some(eval_path) = eval {
                verify_eval::run_verify_eval(&eval_path, bot.as_deref().unwrap_or(""), &repo)
            } else {
                run_verify(diff, ratchet, update_ratchet, tier3, layer, layers, &repo)
            }
        }
        Commands::Intel {
            diff,
            repo,
            file,
            lsp,
            jit,
            refs,
            impact,
            rename,
            apply,
        } => intel::run_intel_dispatch(intel::IntelArgs {
            diff_only: diff,
            repo: &repo,
            single_file: file.as_deref(),
            use_lsp: lsp,
            jit,
            refs: refs.as_deref(),
            impact,
            rename: rename.as_deref(),
            apply,
        }),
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
            centai_api_key,
            deepseek_api_key,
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
            centai_api_key: centai_api_key.as_deref(),
            deepseek_api_key: deepseek_api_key.as_deref(),
        }),
        Commands::Bootstrap { action } => match action {
            BootstrapAction::DreamLoop {
                name,
                level,
                fs_globs,
                repo,
            } => bootstrap::run_bootstrap_dream_loop(&name, level, &fs_globs, &repo),
        },
        Commands::Mine { action } => match action {
            MineAction::EvalCases { bot, repo } => mine::run_mine_eval_cases(&bot, &repo),
        },
        Commands::DreamLoop { action } => match action {
            DreamLoopAction::Status { bot, repo } => {
                dream_observability::run_dream_loop_status(&bot, &repo)
            }
            DreamLoopAction::Quality { bot, repo, since } => {
                dream_observability::run_dream_loop_quality(&bot, &repo, &since)
            }
            DreamLoopAction::ArchitectReport { bot, repo } => {
                dream_observability::run_dream_loop_architect_report(&bot, &repo)
            }
            DreamLoopAction::Cost { bot, repo, since } => {
                dream_observability::run_dream_loop_cost(&bot, &repo, &since)
            }
            DreamLoopAction::Trace {
                bot,
                repo,
                iteration,
            } => dream_observability::run_dream_loop_trace(&bot, &repo, iteration),
        },
        Commands::Orchestrate { repo, bot } => orchestrate_bot::run_orchestrate_bot(&bot, &repo),
        Commands::Attach { repo_path } => config::run_attach(&repo_path),
        Commands::Detach { repo_path } => config::run_detach(&repo_path),
        Commands::Doctor { repo } => config::run_doctor(&repo),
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
        Commands::InstallUser => config::run_install_user(None),
        Commands::UninstallUser => config::run_uninstall_user(None),
        Commands::Init { repo, force } => config::run_init(&repo, force),
        Commands::Lsp { action } => run_lsp(action),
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
            } => run::run_end(
                &run_id,
                &runs_root,
                receipt_repo.as_deref(),
                single_slot_max_gb,
                no_resource_profile,
                ptop_seconds,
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
        },
    };
    ExitCode::from(code)
}

/// Run verification and, when opted in, the Tier-3 mutation gate. Kept out of
/// `main()` so the top-level match stays within the slop-ratchet line budget.
fn run_verify(
    diff: bool,
    ratchet: bool,
    update_ratchet: bool,
    tier3: bool,
    layer: LayerArg,
    layers: layers::LayerInputs,
    repo: &std::path::Path,
) -> u8 {
    let code = verify::run_verify_with(
        verify::VerifyOptions {
            diff,
            ratchet,
            update_ratchet,
            layer,
            layers,
        },
        repo,
    );
    if tier3 {
        code.max(mutation::run_tier3(repo))
    } else {
        code
    }
}

/// Dispatch an `hkit lsp` subcommand. Kept out of `main()` so the top-level
/// match stays within the slop-ratchet function-line budget.
fn run_lsp(action: LspAction) -> u8 {
    match action {
        LspAction::Serve { repo } => lsp::run_serve(&repo),
        LspAction::Status { repo } => lsp::status(&repo),
        LspAction::Stop { repo } => lsp::stop(&repo),
        LspAction::Query { repo, file } => match lsp::query_delta(&repo, &file, true) {
            Some(diags) => {
                println!(
                    "{}",
                    serde_json::json!({ "file": file, "diagnostics": diags })
                );
                0
            }
            None => 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::LayerArg;
    use crate::{hook, verify};
    use hkit_core::{validate_language_pack, Decision, HookState, LanguagePack};
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-cli-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn verify_options(layer: LayerArg) -> verify::VerifyOptions {
        verify::VerifyOptions {
            diff: false,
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
            let code = verify::run_verify_with(verify_options(LayerArg::Ui), &dir);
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

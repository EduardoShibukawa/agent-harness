//! Clap CLI argument definitions.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use hkit_core::ModelPool;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Commit the binary was built from, or `unknown` when unset at build time.
pub(crate) const BUILD_SHA: &str = match option_env!("HKIT_BUILD_SHA") {
    Some(s) if !s.is_empty() => s,
    _ => "unknown",
};
static VERSION: LazyLock<String> =
    LazyLock::new(|| format!("{} ({BUILD_SHA})", env!("CARGO_PKG_VERSION")));

#[derive(Parser)]
#[command(
    name = "hkit",
    version = VERSION.as_str(),
    about = "Thin imperative shell for agent-harness"
)]
pub(crate) struct Cli {
    #[arg(
        long = "format",
        global = true,
        value_enum,
        env = "HKIT_OUTPUT",
        default_value_t = OutputModeArg::Normal
    )]
    pub(crate) output_mode: OutputModeArg,
    #[arg(short = 'q', long = "compact", global = true, env = "HKIT_COMPACT")]
    pub(crate) compact: bool,
    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum OutputModeArg {
    Normal,
    Compact,
    Json,
}

impl From<OutputModeArg> for hkit_core::OutputMode {
    fn from(value: OutputModeArg) -> Self {
        match value {
            OutputModeArg::Normal => Self::Normal,
            OutputModeArg::Compact => Self::Compact,
            OutputModeArg::Json => Self::Json,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    Hook {
        #[command(subcommand)]
        phase: HookPhase,
    },
    Verify {
        #[arg(long)]
        diff: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        ratchet: bool,
        #[arg(long)]
        update_ratchet: bool,
        #[arg(long)]
        update_baseline: bool,
        #[arg(long)]
        tier3: bool,
        /// Emit machine-readable JSON, including structured contract findings.
        #[arg(long)]
        json: bool,
        #[arg(long, value_enum, default_value_t = LayerArg::All)]
        layer: LayerArg,
        #[command(flatten)]
        layers: Box<crate::layers::LayerInputs>,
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
    SymbolMap {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 12)]
        max_files: usize,
        #[arg(long, default_value_t = 4000)]
        max_chars: usize,
        #[arg(long)]
        setup: bool,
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
        #[arg(long)]
        runtime: Option<String>,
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
    /// Advisory PR risk classification from diff.
    Risk {
        #[arg(long)]
        diff: bool,
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    /// Print the Seatbelt profile denying writes under the protected roots.
    BronzeProfile {
        #[arg(long)]
        cwd: Option<PathBuf>,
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
    /// Idempotently sync hkit-managed tasks into `mise.toml`.
    Mise {
        #[command(subcommand)]
        action: MiseAction,
    },
    Graph {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        cycles: bool,
        #[arg(long)]
        diag: bool,
        #[arg(long)]
        incremental: bool,
        #[arg(long, default_value_t = 500)]
        max_files: usize,
    },
    InstallUser,
    UninstallUser,
    Init {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        force: bool,
        /// Comma-separated layer checks to wire into `verify_rules` (cli,ui,api,etl);
        /// omit to get guidance only and choose later.
        #[arg(long)]
        layers: Option<String>,
    },
    /// Build a project harness plan; write only with `--apply` (SPEC-H59).
    Setup(SetupArgs),
    Run {
        #[command(subcommand)]
        action: RunAction,
    },
    /// Write one run_record/1 JSON (SPEC-H81 AC-1).
    RunRecord {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value = "true")]
        acceptance: String,
        #[arg(long, default_value_t = 1)]
        attempt: i64,
        #[arg(long, default_value = "none")]
        provider: String,
        #[arg(long, default_value = "none")]
        model: String,
        #[arg(long, default_value_t = 0)]
        tokens_in: i64,
        #[arg(long, default_value_t = 0)]
        tokens_out: i64,
        #[arg(long, default_value_t = 0)]
        cached_tokens: i64,
        #[arg(long, default_value_t = 0)]
        reasoning_tokens: i64,
        #[arg(long, default_value_t = 0.0)]
        usd: f64,
        #[arg(long, default_value_t = 0.0)]
        latency: f64,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        compare: Option<PathBuf>,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long, default_value_t = 0)]
        retry_count: i64,
    },
    /// Emit recomputable hkit context metrics (SPEC-H75 T04).
    Metrics {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Baseline management subcommand (SPEC-H75).
    Baseline {
        #[command(subcommand)]
        action: BaselineAction,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    /// Autoresearch supervisor: validate a contract or run candidates (AH-I011-S01).
    Autoresearch {
        #[command(subcommand)]
        action: AutoresearchAction,
    },
    /// Unknown subcommands dispatch to `hkit-<name>` plugins.
    #[command(external_subcommand)]
    External(Vec<String>),
}

/// Where `hkit setup --apply` writes the project harness config (SPEC-H72).
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub(crate) enum SetupLayout {
    /// Legacy single `harness.yaml` at the repo root (default).
    Legacy,
    /// `.harness/config.yaml` at the root, `.harness/<app>/config.yaml` per app.
    DotHarness,
}

/// `hkit setup` answers, collected from flags/env (non-interactive MVP).
#[derive(Args)]
pub(crate) struct SetupArgs {
    #[arg(long, default_value = ".")]
    pub(crate) repo: PathBuf,
    #[arg(long, env = "HKIT_SETUP_INTENT")]
    pub(crate) intent: Option<String>,
    #[arg(long = "stack", env = "HKIT_SETUP_STACK")]
    pub(crate) stacks: Vec<String>,
    #[arg(long = "verify", env = "HKIT_SETUP_VERIFY")]
    pub(crate) verify_commands: Vec<String>,
    /// Protected/read-only paths, including secret locations.
    #[arg(long = "protected", env = "HKIT_SETUP_PROTECTED")]
    pub(crate) protected_paths: Vec<String>,
    #[arg(long = "model-tier", env = "HKIT_SETUP_MODEL_TIER")]
    pub(crate) model_tier: Option<String>,
    #[arg(long, env = "HKIT_SETUP_AUTONOMY")]
    pub(crate) autonomy: Option<String>,
    #[arg(long = "reference", env = "HKIT_SETUP_REFERENCE")]
    pub(crate) references: Vec<String>,
    #[arg(long = "non-goal", env = "HKIT_SETUP_NON_GOAL")]
    pub(crate) non_goals: Vec<String>,
    #[arg(long)]
    pub(crate) apply: bool,
    #[arg(long)]
    pub(crate) force: bool,
    /// Output layout: `legacy` (`harness.yaml`) or `dot-harness` (`.harness/`).
    #[arg(long, value_enum, default_value = "legacy", env = "HKIT_SETUP_LAYOUT")]
    pub(crate) layout: SetupLayout,
    /// App path relative to `.harness/` for a per-app config (dot-harness only).
    #[arg(long, env = "HKIT_SETUP_APP")]
    pub(crate) app: Option<String>,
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
        /// Worker run directory whose trace.otlp.json spans are merged (repeatable).
        #[arg(long)]
        worker_run: Vec<PathBuf>,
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
    WorkerEnv {
        #[arg(long)]
        spec: Option<String>,
        #[arg(long, value_enum)]
        agent: RunAgent,
        #[arg(long, default_value = ".")]
        worktree: String,
        #[arg(long, default_value = "unknown")]
        model: String,
        #[arg(long, default_value_t = 0)]
        budget_cents: i64,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "")]
        dispatch_id: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum HookHost {
    Auto,
    Standard,
    Claude,
    Codex,
    Antigravity,
    Opencode,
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
pub(crate) enum MiseAction {
    Sync {
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum BaselineAction {
    /// Seed the baseline from the current state (requires PASS).
    Seed,
    /// Check the baseline against current metrics; fail if regression detected.
    Check,
}

#[derive(Subcommand)]
pub(crate) enum AutoresearchAction {
    /// Validate a contract and print its hash; exit 2 when invalid.
    Check { program: PathBuf },
    /// Try each candidate patch in a disposable copy; keep or revert; write the ledger.
    Run {
        program: PathBuf,
        #[arg(long)]
        repo: PathBuf,
        /// Patch files to try; required for `kind: patches`, unused by a model proposer.
        #[arg(long)]
        candidates: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Exit 2 before any iteration unless gates and benches run under Seatbelt.
        #[arg(long)]
        require_isolation: bool,
    },
}

pub(crate) use crate::run::RunAgent;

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
    Contract,
    Cli,
}

impl LayerArg {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Etl => "etl",
            Self::Api => "api",
            Self::Ui => "ui",
            Self::Contract => "contract",
            Self::Cli => "cli",
        }
    }
}

/// Validate `^[a-z][a-z0-9-]*$` (rejects `/`, `..`, empty, leading digit/dash).
pub(crate) fn valid_plugin_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Levenshtein distance over characters, used only for typo suggestions.
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (row[j] + 1)
                .min(above + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// Closest native subcommand within 2 edits (`hkit verfy` keeps clap's suggestion).
///
/// The shared first character avoids false positives that would swallow real
/// plugins: `foo` is 2 edits from `hook` but must still dispatch to `hkit-foo`.
pub(crate) fn suggest_typo(name: &str) -> Option<String> {
    let first = name.chars().next();
    Cli::command()
        .get_subcommands()
        .filter(|sub| sub.get_name().chars().next() == first)
        .filter_map(|sub| {
            let candidate = sub.get_name();
            let distance = edit_distance(name, candidate);
            (distance <= 2).then(|| (distance, candidate.to_string()))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// First executable named `bin` on the process's enhanced PATH.
pub(crate) fn find_in_path(bin: &str) -> Option<PathBuf> {
    crate::enhanced_path()
        .split(':')
        .map(PathBuf::from)
        .map(|dir| dir.join(bin))
        .find(|candidate| candidate.is_file())
}

/// Git root of `cwd`, falling back to `cwd` outside a repository.
pub(crate) fn repo_root(cwd: &Path) -> PathBuf {
    let (ok, out) = crate::run_cmd_unwrapped_in(cwd, "git", &["rev-parse", "--show-toplevel"]);
    if ok {
        let root = out.lines().next().unwrap_or_default().trim();
        if !root.is_empty() {
            return PathBuf::from(root);
        }
    }
    cwd.to_path_buf()
}

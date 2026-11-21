#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod hook;
mod route;
mod verify;

use clap::{Parser, Subcommand, ValueEnum};
use hkit_core::{extract_public_symbols, ModelPool, MAX_FAIL_OUTPUT_BYTES};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

const CLAUDE_SETTINGS_TEMPLATE: &str = include_str!("../../../adapters/claude_settings.json");
const OPENCODE_PLUGIN_TEMPLATE: &str = include_str!("../../../adapters/opencode_plugin.ts");
const PI_EXTENSION_TEMPLATE: &str = include_str!("../../../adapters/pi_extension.ts");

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
        #[arg(long)]
        laya_escalate: bool,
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
pub(crate) enum PoolArg {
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

#[derive(Serialize, Deserialize)]
struct AttachManifest {
    existed_storage_before: bool,
    installed_files: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Hook { phase } => hook::run_hook(phase),
        Commands::Verify {
            diff,
            ratchet,
            update_ratchet,
            layer,
            repo,
        } => verify::run_verify(diff, ratchet, update_ratchet, layer, &repo),
        Commands::Intel { diff, repo, file } => run_intel(diff, &repo, file.as_deref()),
        Commands::Route {
            pool,
            failed_slugs,
            discovered_json,
            repo,
            laya_escalate,
        } => route::run_route(
            pool.into(),
            &failed_slugs,
            discovered_json.as_deref(),
            &repo,
            laya_escalate,
        ),
        Commands::Attach { repo_path } => run_attach(&repo_path),
        Commands::Detach { repo_path } => run_detach(&repo_path),
        Commands::Curate {
            repo,
            escalate_check,
        } => route::run_curate(&repo, escalate_check),
    };
    ExitCode::from(code)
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
            let (_, last_commit) =
                run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD~1..HEAD"]);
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
            lines.push(format!(
                "{}:{} [{}] {}",
                sym.path, sym.line, sym.kind, sym.signature
            ));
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
    println!(
        "attached hkit adapters and .storage/ to {}",
        repo_path.display()
    );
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

pub(crate) fn canonical_repo(repo: &Path) -> PathBuf {
    fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf())
}

pub(crate) fn collect_changed_paths(repo: &Path) -> Vec<String> {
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

pub(crate) fn collect_repo_source_files(repo: &Path) -> Vec<PathBuf> {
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
                    ".git"
                        | "target"
                        | ".storage"
                        | ".venv"
                        | "node_modules"
                        | "__pycache__"
                        | ".claude"
                        | ".opencode"
                        | ".pi"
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

pub(crate) fn enhanced_path() -> String {
    let home = env::var("HOME").unwrap_or_default();
    let existing = env::var("PATH").unwrap_or_default();
    format!("{home}/.cargo/bin:{home}/.opencode/bin:/opt/homebrew/bin:/usr/local/bin:{existing}")
}

pub(crate) fn run_cmd_in(dir: &Path, bin: &str, args: &[&str]) -> (bool, String) {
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

pub(crate) fn git_head_sha(repo: &Path) -> String {
    let (ok, out) = run_cmd_in(repo, "git", &["rev-parse", "HEAD"]);
    let trimmed = out.trim();
    if ok && trimmed.len() >= 7 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        trimmed.to_string()
    } else {
        "0000000".to_string()
    }
}

pub(crate) fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn format_utc_iso(epoch_secs: u64) -> String {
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
        let _ = fs::write(
            dir.join("sample.ts"),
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
        let (ok, log) = verify::check_layers(&dir, LayerArg::Etl);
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

        let code = verify::run_verify(false, false, false, LayerArg::All, &dir);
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
}

//! Verify subcommand: stack detection, language packs, slop ratchet, layers, receipts.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::hook::compute_working_tree_hash;
pub(crate) use crate::layers::{check_layers, find_manifest_dir, LayerInputs};
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, format_utc_iso, git_head_sha,
    now_epoch_secs, run_cmd_in, LayerArg,
};
use hkit_core::{
    analyze_source_complexity, compute_canonical_receipt_hash, count_duplicate_blocks,
    evaluate_slop_ratchet_with_budget, is_stale_tree, validate_language_pack, Decision,
    EvidenceReceipt, HookState, LanguagePack, OutputMode, SlopBudget, SlopMetrics,
    SLOP_METRICS_VERSION,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::verify_rules::{execute_rules, filter_stacks_for_diff, select_verify_rules};
use crate::verify_span::emit_verify_span;

/// All `hkit verify` inputs, threaded as one value to keep the signature compact.
#[derive(Clone)]
pub(crate) struct VerifyOptions {
    pub diff: bool,
    pub ratchet: bool,
    pub update_ratchet: bool,
    pub layer: LayerArg,
    pub layers: LayerInputs,
}

/// A loaded and validated language pack keyed by its `language` field.
#[derive(Debug, Clone)]
pub(crate) struct ActivePack {
    pub language: String,
    pub extensions: HashSet<String>,
    pub verify_commands: Vec<String>,
    pub suppression_markers: Vec<String>,
}

/// Built-in pack fallback used when the repo has no `packs/` directory.
const RUST_PACK: &str = include_str!("../../../packs/rust.json");
const PYTHON_PACK: &str = include_str!("../../../packs/python.json");
const TYPESCRIPT_PACK: &str = include_str!("../../../packs/typescript.json");

/// Load active language packs from `repo/packs/*.json`, falling back to built-ins.
/// Returns `Err` with invalid pack names if any on-disk pack fails validation (fail-closed).
pub(crate) fn load_active_packs(repo: &Path) -> Result<Vec<ActivePack>, Vec<String>> {
    let packs_dir = repo.join("packs");
    let sources: Vec<(String, String)> = if packs_dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&packs_dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                    .collect()
            })
            .unwrap_or_default();
        entries.sort();
        entries
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
                    .to_string();
                fs::read_to_string(&path)
                    .map(|raw| (name.clone(), raw))
                    .map_err(|_| vec![name])
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![
            ("rust.json".to_string(), RUST_PACK.to_string()),
            ("python.json".to_string(), PYTHON_PACK.to_string()),
            ("typescript.json".to_string(), TYPESCRIPT_PACK.to_string()),
        ]
    };
    let mut invalid = Vec::new();
    let mut packs = Vec::new();
    for (name, raw) in sources {
        match serde_json::from_str::<LanguagePack>(&raw) {
            Ok(p) if validate_language_pack(&p).decision == Decision::Allow => {
                packs.push(ActivePack {
                    language: p.language,
                    extensions: p.extensions.into_iter().collect(),
                    verify_commands: p.verify_commands,
                    suppression_markers: p.suppression_markers,
                });
            }
            _ => invalid.push(name),
        }
    }
    if !invalid.is_empty() {
        return Err(invalid);
    }
    Ok(packs)
}

/// Detect stacks from manifest files present at the root or one level down.
pub(crate) fn detect_repo_stacks(repo: &Path) -> Vec<String> {
    let mut stacks = Vec::new();
    if repo.join("Cargo.toml").exists() {
        stacks.push("rust".to_string());
    }
    if find_manifest_dir(repo, "pyproject.toml").is_some() {
        stacks.push("python".to_string());
    }
    if find_manifest_dir(repo, "tsconfig.json").is_some() {
        stacks.push("typescript".to_string());
    }
    stacks
}

/// Check the slop ratchet; returns (ok, log). `enforce == false` never fails.
fn check_slop_ratchet(
    repo: &Path,
    packs: &[ActivePack],
    budget: &SlopBudget,
    enforce: bool,
    update_baseline: bool,
) -> (bool, String) {
    let metrics = collect_slop_metrics(repo, packs);
    let baseline_path = repo.join(".storage/slop-baseline.json");
    let baseline = baseline_path
        .exists()
        .then(|| fs::read_to_string(&baseline_path).ok())
        .flatten()
        .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok());
    let decision = evaluate_slop_ratchet_with_budget(&metrics, baseline.as_ref(), budget);
    // Stale-tree detection: the baseline's scanned sources changed. Regression
    // dominates staleness — a deny is still a deny; a clean stale tree is
    // re-ratified automatically so the baseline never silently ages out.
    let stale_tree = baseline
        .as_ref()
        .is_some_and(|b| is_stale_tree(&b.tree_hash, &metrics.tree_hash));
    let allowed = !enforce || decision.decision == Decision::Allow;
    // Migrate a legacy (pre-v2) baseline once the current metrics pass, so the
    // new structural metrics become the ratified floor going forward. Never
    // rewrite on a deny decision.
    let legacy_migration = decision.decision == Decision::Allow
        && baseline
            .as_ref()
            .is_some_and(|b| b.metrics_version < SLOP_METRICS_VERSION);
    let should_write = baseline.is_none()
        || legacy_migration
        || (stale_tree && decision.decision == Decision::Allow)
        || (update_baseline && (!enforce || decision.decision == Decision::Allow));
    let mut log = String::new();
    if should_write {
        let _ = fs::create_dir_all(repo.join(".storage"));
        if let Ok(json) = serde_json::to_string_pretty(&metrics) {
            let _ = fs::write(&baseline_path, json);
        }
    }
    if stale_tree && decision.decision == Decision::Allow {
        log.push_str(&format!(
            "\n[HG-RATCHET-REBASE] scanned sources changed (tree {}…); baseline re-ratified (no metric regressed).",
            &metrics.tree_hash[..16.min(metrics.tree_hash.len())]
        ));
    }
    if allowed {
        return (true, log);
    }
    log.push_str(&format!(
        "\n[{}] {} (hint: {})\n",
        decision.rule_id,
        decision.reason,
        decision.remediation.unwrap_or_default()
    ));
    (false, log)
}

/// Slop ratchet scope: product and harness sources only (crates, data-ml/src,
/// adapters, src, harness). Tests and Bronze-adjacent trees are out of scope.
pub(crate) fn is_slop_scan_path(repo: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(repo) else {
        return false;
    };
    let mut comps = rel.components();
    let Some(first) = comps.next().and_then(|c| c.as_os_str().to_str()) else {
        return false;
    };
    match first {
        "crates" | "adapters" | "src" => true,
        "data-ml" => comps.next().and_then(|c| c.as_os_str().to_str()) == Some("src"),
        "harness" => comps.next().and_then(|c| c.as_os_str().to_str()) == Some("scripts"),
        _ => false,
    }
}

/// Collect slop metrics, counting suppression markers defined by active packs.
pub(crate) fn collect_slop_metrics(repo: &Path, packs: &[ActivePack]) -> SlopMetrics {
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
    let mut max_function_lines = 0u32;
    let mut max_nesting_depth = 0u32;
    let mut sources: Vec<(String, String)> = Vec::new();
    for path in collect_repo_source_files(repo) {
        if !is_slop_scan_path(repo, &path) {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let line_count = src.lines().count() as u32;
        if line_count > max_file_lines {
            max_file_lines = line_count;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let dot_ext = format!(".{ext}");
        let markers: Vec<&str> = packs
            .iter()
            .filter(|p| p.extensions.contains(dot_ext.as_str()))
            .flat_map(|p| p.suppression_markers.iter().map(String::as_str))
            .collect();
        for line in src.lines() {
            let t = line.trim();
            if is_suppression(t, ext, &markers) {
                suppression_count += 1;
            }
        }
        // Both pure analyzers consume the same in-memory source; no second read.
        let complexity = analyze_source_complexity(&path.to_string_lossy(), &src);
        max_function_lines = max_function_lines.max(complexity.max_function_lines);
        max_nesting_depth = max_nesting_depth.max(complexity.max_nesting_depth);
        sources.push((path.to_string_lossy().into_owned(), src));
    }
    let duplicate_blocks = count_duplicate_blocks(&sources, DUPLICATE_BLOCK_MIN_LINES);
    // Tree hash over exactly the scanned sources (path + content), so a baseline
    // is stale iff the scanned tree changed — independent of git HEAD state.
    let mut hasher = blake3::Hasher::new();
    sources.sort();
    for (path, src) in &sources {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        hasher.update(src.as_bytes());
        hasher.update(b"\0");
    }
    let tree_hash = hasher.finalize().to_hex().to_string();
    SlopMetrics {
        claude_md_lines,
        suppression_count,
        max_file_lines,
        crate_count,
        max_function_lines,
        max_nesting_depth,
        duplicate_blocks,
        metrics_version: SLOP_METRICS_VERSION,
        tree_hash,
    }
}

/// Minimum number of consecutive normalized lines that form a duplicate block.
const DUPLICATE_BLOCK_MIN_LINES: usize = 8;

fn is_suppression(t: &str, ext: &str, markers: &[&str]) -> bool {
    // Python: skip quoted-string false positives and require a comment marker.
    if ext == "py" && (t.contains("\"# ") || t.contains("'# ")) {
        return false;
    }
    markers.iter().any(|m| {
        if ext == "py" {
            t.contains(m)
        } else {
            t.starts_with(m)
        }
    }) || (ext == "rs" && (t.starts_with("#[allow(") || t.starts_with("#![allow(")))
}

/// Run a whitespace-split shell command string in `dir`, returning per-command outcome.
fn run_command_string(dir: &Path, command: &str) -> (bool, String) {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let Some((bin, args)) = parts.split_first() else {
        return (false, "empty command\n".to_string());
    };
    run_cmd_in(dir, bin, args)
}

/// Sum `X passed / Y failed` windows in one line.
fn count_line(line: &str, failed_word: &str) -> (u64, u64) {
    let cleaned = line.replace([',', ';'], " ");
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    let mut counts = (0u64, 0u64);
    for win in parts.windows(2) {
        if let Ok(n) = win[0].parse::<u64>() {
            if win[1] == "passed" {
                counts.0 += n;
            } else if win[1] == failed_word || matches!(win[1], "failed" | "error" | "errors") {
                counts.1 += n;
            }
        }
    }
    counts
}

/// Count `X passed / Y failed` test results; cargo emits one line per crate,
/// falling back to pytest-style summaries (scanned bottom-up).
pub(crate) fn count_test_outcomes(output: &str, failed_word: &str) -> (u64, u64) {
    let mut passed = 0u64;
    let mut failed = 0u64;
    for line in output.lines().filter(|l| l.contains("test result:")) {
        let (p, f) = count_line(line, failed_word);
        passed += p;
        failed += f;
    }
    if passed == 0 && failed == 0 {
        for line in output.lines().rev() {
            let (p, f) = count_line(line, failed_word);
            if p > 0 || f > 0 {
                return (p, f);
            }
        }
    }
    (passed, failed)
}

/// Reset session hook-state fields on a PASS, preserving `total_denies`.
fn reset_hook_state_on_pass(repo: &Path) {
    let path = repo.join(".storage/hook_state.json");
    if !path.exists() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(state) = serde_json::from_str::<HookState>(&raw) else {
        return;
    };
    let state = HookState {
        total_denies: state.total_denies,
        ..HookState::default()
    };
    if let Ok(json) = serde_json::to_string_pretty(&state) {
        let _ = fs::write(&path, json);
    }
}

/// Main verify entry point carrying the full CLI option set (default `Normal` output).
#[cfg(test)]
pub(crate) fn run_verify_with(options: VerifyOptions, repo: &Path) -> u8 {
    run_verify_with_mode(options, repo, OutputMode::Normal)
}

/// Verify entry point parameterized by `OutputMode`.
pub(crate) fn run_verify_with_mode(options: VerifyOptions, repo: &Path, mode: OutputMode) -> u8 {
    let VerifyOptions {
        diff: diff_only,
        ratchet,
        update_ratchet,
        layer,
        layers,
    } = options;
    let repo_abs = canonical_repo(repo);
    let harness_cfg = match crate::config::load_harness_config(&repo_abs) {
        Ok(cfg) => cfg,
        Err(err) => {
            crate::output::emit_early_fail(mode, "HG-CONFIG-INVALID", &err);
            return 1;
        }
    };
    let packs = match load_active_packs(&repo_abs) {
        Ok(p) => p,
        Err(invalid) => {
            let msg = format!("invalid packs: {}", invalid.join(", "));
            crate::output::emit_early_fail(mode, "HG-PACK-INVALID", &msg);
            return 1;
        }
    };
    let configured_or_detected = harness_cfg
        .as_ref()
        .and_then(|c| c.stacks.clone())
        .unwrap_or_else(|| detect_repo_stacks(&repo_abs));
    let mut stacks = configured_or_detected.clone();
    // Path-scoped rules can run even when no stack manifest is present.
    let rule_cmds: Vec<&str> = harness_cfg.as_ref().map_or_else(Vec::new, |c| {
        let changed = if diff_only {
            collect_changed_paths(&repo_abs)
        } else {
            Vec::new()
        };
        select_verify_rules(&c.verify_rules, &changed, diff_only)
    });
    if stacks.is_empty() && rule_cmds.is_empty() {
        let msg = format!("no manifest in {}", repo_abs.display());
        crate::output::emit_early_fail(mode, "no-stack", &msg);
        return 1;
    }
    if diff_only {
        stacks = filter_stacks_for_diff(&repo_abs, &stacks);
        if stacks.is_empty() && rule_cmds.is_empty() {
            let msg = format!("no stack changed in {}", repo_abs.display());
            crate::output::emit_early_fail(mode, "no-stack", &msg);
            return 1;
        }
    }
    // A schema requires >=1 stack; rules-only runs still report the detected set.
    let stacks_checked = if stacks.is_empty() {
        configured_or_detected
    } else {
        stacks.clone()
    };
    let mut all_ok = true;
    let mut total_passed: u64 = 0;
    let mut total_failed: u64 = 0;
    let mut logs = String::new();
    let mut cmds_ran: Vec<String> = Vec::new();
    let pack_by_language: HashMap<&str, &ActivePack> =
        packs.iter().map(|p| (p.language.as_str(), p)).collect();

    for stack in &stacks {
        let Some(pack) = pack_by_language.get(stack.as_str()) else {
            continue;
        };
        let work_dir = match stack.as_str() {
            "python" => find_manifest_dir(&repo_abs, "pyproject.toml"),
            "typescript" => find_manifest_dir(&repo_abs, "tsconfig.json"),
            _ => None,
        }
        .unwrap_or_else(|| repo_abs.clone());
        let override_cmds = harness_cfg
            .as_ref()
            .and_then(|c| c.verify_commands.for_stack(stack));
        let commands = override_cmds.unwrap_or(&pack.verify_commands);
        let format_cmd = match stack.as_str() {
            "rust" => Some("cargo fmt --all -- --check"),
            "python" => Some("uv run ruff format --check ."),
            _ => None,
        };
        let needs_fmt = override_cmds.is_none()
            && !commands
                .iter()
                .any(|c| c.contains("fmt") || c.contains("format"));
        if let Some(fc) = format_cmd.filter(|_| needs_fmt) {
            cmds_ran.push(fc.to_string());
            let (ok, out) = run_command_string(&work_dir, fc);
            logs.push_str(&out);
            all_ok &= ok;
        }
        for command in commands {
            cmds_ran.push(command.clone());
            let (ok, out) = run_command_string(&work_dir, command);
            logs.push_str(&out);
            let (p, f) = count_test_outcomes(&out, "failed");
            total_passed += p;
            total_failed += f;
            if !ok {
                all_ok = false;
                if p == 0 && f == 0 {
                    total_failed += 1;
                }
            } else if stack == "typescript" && p == 0 && f == 0 {
                total_passed += 1;
            }
        }
    }

    let remaining: Vec<&str> = rule_cmds
        .iter()
        .copied()
        .filter(|c| !cmds_ran.iter().any(|r| r == c))
        .collect();
    if !remaining.is_empty() {
        let rule_run = execute_rules(&repo_abs, &remaining, |out| {
            count_test_outcomes(out, "failed")
        });
        cmds_ran.extend(rule_run.commands.iter().cloned());
        logs.push_str(&rule_run.logs);
        total_passed += rule_run.passed;
        total_failed += rule_run.failed;
        if !rule_run.ok {
            all_ok = false;
        }
    }

    let slop_budget = harness_cfg
        .as_ref()
        .map(|c| c.slop_budget.clone())
        .unwrap_or_default();
    let (ratchet_ok, ratchet_log) = check_slop_ratchet(
        &repo_abs,
        &packs,
        &slop_budget,
        ratchet || update_ratchet,
        update_ratchet,
    );
    if !ratchet_log.is_empty() {
        logs.push_str(&ratchet_log);
    }
    all_ok &= ratchet_ok;
    let ratchet_status = if !(ratchet || update_ratchet) {
        "SKIPPED"
    } else if ratchet_ok {
        "PASS"
    } else {
        "FAIL"
    };
    let (layers_ok, layer_log) = check_layers(&repo_abs, layer, &layers);
    logs.push_str(&layer_log);
    all_ok &= layers_ok;
    let tests_run = total_passed + total_failed;
    let passed = all_ok && tests_run > 0 && total_failed == 0;
    let verdict = if passed { "PASS" } else { "FAIL" };
    let git_sha = git_head_sha(&repo_abs);
    let tree_hash = compute_working_tree_hash(&repo_abs);
    let epoch_secs = now_epoch_secs();
    let timestamp_utc = format_utc_iso(epoch_secs);
    let receipt_id = format!("rcpt-{epoch_secs}-{}", &git_sha[..git_sha.len().min(7)]);
    let command = format!(
        "hkit verify{} --layer {} ({})",
        if diff_only { " --diff" } else { "" },
        layer.as_str(),
        cmds_ran.join("; ")
    );
    let summary = format!(
        "verdict={verdict}, stacks={}, layer={}, ratchet={ratchet_status}, tests_run={tests_run}, passed={total_passed}, failed={total_failed}",
        stacks.join("+"),
        layer.as_str()
    );
    let mut receipt = EvidenceReceipt {
        receipt_id,
        git_sha,
        working_tree_hash: tree_hash,
        receipt_hash: String::new(),
        verdict: verdict.to_string(),
        tests_run,
        tests_passed: total_passed,
        tests_failed: total_failed,
        stacks_checked,
        layers_checked: vec![layer.as_str().to_string()],
        ratchet_status: ratchet_status.to_string(),
        timestamp_utc,
        epoch_secs,
        command,
        summary,
    };
    receipt.receipt_hash = compute_canonical_receipt_hash(&receipt);
    let receipt_hash = receipt.receipt_hash.clone();
    let receipts_dir = repo_abs.join(".storage/receipts");
    if let Err(e) = fs::create_dir_all(&receipts_dir) {
        eprintln!("failed to create receipts dir: {e}");
        return 1;
    }
    let receipt_path = receipts_dir.join("latest.json");
    let Ok(json) = serde_json::to_string_pretty(&receipt) else {
        eprintln!("failed to serialize receipt");
        return 1;
    };
    if let Err(e) = fs::write(&receipt_path, json) {
        eprintln!("failed to write receipt: {e}");
        return 1;
    }
    if let (Ok(line), Ok(mut file)) = (
        serde_json::to_string(&receipt),
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(receipts_dir.join("history.jsonl")),
    ) {
        let _ = writeln!(file, "{line}");
    }
    emit_verify_span(
        verdict,
        tests_run as i64,
        total_passed as i64,
        total_failed as i64,
        &receipt_hash,
    );
    crate::output::emit_verify_result(&repo_abs, mode, passed, &logs, &receipt_hash);
    if passed {
        reset_hook_state_on_pass(&repo_abs);
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayerArg;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-verify-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn ratchet_options() -> VerifyOptions {
        VerifyOptions {
            diff: false,
            ratchet: true,
            update_ratchet: false,
            layer: LayerArg::All,
            layers: LayerInputs::default(),
        }
    }

    #[test]
    fn test_slop_scan_scope_excludes_tests_and_bronze_adjacent_trees() {
        let repo = Path::new("/repo");
        let inside = [
            "crates/hkit-cli/src/main.rs",
            "data-ml/src/hkit_data/medallion.py",
            "adapters/pi_extension.ts",
            "src/copilot/app.py",
            "harness/scripts/orchestrate.py",
        ];
        let outside = [
            "tests/unit/test_routing.py",
            "tests/integration/test_focused_workspace.py",
            "data-ml/tests/test_medallion.py",
            "harness/tests/test_orchestrate.py",
            "docs/reports/findings.md",
            "harness/eval.py",
        ];
        for p in inside {
            assert!(
                is_slop_scan_path(repo, &repo.join(p)),
                "expected in-scope: {p}"
            );
        }
        for p in outside {
            assert!(
                !is_slop_scan_path(repo, &repo.join(p)),
                "expected out-of-scope: {p}"
            );
        }
    }

    #[test]
    fn test_ratchet_baseline_migration_and_second_run_denies_regression() {
        let dir = temp_dir("ratchet");
        // Pack emits one synthetic passing test and self-identifies as formatting
        // so the CLI skips an unrelated `cargo fmt` check in this temp repo.
        let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::write(dir.join("packs/rust.json"), pack);
        let _ = fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='0.1.0'\n",
        );
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");

        assert_eq!(
            run_verify_with(ratchet_options(), &dir),
            0,
            "first run must establish a passing v2 baseline"
        );
        let raw = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default();
        let baseline: SlopMetrics = serde_json::from_str(&raw).unwrap_or_default();
        assert_eq!(baseline.metrics_version, SLOP_METRICS_VERSION);
        let baseline_function_lines = baseline.max_function_lines;

        // Plant a function far larger than the ratified baseline.
        let mut giant = String::from("fn giant() {\n");
        for _ in 0..(baseline_function_lines + 60) {
            giant.push_str("    let value = 1;\n");
        }
        giant.push_str("}\n");
        let _ = fs::write(dir.join("src/main.rs"), giant);
        assert_eq!(
            run_verify_with(ratchet_options(), &dir),
            1,
            "second run with a giant function must exit 1 (fail-closed)"
        );
        let receipt: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(receipt["verdict"], "FAIL");
        assert_eq!(receipt["ratchet_status"], "FAIL");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ratchet_stale_tree_rebases_without_regression_and_denies_with_regression() {
        let dir = temp_dir("ratchet-rebase");
        let pack = r##"{"language":"rust","extensions":[".rs"],"verify_commands":["echo fmt ok","echo 1 passed"],"symbol_prefixes":["fn "],"suppression_markers":["#[allow("]}"##;
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::write(dir.join("packs/rust.json"), pack);
        let _ = fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='0.1.0'\n",
        );
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");
        assert_eq!(run_verify_with(ratchet_options(), &dir), 0);
        let original: SlopMetrics = serde_json::from_str(
            &fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default(),
        )
        .unwrap_or_default();
        assert!(!original.tree_hash.is_empty());

        // Stale tree, no metric regression (new file shorter than the max file):
        // the baseline must re-ratify automatically instead of silently aging.
        let _ = fs::write(dir.join("src/lib.rs"), "fn helper() {\n    let y = 2;\n}\n");
        assert_eq!(
            run_verify_with(ratchet_options(), &dir),
            0,
            "stale tree without regression must rebase (exit 0)"
        );
        let rebased: SlopMetrics = serde_json::from_str(
            &fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_ne!(rebased.tree_hash, original.tree_hash);

        // Regression dominates staleness: exceed the baseline file-lines budget.
        let mut giant = String::from("fn giant() {\n");
        for _ in 0..(rebased.max_file_lines + 60) {
            giant.push_str("    let value = 1;\n");
        }
        giant.push_str("}\n");
        let _ = fs::write(dir.join("src/main.rs"), giant);
        assert_eq!(
            run_verify_with(ratchet_options(), &dir),
            1,
            "stale tree WITH regression must still deny (fail-closed)"
        );
        let raw = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap_or_default();
        let denied: SlopMetrics = serde_json::from_str(&raw).unwrap_or_default();
        assert_eq!(denied.max_file_lines, rebased.max_file_lines);
        assert_eq!(denied.tree_hash, rebased.tree_hash);
        assert_eq!(
            run_verify_with(ratchet_options(), &dir),
            1,
            "deny must persist on rerun"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

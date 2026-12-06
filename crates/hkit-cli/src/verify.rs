//! Verify subcommand: stack detection, language packs, slop ratchet, layers, receipts.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::ast::count_comment_slop;
use crate::hook::compute_working_tree_hash;
pub(crate) use crate::layers::{check_layers, find_manifest_dir, LayerInputs};
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, format_utc_iso, git_head_sha,
    now_epoch_secs, run_cmd_in, LayerArg,
};
use hkit_core::{
    analyze_source_complexity, compute_canonical_receipt_hash, count_duplicate_blocks,
    evaluate_instruction_files, evaluate_slop_ratchet_with_budget, is_scope_changed, is_stale_tree,
    is_test_path, validate_language_pack, Decision, EvidenceReceipt, HookState, LanguagePack,
    OutcomeCounting, OutputMode, SlopBudget, SlopMetrics, SLOP_METRICS_VERSION,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::verify_rules::{
    changed_paths_with_branch_commits, execute_rules, filter_stacks_for_diff, select_verify_rules,
};
use crate::verify_span::emit_verify_span;

/// All `hkit verify` inputs, threaded as one value to keep the signature compact.
#[derive(Clone)]
pub(crate) struct VerifyOptions {
    pub diff: bool,
    pub force: bool,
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
    pub red_assertion_markers: Vec<String>,
    pub manifests: Vec<String>,
    pub format_commands: Vec<String>,
    pub work_dir_manifests: Vec<String>,
    pub outcome_counting: OutcomeCounting,
}

/// Slop scan roots used when `harness.yaml` declares none.
const BUILTIN_SLOP_ROOTS: &[&str] = &[
    "adapters",
    "crates",
    "data-ml/src",
    "harness/scripts",
    "src",
];

/// Built-in pack fallback used when the repo has no `packs/` directory.
const RUST_PACK: &str = include_str!("../../../packs/rust.json");
const PYTHON_PACK: &str = include_str!("../../../packs/python.json");
const TYPESCRIPT_PACK: &str = include_str!("../../../packs/typescript.json");

/// Load built-in packs, then overlay `repo/packs/*.json` by language (repo wins).
/// Returns `Err` with invalid pack names if any pack fails validation (fail-closed).
pub(crate) fn load_active_packs(repo: &Path) -> Result<Vec<ActivePack>, Vec<String>> {
    let mut sources: Vec<(String, String, bool)> = [
        ("rust.json", RUST_PACK, false),
        ("python.json", PYTHON_PACK, false),
        ("typescript.json", TYPESCRIPT_PACK, false),
    ]
    .into_iter()
    .map(|(n, raw, repo)| (n.to_string(), raw.to_string(), repo))
    .collect();
    if let Ok(read_dir) = fs::read_dir(repo.join("packs")) {
        let mut entries: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        entries.sort();
        for path in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
            let raw = fs::read_to_string(&path).map_err(|_| vec![name.to_string()])?;
            sources.push((name.to_string(), raw, true));
        }
    }
    let mut invalid = Vec::new();
    let mut repo_languages = HashSet::new();
    let mut packs: Vec<ActivePack> = Vec::new();
    for (name, raw, is_repo) in sources {
        match serde_json::from_str::<LanguagePack>(&raw) {
            Ok(p) if validate_language_pack(&p).decision == Decision::Allow => {
                if is_repo && !repo_languages.insert(p.language.clone()) {
                    return Err(vec![name]);
                }
                let active = ActivePack {
                    language: p.language,
                    extensions: p.extensions.into_iter().collect(),
                    verify_commands: p.verify_commands,
                    suppression_markers: p.suppression_markers,
                    red_assertion_markers: p.red_assertion_markers,
                    manifests: p.manifests,
                    format_commands: p.format_commands,
                    work_dir_manifests: p.work_dir_manifests,
                    outcome_counting: p.outcome_counting,
                };
                match packs.iter_mut().find(|x| x.language == active.language) {
                    Some(slot) => *slot = active,
                    None => packs.push(active),
                }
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
    let agents_text = fs::read_to_string(repo.join("AGENTS.md")).ok();
    let claude_text = fs::read_to_string(repo.join("CLAUDE.md")).ok();
    let mut log = String::new();
    // A symlinked CLAUDE.md is the same file, not a drifted copy.
    let guard_claude = if fs::canonicalize(repo.join("AGENTS.md")).ok()
        == fs::canonicalize(repo.join("CLAUDE.md")).ok()
    {
        None
    } else {
        claude_text.as_deref()
    };
    if let Some(drift) = evaluate_instruction_files(agents_text.as_deref(), guard_claude) {
        log.push_str(&format!(
            "\n[{}] {} (hint: {})\n",
            drift.rule_id,
            drift.reason,
            drift.remediation.unwrap_or_default()
        ));
        if enforce {
            return (false, log);
        }
    }
    let baseline_path = repo.join(".storage/slop-baseline.json");
    let baseline = baseline_path
        .exists()
        .then(|| fs::read_to_string(&baseline_path).ok())
        .flatten()
        .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok());
    let decision = evaluate_slop_ratchet_with_budget(&metrics, baseline.as_ref(), budget);
    let scope_changed = is_scope_changed(baseline.as_ref(), &metrics);
    // A scope change re-ratifies only when no hard cap denied; a hard-cap deny
    // still leaves the old baseline untouched.
    let rebase = scope_changed && decision.decision == Decision::Allow;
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
        || rebase
        || (stale_tree && decision.decision == Decision::Allow)
        || (update_baseline && (!enforce || decision.decision == Decision::Allow));
    if should_write {
        let _ = fs::create_dir_all(repo.join(".storage"));
        if let Ok(json) = serde_json::to_string_pretty(&metrics) {
            let _ = fs::write(&baseline_path, json);
        }
    }
    if rebase {
        log.push_str("\n[HG-RATCHET-REBASE] slop scan scope changed; baseline re-ratified\n");
    } else if stale_tree && decision.decision == Decision::Allow {
        log.push_str(&format!(
            "\n[HG-RATCHET-REBASE] scanned sources changed (tree {}…); baseline re-ratified (no metric regressed).",
            &metrics.tree_hash[..16.min(metrics.tree_hash.len())]
        ));
    }
    if allowed {
        return (true, log);
    }
    let suffix = if decision.rule_id == "HG-RATCHET-CLAUDE-MD" {
        let a = agents_text.as_deref().map_or(0, |s| s.lines().count()) as u32;
        format!(
            " (largest: {})",
            if a >= metrics.claude_md_lines {
                "AGENTS.md"
            } else {
                "CLAUDE.md"
            }
        )
    } else {
        String::new()
    };
    log.push_str(&format!(
        "\n[{}] {} (hint: {}){}\n",
        decision.rule_id,
        decision.reason,
        decision.remediation.unwrap_or_default(),
        suffix
    ));
    (false, log)
}

/// Slop ratchet scope: built-in product/harness sources or configured roots; tests are excluded.
pub(crate) fn is_slop_scan_path(repo: &Path, path: &Path, roots: &[String]) -> bool {
    let Ok(rel) = path.strip_prefix(repo) else {
        return false;
    };
    if is_test_path(&rel.to_string_lossy()) {
        return false;
    }
    let effective: Vec<&str> = if roots.is_empty() {
        BUILTIN_SLOP_ROOTS.to_vec()
    } else {
        roots.iter().map(String::as_str).collect()
    };
    effective
        .iter()
        .any(|r| !r.is_empty() && rel.starts_with(*r))
}

/// Deterministic hash of the effective roots plus the active packs' extensions,
/// so a scope change can be told apart from a real metric regression.
fn compute_scope_hash(roots: &[String], packs: &[ActivePack]) -> String {
    let mut items: Vec<String> = if roots.is_empty() {
        BUILTIN_SLOP_ROOTS
            .iter()
            .map(|r| (*r).to_string())
            .collect()
    } else {
        roots.to_vec()
    };
    for pack in packs {
        items.extend(pack.extensions.iter().cloned());
    }
    items.sort();
    items.dedup();
    let mut hasher = blake3::Hasher::new();
    for item in items {
        hasher.update(item.as_bytes());
        hasher.update(b"\0");
    }
    hasher.finalize().to_hex().to_string()
}

/// Collect slop metrics, counting suppression markers defined by active packs.
pub(crate) fn collect_slop_metrics(repo: &Path, packs: &[ActivePack]) -> SlopMetrics {
    let roots = match crate::config::load_harness_config(repo) {
        Ok(Some(cfg)) => cfg.slop_budget.scan_roots,
        _ => Vec::new(),
    };
    let claude_md_lines = ["AGENTS.md", "CLAUDE.md"]
        .iter()
        .filter_map(|name| fs::read_to_string(repo.join(name)).ok())
        .map(|s| s.lines().count() as u32)
        .max()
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
    let mut comment_slop = 0u32;
    let mut max_function_lines = 0u32;
    let mut max_nesting_depth = 0u32;
    let mut sources: Vec<(String, String)> = Vec::new();
    for path in collect_repo_source_files(repo) {
        if !is_slop_scan_path(repo, &path, &roots) {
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
        let rel = path.strip_prefix(repo).unwrap_or(&path);
        comment_slop += count_comment_slop(&rel.to_string_lossy(), &src);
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
        comment_slop,
        tree_hash,
        scope_hash: compute_scope_hash(&roots, packs),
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
    let guard = crate::tests::ENV_LOCK.lock();
    let _guard = guard.unwrap_or_else(|e| e.into_inner());
    run_verify_with_mode(options, repo, OutputMode::Normal)
}

/// Removes the `.rules-running` marker on drop; owned by the outer verify only.
struct RulesRunningGuard(PathBuf);

impl Drop for RulesRunningGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
/// Verify entry point parameterized by `OutputMode`.
pub(crate) fn run_verify_with_mode(options: VerifyOptions, repo: &Path, mode: OutputMode) -> u8 {
    let started_unix_nano = crate::now_nanos();
    let VerifyOptions {
        diff: diff_only,
        force,
        ratchet,
        update_ratchet,
        layer,
        layers,
    } = options;
    let repo_abs = canonical_repo(repo);
    let early = |code: &str, msg: &str| {
        crate::output::emit_early_fail(mode, code, msg);
        1
    };
    let harness_cfg = match crate::config::load_harness_config(&repo_abs) {
        Ok(cfg) => cfg,
        Err(err) => return early("HG-CONFIG-INVALID", &err),
    };
    let packs = match load_active_packs(&repo_abs) {
        Ok(p) => p,
        Err(invalid) => {
            return early(
                "HG-PACK-INVALID",
                &format!("invalid packs: {}", invalid.join(", ")),
            )
        }
    };
    // SPEC-H44:AC-2 — a declared stack with no pack fails before the cache lookup.
    let configured_or_detected =
        match crate::verify_rules::resolve_declared_stacks(harness_cfg.as_ref(), &packs, &repo_abs)
        {
            Ok(stacks) => stacks,
            Err(msg) => return early("HG-PACK-INVALID", &msg),
        };
    // SPEC-H42 T02d: fail before the receipt-cache lookup so a cached PASS cannot serve
    // a tree with Seatbelt-dependent files changed inside a sandboxed agent.
    if crate::verify_rules::nested_verify_changed(
        &changed_paths_with_branch_commits(&repo_abs),
        crate::bronze_os::nested_sandbox(),
    ) {
        crate::output::emit_early_fail(
            mode,
            "HG-BRONZE-OS-NESTED-VERIFY",
            crate::verify_rules::NESTED_VERIFY_MESSAGE,
        );
        return 1;
    }
    // SPEC-H26:AC-5 — a valid PASS for this exact tree needs no rerun. The
    // config and packs above still validate first, so bad inputs fail closed.
    if !force && !update_ratchet {
        if let Some(r) = crate::verify_cache::cached_pass(&repo_abs, layer, diff_only, ratchet) {
            if mode != OutputMode::Json {
                println!(
                    "cached: {} already PASS for this tree (use --force to rerun)",
                    r.receipt_id
                );
            }
            crate::output::emit_verify_result(&repo_abs, mode, true, "", &r.receipt_hash);
            reset_hook_state_on_pass(&repo_abs);
            crate::loop_guard_state::reset_all_write_thrash(&repo_abs);
            return 0;
        }
    }
    let mut stacks = configured_or_detected.clone();
    // Recursion guard: while a verify runs commands it marks the repo, so a nested
    // `hkit verify` (a rule calling `hkit verify`) skips rules. File-based, not
    // env-based, so hooks/tests never inherit the marker.
    let guard_path = repo_abs.join(".storage/verify/.rules-running");
    let nested_verify = guard_path.is_file();
    let _rules_guard = (!nested_verify).then(|| {
        let _ = fs::create_dir_all(guard_path.parent().unwrap_or(&repo_abs));
        let _ = fs::write(&guard_path, std::process::id().to_string());
        RulesRunningGuard(guard_path)
    });
    // Path-scoped rules can run even when no stack manifest is present.
    let rule_cmds: Vec<&str> = if nested_verify {
        Vec::new()
    } else {
        harness_cfg.as_ref().map_or_else(Vec::new, |c| {
            let changed = if diff_only {
                collect_changed_paths(&repo_abs)
            } else {
                Vec::new()
            };
            select_verify_rules(&c.verify_rules, &changed, diff_only)
        })
    };
    // SPEC-H06:AC-6 — contract, and cli with an explicit spec, run without a code stack.
    let stackless_layer = nested_verify
        || layer == LayerArg::Contract
        || (layer == LayerArg::Cli && layers.cli_spec.is_some());
    if !stackless_layer && stacks.is_empty() && rule_cmds.is_empty() {
        let msg = format!("no manifest in {}", repo_abs.display());
        crate::output::emit_early_fail(mode, "no-stack", &msg);
        return 1;
    }
    if diff_only {
        stacks = filter_stacks_for_diff(&repo_abs, &stacks, &packs);
        if !stackless_layer && stacks.is_empty() && rule_cmds.is_empty() {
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
            return early("HG-PACK-INVALID", &format!("unknown stack '{stack}'"));
        };
        let work_dir = pack
            .work_dir_manifests
            .iter()
            .find_map(|m| find_manifest_dir(&repo_abs, m))
            .unwrap_or_else(|| repo_abs.clone());
        let override_cmds = harness_cfg
            .as_ref()
            .and_then(|c| c.verify_commands.get(stack));
        let commands = override_cmds
            .map(Vec::as_slice)
            .unwrap_or(&pack.verify_commands);
        let needs_fmt = override_cmds.is_none()
            && !commands
                .iter()
                .any(|c| c.contains("fmt") || c.contains("format"));
        if needs_fmt {
            for fc in &pack.format_commands {
                cmds_ran.push(fc.clone());
                let (ok, out) = run_command_string(&work_dir, fc);
                logs.push_str(&out);
                all_ok &= ok;
            }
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
            } else if pack.outcome_counting == OutcomeCounting::ExitCode && p == 0 && f == 0 {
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
    // SPEC-H06:AC-6 — these layers have no stack tests to run, so zero is not a failure.
    let passed = all_ok && (stackless_layer || tests_run > 0) && total_failed == 0;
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
        features_profile: Some(crate::loop_guard_state::shadow_state::profile(&repo_abs)),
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
        started_unix_nano,
    );
    crate::output::emit_verify_result(&repo_abs, mode, passed, &logs, &receipt_hash);
    if passed {
        reset_hook_state_on_pass(&repo_abs);
        crate::loop_guard_state::reset_all_write_thrash(&repo_abs);
        0
    } else {
        1
    }
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;

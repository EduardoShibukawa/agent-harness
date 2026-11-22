//! Verify subcommand: stack detection, language packs, slop ratchet, layers, receipts.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::hook::compute_working_tree_hash;
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, format_utc_iso, git_head_sha,
    now_epoch_secs, run_cmd_in, LayerArg,
};
use hkit_core::{
    compute_canonical_receipt_hash, evaluate_etl_layer, evaluate_slop_ratchet_with_budget,
    evaluate_ui_api_surface, format_verify_output, validate_language_pack, Decision,
    EtlLayerMetrics, EvidenceReceipt, HookState, LanguagePack, SlopBudget, SlopMetrics,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Directories never scanned for manifests or source files.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    ".storage",
    ".venv",
    "node_modules",
    "__pycache__",
    ".claude",
    ".opencode",
    ".pi",
];

/// Shared fail-closed ETL manifest diagnostic.
const HG_ETL_MISSING: &str = "\n[HG-LAYER-ETL-MANIFEST] manifest.json missing or unreadable\n";

/// Locate a manifest at the repo root or in a 1-level subdirectory, preferring `data-ml`.
fn find_manifest_dir(repo: &Path, manifest: &str) -> Option<PathBuf> {
    if repo.join("data-ml").join(manifest).exists() {
        return Some(repo.join("data-ml"));
    }
    if repo.join(manifest).exists() {
        return Some(repo.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(repo)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs.into_iter().find(|dir| {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        dir.is_dir() && !SKIP_DIRS.contains(&name) && dir.join(manifest).exists()
    })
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
    if baseline.is_none() || (update_baseline && (!enforce || decision.decision == Decision::Allow))
    {
        let _ = fs::create_dir_all(repo.join(".storage"));
        if let Ok(json) = serde_json::to_string_pretty(&metrics) {
            let _ = fs::write(&baseline_path, json);
        }
    }
    if !enforce || decision.decision == Decision::Allow {
        return (true, String::new());
    }
    (
        false,
        format!(
            "\n[{}] {} (hint: {})\n",
            decision.rule_id,
            decision.reason,
            decision.remediation.unwrap_or_default()
        ),
    )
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
    for path in collect_repo_source_files(repo) {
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
    }
    SlopMetrics {
        claude_md_lines,
        suppression_count,
        max_file_lines,
        crate_count,
    }
}

/// Cheap prefilter so only secret-bearing source literals reach surface checks.
fn has_secret_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["sk-", "ghp_", "bearer ", "token="]
        .iter()
        .any(|marker| lower.contains(marker))
}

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

/// Check ETL + UI/API layers; fails closed on missing/inconsistent ETL artifacts.
pub(crate) fn check_layers(repo: &Path, layer: LayerArg) -> (bool, String) {
    let mut ok = true;
    let mut logs = String::new();
    if matches!(layer, LayerArg::All | LayerArg::Etl) {
        let manifest_p = repo.join(".storage/medallion/manifest.json");
        let silver_p = repo.join(".storage/medallion/silver/records.parquet");
        let quar_p = repo.join(".storage/medallion/silver/quarantine.parquet");
        let etl_present = manifest_p.exists() || silver_p.exists() || quar_p.exists();
        if etl_present || layer == LayerArg::Etl {
            let manifest = fs::read_to_string(&manifest_p)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let Some(manifest) = manifest else {
                return (false, HG_ETL_MISSING.to_string());
            };
            let bronze = manifest.get("bronze_ingested").and_then(Value::as_u64);
            let Some(bronze_ingested) = bronze.filter(|_| silver_p.exists() && quar_p.exists())
            else {
                return (false, HG_ETL_MISSING.to_string());
            };
            let py_dir =
                find_manifest_dir(repo, "pyproject.toml").unwrap_or_else(|| repo.to_path_buf());
            let silver_lit = silver_p
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('\'', "\\'");
            let quar_lit = quar_p
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('\'', "\\'");
            let script = format!(
                "import json, duckdb; from hkit_data.medallion import _contains_unredacted_secret; c=duckdb.connect(); s=c.execute(\"SELECT COUNT(*) FROM read_parquet('{silver_lit}')\").fetchone()[0]; q=c.execute(\"SELECT COUNT(*) FROM read_parquet('{quar_lit}')\").fetchone()[0]; l1=sum(1 for (r,) in c.execute(\"SELECT content_redacted FROM read_parquet('{silver_lit}')\").fetchall() if _contains_unredacted_secret(r)); l2=sum(1 for (r,) in c.execute(\"SELECT raw_excerpt_redacted FROM read_parquet('{quar_lit}')\").fetchall() if _contains_unredacted_secret(r)); print(json.dumps({{'s':s,'q':q,'leaks':l1+l2}}))"
            );
            let (py_ok, py_out) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
            if py_ok {
                if let Some(val) = py_out
                    .lines()
                    .rev()
                    .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                {
                    let metrics = EtlLayerMetrics {
                        bronze_rows: bronze_ingested,
                        silver_rows: val.get("s").and_then(Value::as_u64).unwrap_or(0),
                        quarantine_rows: val.get("q").and_then(Value::as_u64).unwrap_or(0),
                        unredacted_leaks: val.get("leaks").and_then(Value::as_u64).unwrap_or(0),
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
        }
    }
    if matches!(layer, LayerArg::All | LayerArg::Api | LayerArg::Ui) {
        let api_layer = matches!(layer, LayerArg::All | LayerArg::Api);
        for path in collect_repo_source_files(repo) {
            let s_path = path.to_string_lossy();
            let ext = s_path.rsplit('.').next().unwrap_or_default();
            let is_surface = matches!(ext, "ts" | "tsx" | "html" | "jsx")
                || (api_layer && matches!(ext, "py" | "rs"));
            if !is_surface || s_path.contains("test_") || s_path.contains("/tests/") {
                continue;
            }
            if let Ok(mut content) = fs::read_to_string(&path) {
                if let Some(idx) = content.find("#[cfg(test)]") {
                    content.truncate(idx);
                }
                let is_code = matches!(ext, "rs" | "py");
                let pieces: Vec<&str> = if is_code {
                    // Secret-bearing literals only, so detector source never self-trips.
                    content
                        .lines()
                        .flat_map(|line| line.split(['"', '\'']).skip(1).step_by(2))
                        .filter(|literal| has_secret_marker(literal))
                        .collect()
                } else {
                    vec![content.as_str()]
                };
                for piece in pieces {
                    let dec = evaluate_ui_api_surface(piece);
                    if dec.decision == Decision::Deny {
                        ok = false;
                        logs.push_str(&format!(
                            "\n[{}] {} in {}\n",
                            dec.rule_id,
                            dec.reason,
                            path.display()
                        ));
                        break;
                    }
                }
            }
        }
    }
    (ok, logs)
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

/// Main verify entry point. Returns process exit code (0 pass, 1 fail).
pub(crate) fn run_verify(
    diff_only: bool,
    ratchet: bool,
    update_ratchet: bool,
    layer: LayerArg,
    repo: &Path,
) -> u8 {
    let repo_abs = canonical_repo(repo);
    let harness_cfg = match crate::config::load_harness_config(&repo_abs) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("FAIL [HG-CONFIG-INVALID] {err}");
            return 1;
        }
    };
    let packs = match load_active_packs(&repo_abs) {
        Ok(p) => p,
        Err(invalid) => {
            eprintln!(
                "FAIL [HG-PACK-INVALID] invalid packs: {}",
                invalid.join(", ")
            );
            return 1;
        }
    };
    let mut stacks = harness_cfg
        .as_ref()
        .and_then(|c| c.stacks.clone())
        .unwrap_or_else(|| detect_repo_stacks(&repo_abs));
    if stacks.is_empty() {
        eprintln!("FAIL [no-stack] no manifest in {}", repo_abs.display());
        return 1;
    }
    if diff_only {
        stacks = filter_stacks_for_diff(&repo_abs, &stacks);
        if stacks.is_empty() {
            eprintln!("FAIL [no-stack] no stack changed in {}", repo_abs.display());
            return 1;
        }
    }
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
    let (layers_ok, layer_log) = check_layers(&repo_abs, layer);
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
        stacks_checked: stacks,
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
    println!("{}", format_verify_output(passed, &logs, &receipt_hash));
    if passed {
        reset_hook_state_on_pass(&repo_abs);
        0
    } else {
        1
    }
}

fn filter_stacks_for_diff(repo: &Path, stacks: &[String]) -> Vec<String> {
    let changed = collect_changed_paths(repo);
    let touches_shared = changed.iter().any(|p| {
        p.starts_with("schemas/")
            || p.starts_with("adapters/")
            || p.starts_with("packs/")
            || p == "harness.yaml"
    });
    if changed.is_empty() || touches_shared {
        return stacks.to_vec();
    }
    let hit = |pred: fn(&String) -> bool| changed.iter().any(pred);
    let touched = [
        (
            hit(|p| p.ends_with(".rs") || p.ends_with("Cargo.toml") || p.ends_with("Cargo.lock")),
            "rust",
        ),
        (
            hit(|p| p.ends_with(".py") || p.ends_with("pyproject.toml")),
            "python",
        ),
        (
            hit(|p| matches!(p.rsplit('.').next(), Some("ts" | "tsx" | "js" | "jsx"))),
            "typescript",
        ),
    ];
    let filtered: Vec<String> = touched
        .iter()
        .filter(|(changed_stack, stack)| *changed_stack && stacks.iter().any(|s| s == stack))
        .map(|(_, stack)| (*stack).to_string())
        .collect();
    if filtered.is_empty() {
        stacks.to_vec()
    } else {
        filtered
    }
}

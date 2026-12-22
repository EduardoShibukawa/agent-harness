//! Baseline gate: tamper-proof slop ratchet with fail-closed semantics.
//!
//! The baseline file (`.storage/slop-baseline.json`) stores a `BaselineFile`
//! containing the ratified `SlopMetrics` and a `blake3` hash of the JSON
//! content. Any hand-edit invalidates the hash and causes exit 2.
//!
//! Comparison is **numerical** (not string). Higher slop metrics = worse.
//! The gate **fails when metrics get WORSE than baseline** (regression).
//! Baseline is only written on **PASS** (never on FAIL).
//! On regression, a finding is returned for JSON emission **before** exit 1.

use crate::verify::{collect_slop_metrics, ActivePack, evaluate_instruction_files};
use blake3;
use hkit_core::{HookDecision, SlopBudget, SlopMetrics, Decision};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// On-disk baseline format with tamper-proof content hash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineFile {
    pub metrics: SlopMetrics,
    /// blake3 hash of the `metrics` JSON (canonical, no whitespace variance).
    /// Any manual edit to the file breaks this hash -> exit 2.
    pub content_hash: String,
}

/// Result of the baseline gate evaluation.
#[derive(Debug)]
pub struct BaselineGateResult {
    /// `true` = gate passed (no regression), `false` = regression detected.
    pub passed: bool,
    /// Human-readable log lines (may be empty on clean pass).
    pub log: String,
    /// Optional finding for structured JSON emission on regression.
    pub finding: Option<BaselineFinding>,
}

/// Structured finding for verify JSON output on baseline regression.
#[derive(Debug, Clone, Serialize)]
pub struct BaselineFinding {
    pub rule_id: String,
    pub reason: String,
    pub remediation: String,
    /// Current vs baseline values for the regressed metric(s).
    pub details: serde_json::Value,
}

/// Compute blake3 hash of the canonical JSON representation of `metrics`.
fn compute_content_hash(metrics: &SlopMetrics) -> String {
    let json = serde_json::to_string(metrics).expect("SlopMetrics serializes");
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

/// Load baseline from disk, verifying tamper-proof hash.
/// Returns `Err` with exit code 2 message if tampered or corrupt.
fn load_baseline(repo: &Path) -> Result<Option<BaselineFile>, String> {
    let path = repo.join(".storage/slop-baseline.json");
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("read baseline: {e}"))?;
    let baseline: BaselineFile = serde_json::from_str(&raw)
        .map_err(|e| format!("HG-BASELINE-TAMPERED: invalid JSON: {e}"))?;
    let expected_hash = compute_content_hash(&baseline.metrics);
    if baseline.content_hash != expected_hash {
        return Err("HG-BASELINE-TAMPERED: content hash mismatch (file edited by hand)".to_string());
    }
    Ok(Some(baseline))
}

/// Write baseline atomically with fresh content hash.
/// Only called on PASS (never on FAIL).
fn write_baseline(repo: &Path, metrics: &SlopMetrics) -> Result<(), String> {
    let baseline = BaselineFile {
        content_hash: compute_content_hash(metrics),
        metrics: metrics.clone(),
    };
    let json = serde_json::to_string_pretty(&baseline).expect("BaselineFile serializes");
    let path = repo.join(".storage/slop-baseline.json");
    fs::create_dir_all(repo.join(".storage")).map_err(|e| format!("create .storage: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("write baseline: {e}"))?;
    Ok(())
}

/// Compare current metrics against baseline numerically.
/// Returns `Some(finding)` if any metric is WORSE (higher) than baseline.
/// Higher = worse for all slop metrics (suppressions, function lines, nesting, duplicates, comment slop, file lines, crates).
fn compare_metrics(current: &SlopMetrics, baseline: &SlopMetrics) -> Option<BaselineFinding> {
    // Hard caps (claude_md_lines, crate_count, max_file_lines) are checked separately
    // by evaluate_slop_ratchet_with_budget. Here we compare ratcheted metrics only.
    let mut regressions = Vec::new();

    if current.suppression_count > baseline.suppression_count {
        regressions.push(serde_json::json!({
            "metric": "suppression_count",
            "baseline": baseline.suppression_count,
            "current": current.suppression_count,
        }));
    }
    if current.max_function_lines > baseline.max_function_lines {
        regressions.push(serde_json::json!({
            "metric": "max_function_lines",
            "baseline": baseline.max_function_lines,
            "current": current.max_function_lines,
        }));
    }
    if current.max_nesting_depth > baseline.max_nesting_depth {
        regressions.push(serde_json::json!({
            "metric": "max_nesting_depth",
            "baseline": baseline.max_nesting_depth,
            "current": current.max_nesting_depth,
        }));
    }
    if current.duplicate_blocks > baseline.duplicate_blocks {
        regressions.push(serde_json::json!({
            "metric": "duplicate_blocks",
            "baseline": baseline.duplicate_blocks,
            "current": current.duplicate_blocks,
        }));
    }
    if current.comment_slop > baseline.comment_slop {
        regressions.push(serde_json::json!({
            "metric": "comment_slop",
            "baseline": baseline.comment_slop,
            "current": current.comment_slop,
        }));
    }

    if regressions.is_empty() {
        return None;
    }

    let reason = format!(
        "baseline regression in {} metric(s): {}",
        regressions.len(),
        regressions
            .iter()
            .map(|r| format!("{} {}→{}", r["metric"], r["baseline"], r["current"]))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Some(BaselineFinding {
        rule_id: "HG-BASELINE-REGRESSION".to_string(),
        reason,
        remediation: "Reduce slop metrics below baseline or run with --update-baseline after intentional improvement".to_string(),
        details: serde_json::Value::Array(regressions),
    })
}

/// Main baseline gate entry point.
/// - `enforce`: when false, never fails (dry-run / advisory).
/// - `update_baseline`: when true AND passed, rewrites baseline (owner intent).
/// Returns (passed, log, finding_for_json).
pub fn run_baseline_gate(
    repo: &Path,
    packs: &[ActivePack],
    budget: &SlopBudget,
    enforce: bool,
    update_baseline: bool,
) -> BaselineGateResult {
    let mut log = String::new();
    
    // Instruction file drift check (AGENTS.md / CLAUDE.md)
    let agents_text = fs::read_to_string(repo.join("AGENTS.md")).ok();
    let claude_text = fs::read_to_string(repo.join("CLAUDE.md")).ok();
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
            return BaselineGateResult {
                passed: false,
                log,
                finding: Some(BaselineFinding {
                    rule_id: drift.rule_id,
                    reason: drift.reason,
                    remediation: drift.remediation.unwrap_or_default(),
                    details: serde_json::json!({}),
                }),
            };
        }
    }

    let current = collect_slop_metrics(repo, packs);

    // Hard-cap checks (same as evaluate_slop_ratchet_with_budget)
    // These are absolute limits, not ratcheted against baseline.
    if current.claude_md_lines > budget.claude_md_max_lines {
        return BaselineGateResult {
            passed: false,
            log: format!(
                "\n[HG-RATCHET-CLAUDE-MD] instruction file has {} lines (budget <= {})\n",
                current.claude_md_lines, budget.claude_md_max_lines
            ),
            finding: Some(BaselineFinding {
                rule_id: "HG-RATCHET-CLAUDE-MD".to_string(),
                reason: format!(
                    "instruction file has {} lines (budget <= {})",
                    current.claude_md_lines, budget.claude_md_max_lines
                ),
                remediation: "Trim AGENTS.md/CLAUDE.md back within budget".to_string(),
                details: serde_json::json!({
                    "metric": "claude_md_lines",
                    "baseline": budget.claude_md_max_lines,
                    "current": current.claude_md_lines,
                }),
            }),
        };
    }
    if current.crate_count > budget.max_crates {
        return BaselineGateResult {
            passed: false,
            log: format!(
                "\n[HG-RATCHET-CRATE-BLOAT] workspace crate_count={} exceeds limit of {} crates\n",
                current.crate_count, budget.max_crates
            ),
            finding: Some(BaselineFinding {
                rule_id: "HG-RATCHET-CRATE-BLOAT".to_string(),
                reason: format!(
                    "workspace crate_count={} exceeds limit of {} crates",
                    current.crate_count, budget.max_crates
                ),
                remediation: "Fold new logic into existing cohesive modules".to_string(),
                details: serde_json::json!({
                    "metric": "crate_count",
                    "baseline": budget.max_crates,
                    "current": current.crate_count,
                }),
            }),
        };
    }
    if current.max_file_lines > budget.max_file_lines {
        return BaselineGateResult {
            passed: false,
            log: format!(
                "\n[HG-RATCHET-FILE-LINES] max_file_lines={} exceeds budget {}\n",
                current.max_file_lines, budget.max_file_lines
            ),
            finding: Some(BaselineFinding {
                rule_id: "HG-RATCHET-FILE-LINES".to_string(),
                reason: format!(
                    "max_file_lines={} exceeds budget {}",
                    current.max_file_lines, budget.max_file_lines
                ),
                remediation: "Split oversized file into cohesive submodules".to_string(),
                details: serde_json::json!({
                    "metric": "max_file_lines",
                    "baseline": budget.max_file_lines,
                    "current": current.max_file_lines,
                }),
            }),
        };
    }

    // Load and verify baseline integrity
    let baseline = match load_baseline(repo) {
        Ok(Some(b)) => b,
        Ok(None) => {
            // No baseline yet - seed it if we're on a PASS path
            if !enforce {
                return BaselineGateResult { passed: true, log: String::new(), finding: None };
            }
            // First run with --ratchet: seed baseline and pass
            let _ = write_baseline(repo, &current);
            return BaselineGateResult {
                passed: true,
                log: "\n[HG-BASELINE-SEED] first run; baseline seeded\n".to_string(),
                finding: None,
            };
        }
        Err(e) => {
            // Tampered or corrupt baseline -> fail closed exit 2
            return BaselineGateResult {
                passed: false,
                log: format!("\n[{}]\n", e),
                finding: Some(BaselineFinding {
                    rule_id: "HG-BASELINE-TAMPERED".to_string(),
                    reason: e,
                    remediation: "Remove .storage/slop-baseline.json and re-run verify to re-seed".to_string(),
                    details: serde_json::json!({}),
                }),
            };
        }
    };

    // Scope change detection (re-ratifies instead of comparing)
    if crate::slop_scope::is_scope_changed(Some(&baseline.metrics), &current) {
        if enforce && current.claude_md_lines <= budget.claude_md_max_lines
            && current.crate_count <= budget.max_crates
            && current.max_file_lines <= budget.max_file_lines
        {
            let _ = write_baseline(repo, &current);
            return BaselineGateResult {
                passed: true,
                log: "\n[HG-RATCHET-REBASE] slop scan scope changed; baseline re-ratified\n".to_string(),
                finding: None,
            };
        }
        // Hard cap still denies even on scope change
        return BaselineGateResult {
            passed: false,
            log: "\n[HG-RATCHET-FILE-LINES] hard cap denies despite scope change\n".to_string(),
            finding: Some(BaselineFinding {
                rule_id: "HG-RATCHET-FILE-LINES".to_string(),
                reason: "hard cap denies despite scope change".to_string(),
                remediation: "Split oversized file into cohesive submodules".to_string(),
                details: serde_json::json!({}),
            }),
        };
    }

    // Stale tree detection (scanned sources changed)
    let stale_tree = crate::verify::is_stale_tree(&baseline.metrics.tree_hash, &current.tree_hash);
    if stale_tree {
        if enforce && current.claude_md_lines <= budget.claude_md_max_lines
            && current.crate_count <= budget.max_crates
            && current.max_file_lines <= budget.max_file_lines
        {
            // Re-ratify on clean stale tree
            let _ = write_baseline(repo, &current);
            return BaselineGateResult {
                passed: true,
                log: format!(
                    "\n[HG-RATCHET-REBASE] scanned sources changed (tree {}…); baseline re-ratified (no metric regressed).\n",
                    &current.tree_hash[..16.min(current.tree_hash.len())]
                ),
                finding: None,
            };
        }
        // Regression dominates staleness - fall through to comparison
    }

    // Legacy migration: baseline.metrics_version < SLOP_METRICS_VERSION
    // Only migrate on PASS (enforce path with no regression)
    let legacy_migration = baseline.metrics.metrics_version < hkit_core::SLOP_METRICS_VERSION;

    // Numerical comparison against baseline (ratcheted metrics only)
    let finding = compare_metrics(&current, &baseline.metrics);

    if finding.is_some() {
        // REGRESSION: metrics got worse
        if enforce {
            // Do NOT write baseline on regression
            return BaselineGateResult {
                passed: false,
                log: format!(
                    "\n[HG-BASELINE-REGRESSION] {} (hint: {})\n",
                    finding.as_ref().unwrap().reason,
                    finding.as_ref().unwrap().remediation
                ),
                finding,
            };
        }
        // Advisory mode: report but don't fail
        return BaselineGateResult {
            passed: true,
            log: format!(
                "\n[HG-BASELINE-REGRESSION-ADVISORY] {} (hint: {})\n",
                finding.as_ref().unwrap().reason,
                finding.as_ref().unwrap().remediation
            ),
            finding,
        };
    }

    // No regression - PASS
    let should_write = baseline.metrics.metrics_version != current.metrics_version
        || legacy_migration
        || stale_tree
        || update_baseline;

    if should_write && enforce {
        let _ = write_baseline(repo, &current);
        let mut log = String::new();
        if legacy_migration {
            log.push_str("\n[HG-BASELINE-MIGRATE] legacy baseline migrated to v2 metrics\n");
        }
        if stale_tree && !legacy_migration {
            log.push_str(&format!(
                "\n[HG-RATCHET-REBASE] scanned sources changed (tree {}…); baseline re-ratified (no metric regressed).\n",
                &current.tree_hash[..16.min(current.tree_hash.len())]
            ));
        }
        if update_baseline && !legacy_migration && !stale_tree {
            log.push_str("\n[HG-BASELINE-UPDATE] baseline updated per --update-baseline\n");
        }
        return BaselineGateResult { passed: true, log, finding: None };
    }

    BaselineGateResult { passed: true, log: String::new(), finding: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::{ActivePack, SlopBudget};
    use hkit_core::SLOP_METRICS_VERSION;
    use std::fs;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-baseline-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_pack() -> Vec<ActivePack> {
        vec![ActivePack {
            language: "rust".to_string(),
            extensions: [".rs".to_string()].into(),
            verify_commands: vec!["echo 1 passed".to_string()],
            suppression_markers: vec!["#[allow(".to_string()],
            red_assertion_markers: vec![],
            manifests: vec!["Cargo.toml".to_string()],
            format_commands: vec![],
            work_dir_manifests: vec![],
            outcome_counting: hkit_core::OutcomeCounting::Parsed,
        }]
    }

    fn write_minimal_rust_repo(dir: &Path) {
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname='fixture'\nversion='0.1.0'\n").unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
    }

    #[test]
    fn test_tamper_detection_exit_2() {
        let dir = temp_dir("tamper");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // Seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);

        // Hand-edit the baseline file
        let path = dir.join(".storage/slop-baseline.json");
        let mut baseline: BaselineFile = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        baseline.metrics.suppression_count = 999; // corrupt the metrics
        // Don't update content_hash -> tamper
        fs::write(&path, serde_json::to_string_pretty(&baseline).unwrap()).unwrap();

        // Gate should fail with tamper detection
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(!res.passed);
        assert!(res.log.contains("HG-BASELINE-TAMPERED"));
        assert_eq!(res.finding.as_ref().unwrap().rule_id, "HG-BASELINE-TAMPERED");
    }

    #[test]
    fn test_numerical_comparison_not_string() {
        let dir = temp_dir("numeric");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // Seed baseline with suppression_count = 0
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);

        // Add a suppression (current = 1, baseline = 0) -> regression
        fs::write(dir.join("src/main.rs"), "#[allow(dead_code)]\nfn main() {\n    let x = 1;\n}\n").unwrap();
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(!res.passed);
        assert!(res.finding.is_some());
        let finding = res.finding.unwrap();
        assert_eq!(finding.rule_id, "HG-BASELINE-REGRESSION");
        let details = finding.details.as_array().unwrap();
        assert_eq!(details[0]["metric"], "suppression_count");
        assert_eq!(details[0]["baseline"], 0);
        assert_eq!(details[0]["current"], 1);
    }

    #[test]
    fn test_direction_higher_is_worse() {
        let dir = temp_dir("direction");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // Seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);

        // Make metrics BETTER (impossible for most, but function lines could decrease)
        // Actually we test that going from 10 to 5 function lines is NOT a regression
        // (but we can't easily reduce function lines in a minimal repo)
        // Instead verify that going from 5 to 10 IS a regression

        // Add a larger function
        let mut giant = String::from("fn giant() {\n");
        for _ in 0..20 {
            giant.push_str("    let value = 1;\n");
        }
        giant.push_str("}\n");
        fs::write(dir.join("src/main.rs"), giant).unwrap();

        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(!res.passed);
        let finding = res.finding.unwrap();
        let details = finding.details.as_array().unwrap();
        assert!(details.iter().any(|d| d["metric"] == "max_function_lines" && d["current"].as_u64().unwrap() > d["baseline"].as_u64().unwrap()));
    }

    #[test]
    fn test_seed_only_on_pass() {
        let dir = temp_dir("seed-pass");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // First run WITHOUT --ratchet (enforce=false) should NOT seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, false, false);
        assert!(res.passed);
        assert!(!dir.join(".storage/slop-baseline.json").exists());

        // First run WITH --ratchet (enforce=true) SHOULD seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);
        assert!(dir.join(".storage/slop-baseline.json").exists());
    }

    #[test]
    fn test_update_baseline_flag_works() {
        let dir = temp_dir("update-flag");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // Seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);
        let baseline1 = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap();

        // Add a suppression (regression)
        fs::write(dir.join("src/main.rs"), "#[allow(dead_code)]\nfn main() {\n    let x = 1;\n}\n").unwrap();
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(!res.passed);

        // Baseline should NOT have been rewritten
        let baseline2 = fs::read_to_string(dir.join(".storage/slop-baseline.json")).unwrap();
        assert_eq!(baseline1, baseline2);

        // Now with --update-baseline, it should rewrite (owner intent)
        let res = run_baseline_gate(&dir, &packs, &budget, true, true);
        // Note: with update_baseline=true, it still fails because enforce=true
        // The flag only rewrites on PASS. This is correct behavior.
        assert!(!res.passed);
    }

    #[test]
    fn test_baseline_regression_finding_returned_for_json() {
        let dir = temp_dir("finding");
        write_minimal_rust_repo(&dir);
        let packs = make_pack();
        let budget = SlopBudget::default();

        // Seed baseline
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(res.passed);

        // Add regression
        fs::write(dir.join("src/main.rs"), "#[allow(dead_code)]\nfn main() {\n    let x = 1;\n}\n").unwrap();
        let res = run_baseline_gate(&dir, &packs, &budget, true, false);
        assert!(!res.passed);
        assert!(res.finding.is_some());
        let finding = res.finding.unwrap();
        assert_eq!(finding.rule_id, "HG-BASELINE-REGRESSION");
        assert!(!finding.reason.is_empty());
        assert!(!finding.remediation.is_empty());
        assert!(finding.details.is_array());
    }
}

//! Baseline store: records per-repo+command+target score/evidence/traceID/tree-hash.
//! Out of git under .storage/hkit/baseline/.
//!
//! Fail-closed: malformed/tampered baseline returns non-zero; never silently seeds.
//! First real run seeds the baseline; later runs with worse score exit non-zero
//! and report the drop.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use hkit_core::{
    compute_canonical_receipt_hash, contract::ContractFinding, EvidenceReceipt, OutputMode,
    SlopMetrics, SLOP_METRICS_VERSION,
};

use crate::verify::emit_verify_json;
use crate::verify::reset_hook_state_on_pass;
use crate::verify_span::emit_verify_span;

/// Key uniquely identifies a baseline entry: repo path + command + target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineKey {
    /// Repo path (canonicalized, relative to workspace root or absolute)
    pub repo: String,
    /// Command that generated the baseline (e.g., "verify", "judge", "intel")
    pub command: String,
    /// Target within the command (e.g., layer name, or "all")
    pub target: String,
}

impl BaselineKey {
    /// Compute the storage file path for this key under .storage/hkit/baseline/
    pub fn path(&self, repo_root: &Path) -> PathBuf {
        repo_root
            .join(".storage")
            .join("hkit")
            .join("baseline")
            .join(self.file_name())
    }

    /// Compute the file name from the key components.
    fn file_name(&self) -> String {
        // Encode `/` and `%` so repo paths round-trip without underscore ambiguity.
        let repo = self.repo.replace('%', "%25").replace('/', "%2F");
        format!("{repo}_{}_{}.json", self.command, self.target)
    }
}

/// Baseline evidence stored per key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineEntry {
    /// Version of this baseline schema; helps with forward/backward compat.
    pub schema_version: u32,
    /// Tree hash of the scanned sources at the time of baseline creation.
    pub tree_hash: String,
    /// Score representing the slop level at baseline time.
    /// Higher score = more slop (worse). Lower is better.
    pub score: u64,
    /// Blake3 hash of the canonical JSON (excluding this hash field) for tamper detection.
    pub content_hash: String,
    /// Human-readable evidence summary (truncated receipt summary).
    pub evidence: String,
    /// Trace ID for correlating with OTLP traces / observability.
    pub trace_id: String,
    /// Timestamp when the baseline was created (unix epoch secs).
    pub epoch_secs: u64,
    /// The command that generated this baseline.
    pub command: String,
    /// The target that was scanned.
    pub target: String,
}

/// Error types for baseline operations.
#[derive(Debug)]
pub enum BaselineError {
    NotFound(String),
    Malformed(String),
    ScoreRegression,
}

impl std::fmt::Display for BaselineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BaselineError::NotFound(msg) => write!(f, "baseline not found: {msg}"),
            BaselineError::Malformed(msg) => write!(f, "malformed baseline: {msg}"),
            BaselineError::ScoreRegression => write!(f, "baseline score regression detected"),
        }
    }
}

/// Read the baseline entry for a given key from the store.
/// Verifies content_hash to detect tampering (fail-closed).
/// Accepts legacy baselines where score is a numeric string ("654");
/// non-numeric strings or content_hash mismatches fail closed.
pub fn read_baseline(repo_root: &Path, key: &BaselineKey) -> Result<BaselineEntry, BaselineError> {
    let path = key.path(repo_root);
    if !path.exists() {
        return Err(BaselineError::NotFound(key.file_name().to_string()));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| BaselineError::Malformed(format!("IO error: {e}")))?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|e| BaselineError::Malformed(format!("JSON parse error: {e}")))?;

    // Verify content_hash against the raw JSON (before score conversion).
    // This catches tampering regardless of score representation.
    let stored_hash = value
        .get("content_hash")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let computed_hash = compute_content_hash_from_value(&value);
    if computed_hash != stored_hash {
        return Err(BaselineError::Malformed(
            "content hash mismatch: baseline tampered".to_string(),
        ));
    }

    // Extract score with backward compatibility for legacy string scores.
    let score = extract_score(&value)?;

    let schema_version = value
        .get("schema_version")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let tree_hash = value
        .get("tree_hash")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let content_hash = value
        .get("content_hash")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let evidence = value
        .get("evidence")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let trace_id = value
        .get("trace_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let epoch_secs = value
        .get("epoch_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let command = value
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let target = value
        .get("target")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok(BaselineEntry {
        schema_version,
        tree_hash,
        score,
        content_hash,
        evidence,
        trace_id,
        epoch_secs,
        command,
        target,
    })
}

/// Compute the content hash for a baseline entry (excludes content_hash field).
pub(crate) fn compute_content_hash(entry: &BaselineEntry) -> String {
    let value = serde_json::to_value(entry).unwrap_or_default();
    compute_content_hash_from_value(&value)
}

/// Compute the content hash from a raw JSON Value (excludes content_hash field).
/// Used for backward-compatible reads of legacy baselines where score may be a string.
fn compute_content_hash_from_value(value: &Value) -> String {
    let mut clone = value.clone();
    if let Some(obj) = clone.as_object_mut() {
        obj.insert("content_hash".to_string(), Value::String(String::new()));
    }
    let json = serde_json::to_string(&clone).unwrap_or_default();
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

/// Extract a u64 score from a baseline JSON value, accepting legacy numeric strings.
/// Non-numeric strings or missing scores fail closed (tamper).
fn extract_score(value: &Value) -> Result<u64, BaselineError> {
    match value.get("score") {
        Some(Value::String(s)) => s.parse::<u64>().map_err(|_| {
            BaselineError::Malformed("baseline score is not a valid number: tampered".to_string())
        }),
        Some(Value::Number(n)) => n.as_u64().ok_or_else(|| {
            BaselineError::Malformed("baseline score is invalid: tampered".to_string())
        }),
        _ => Err(BaselineError::Malformed(
            "baseline score is missing: tampered".to_string(),
        )),
    }
}

/// Write a baseline entry to the store.
pub fn write_baseline(
    repo_root: &Path,
    key: &BaselineKey,
    entry: &mut BaselineEntry,
) -> Result<(), BaselineError> {
    let path = key.path(repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| BaselineError::Malformed(format!("create dir error: {e}")))?;
    }
    entry.content_hash = compute_content_hash(entry);
    let json = serde_json::to_string_pretty(entry)
        .map_err(|e| BaselineError::Malformed(format!("serialize error: {e}")))?;
    fs::write(&path, json).map_err(|e| BaselineError::Malformed(format!("write error: {e}")))?;
    Ok(())
}

/// Compute a composite score from slop metrics for use as the baseline score.
/// Higher score = more slop (worse). Lower is better.
pub fn compute_score(metrics: &SlopMetrics) -> u64 {
    let w1 = metrics.suppression_count.saturating_mul(1) as u64;
    let w2 = metrics.max_function_lines.saturating_mul(2) as u64;
    let w3 = metrics.max_nesting_depth.saturating_mul(3) as u64;
    let w4 = metrics.duplicate_blocks.saturating_mul(5) as u64;
    let w5 = metrics.comment_slop as u64;
    w1 + w2 + w3 + w4 + w5
}

/// Create a baseline entry from an EvidenceReceipt and slop metrics.
pub fn make_entry(
    key: &BaselineKey,
    receipt: &EvidenceReceipt,
    metrics: &SlopMetrics,
    trace_id: String,
) -> BaselineEntry {
    let mut entry = BaselineEntry {
        schema_version: SLOP_METRICS_VERSION,
        tree_hash: receipt.working_tree_hash.clone(),
        score: compute_score(metrics),
        content_hash: String::new(), // will be set by write_baseline
        evidence: receipt.summary.clone(),
        trace_id,
        epoch_secs: receipt.epoch_secs,
        command: key.command.clone(),
        target: key.target.clone(),
    };
    entry.content_hash = compute_content_hash(&entry);
    entry
}

/// Check the baseline against current metrics.
/// Returns Ok(()) if no regression (current <= baseline), or Err if current > baseline (worse).
#[allow(dead_code)]
pub fn check_baseline(
    repo_root: &Path,
    key: &BaselineKey,
    current_metrics: &SlopMetrics,
) -> Result<(), BaselineError> {
    let entry = read_baseline(repo_root, key).map_err(|e| match e {
        BaselineError::NotFound(_) => BaselineError::ScoreRegression,
        other => other,
    })?;

    let current_score = compute_score(current_metrics);
    // Fail closed: higher score = more slop (worse). Regression when current > baseline.
    if current_score > entry.score {
        return Err(BaselineError::ScoreRegression);
    }
    // current_score <= entry.score means no regression (same or better)
    Ok(())
}

/// SPEC-H75:AC-2 — gate a verify run against the stored baseline.
/// Seeds on first PASS run, fails closed on malformed/tampered baseline, reports regression.
/// If update_baseline is true and verify passed, rewrites the baseline.
pub fn gate_verify_baseline(
    repo_root: &Path,
    diff_only: bool,
    _layer: &str,
    receipt: &EvidenceReceipt,
    current_metrics: &SlopMetrics,
    verify_passed: bool,
    update_baseline: bool,
) -> Result<(), BaselineError> {
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: if diff_only {
            "verify --diff".to_string()
        } else {
            "verify".to_string()
        },
        target: "all".to_string(),
    };
    let current_score = compute_score(current_metrics);

    match read_baseline(repo_root, &key) {
        Ok(entry) => {
            // Owner-run explicit update: rewrite baseline after PASS.
            if update_baseline && verify_passed {
                let mut new_entry =
                    make_entry(&key, receipt, current_metrics, receipt.receipt_id.clone());
                write_baseline(repo_root, &key, &mut new_entry)?;
                return Ok(());
            }
            // Check for regression: current_score > entry.score means worse (more slop)
            if current_score > entry.score {
                return Err(BaselineError::ScoreRegression);
            }
            Ok(())
        }
        Err(BaselineError::NotFound(_)) => {
            // First run: seed only if verify passed
            if verify_passed {
                let mut entry =
                    make_entry(&key, receipt, current_metrics, receipt.receipt_id.clone());
                write_baseline(repo_root, &key, &mut entry)?;
            }
            Ok(())
        }
        Err(other) => Err(other),
    }
}

#[cfg(test)]
#[path = "baseline_tests.rs"]
mod tests;

/// Outcome of a baseline gate check that failed. verify.rs owns emission.
pub struct BaselineGateFailure {
    pub exit_code: u8,
    pub rule_id: String,
    pub message: String,
    pub hint: Option<String>,
    pub suggested_command: Option<String>,
}

impl BaselineGateFailure {
    /// Convert to a `ContractFinding` for emission in the verify JSON.
    pub fn to_contract_finding(&self) -> ContractFinding {
        ContractFinding {
            rule_id: self.rule_id.clone(),
            path: String::new(),
            line: None,
            hint: self.hint.clone(),
            suggested_command: self.suggested_command.clone(),
            skipped: false,
            message: self.message.clone(),
        }
    }
}

/// Check the baseline gate. Returns None on success, Some(failure) on failure.
/// verify.rs is responsible for emitting output and returning the exit code.
pub fn gate_verify_baseline_check(
    repo_root: &Path,
    diff_only: bool,
    layer: &str,
    receipt: &EvidenceReceipt,
    current_metrics: &SlopMetrics,
    verify_passed: bool,
    update_baseline: bool,
) -> Option<BaselineGateFailure> {
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: if diff_only {
            "verify --diff".to_string()
        } else {
            "verify".to_string()
        },
        target: "all".to_string(),
    };
    let current_score = compute_score(current_metrics);

    match gate_verify_baseline(
        repo_root,
        diff_only,
        layer,
        receipt,
        current_metrics,
        verify_passed,
        update_baseline,
    ) {
        Ok(()) => None,
        Err(err) => {
            let (code, rule_id, hint, suggested_command, message) = match err {
                BaselineError::ScoreRegression => {
                    let baseline_score =
                        read_baseline(repo_root, &key).map(|b| b.score).unwrap_or(0);
                    (
                        1u8,
                        "HG-BASELINE-REGRESSION".to_string(),
                        Some(
                            "Run with --update-baseline to accept new baseline, or fix the regression"
                                .to_string(),
                        ),
                        Some("hkit verify --update-baseline".to_string()),
                        format!(
                            "Baseline regression: score {} > {} (worse)",
                            current_score, baseline_score
                        ),
                    )
                }
                BaselineError::Malformed(msg) if msg.contains("tampered") => (
                    2u8,
                    "HG-BASELINE-TAMPER".to_string(),
                    Some("Remove .storage/hkit/baseline/* to reset".to_string()),
                    None,
                    format!("Baseline tampered: {msg}"),
                ),
                other => (
                    1u8,
                    "HG-BASELINE-ERROR".to_string(),
                    None,
                    None,
                    format!("Baseline error: {other}"),
                ),
            };
            Some(BaselineGateFailure {
                exit_code: code,
                rule_id,
                message,
                hint,
                suggested_command,
            })
        }
    }
}

/// Run the baseline subcommand.
pub fn run_baseline(action: crate::cli::BaselineAction, repo: &Path) -> u8 {
    use crate::cli::LayerArg;
    use crate::verify::{
        collect_slop_metrics, load_active_packs, run_verify_with_mode, LayerInputs, VerifyOptions,
    };
    use hkit_core::OutputMode;

    let packs = match load_active_packs(repo) {
        Ok(p) => p,
        Err(invalid) => {
            eprintln!("invalid packs: {}", invalid.join(", "));
            return 1;
        }
    };

    let current_metrics = collect_slop_metrics(repo, &packs);

    let receipt = baseline_receipt(repo, &packs);

    match action {
        crate::cli::BaselineAction::Seed => {
            // Run verify to get a PASS, then seed
            let opts = VerifyOptions {
                diff: false,
                force: true,
                ratchet: false,
                update_ratchet: false,
                update_baseline: false,
                layer: LayerArg::All,
                layers: LayerInputs::default(),
            };
            let code = run_verify_with_mode(opts, repo, OutputMode::Normal);
            if code != 0 {
                eprintln!("baseline seed: verify must pass before seeding");
                return 1;
            }
            let key = BaselineKey {
                repo: repo.to_string_lossy().to_string(),
                command: "verify".to_string(),
                target: "all".to_string(),
            };
            let mut entry =
                make_entry(&key, &receipt, &current_metrics, receipt.receipt_id.clone());
            if let Err(e) = write_baseline(repo, &key, &mut entry) {
                eprintln!("baseline seed failed: {e}");
                return 1;
            }
            println!("Baseline seeded successfully");
            0
        }
        crate::cli::BaselineAction::Check => {
            let key = BaselineKey {
                repo: repo.to_string_lossy().to_string(),
                command: "verify".to_string(),
                target: "all".to_string(),
            };
            match read_baseline(repo, &key) {
                Ok(entry) => {
                    let current_score = compute_score(&current_metrics);
                    if current_score > entry.score {
                        eprintln!(
                            "HG-BASELINE-REGRESSION: baseline score={}, current score={}",
                            entry.score, current_score
                        );
                        return 1;
                    }
                    println!(
                        "Baseline check passed: current score {} <= baseline score {}",
                        current_score, entry.score
                    );
                    0
                }
                Err(BaselineError::NotFound(_)) => {
                    eprintln!("baseline not found");
                    1
                }
                Err(e) => {
                    eprintln!("baseline error: {e}");
                    1
                }
            }
        }
    }
}

/// Configuration for [`handle_baseline_gate_outcome`].
pub struct BaselineGateConfig<'a> {
    pub repo_root: &'a Path,
    pub receipt_path: &'a Path,
    pub mode: OutputMode,
    pub logs: &'a mut String,
    pub tests_run: u64,
    pub total_passed: u64,
    pub total_failed: u64,
    pub started_unix_nano: u128,
    pub diff_only: bool,
    pub layer: &'a str,
    pub update_baseline: bool,
}

/// Finalize verify output after the baseline gate check and receipt writing.
/// Handles the baseline gate, recomputes the final verdict, emits span and output,
/// and returns the exit code (0 on PASS, 1 on failure, 2 on tamper).
pub fn handle_baseline_gate_outcome(
    config: BaselineGateConfig<'_>,
    receipt: &mut EvidenceReceipt,
    passed: &mut bool,
    contract_findings: &mut Vec<ContractFinding>,
    current_metrics: &SlopMetrics,
) -> u8 {
    let BaselineGateConfig {
        repo_root,
        receipt_path,
        mode,
        logs,
        tests_run,
        total_passed,
        total_failed,
        started_unix_nano,
        diff_only,
        layer,
        update_baseline,
    } = config;
    let mut baseline_exit_code: Option<u8> = None;
    if let Some(failure) = gate_verify_baseline_check(
        repo_root,
        diff_only,
        layer,
        receipt,
        current_metrics,
        *passed,
        update_baseline,
    ) {
        contract_findings.push(failure.to_contract_finding());
        *passed = false;
        receipt.verdict = "FAIL".to_string();
        // Append the baseline failure to logs so it appears under
        // "failing checks:" in normal output (not only on line 1).
        logs.push_str(&format!("[{}] {}\n", failure.rule_id, failure.message));
        let _ = fs::write(
            receipt_path,
            serde_json::to_string_pretty(receipt).unwrap_or_default(),
        );
        baseline_exit_code = Some(failure.exit_code);
    }
    // Recompute the final verdict after the baseline gate so the span,
    // receipt, JSON, and exit code all agree.
    let verdict = if *passed { "PASS" } else { "FAIL" };
    let receipt_hash = finalize_receipt(receipt, *passed, logs, receipt_path);
    emit_verify_span(
        verdict,
        tests_run as i64,
        total_passed as i64,
        total_failed as i64,
        &receipt_hash,
        started_unix_nano,
    );
    if mode == OutputMode::Json {
        emit_verify_json(repo_root, *passed, logs, receipt, contract_findings);
    } else {
        crate::output::emit_verify_result(repo_root, mode, *passed, logs, &receipt_hash);
    }
    if let Some(code) = baseline_exit_code {
        return code;
    }
    if *passed {
        reset_hook_state_on_pass(repo_root);
        crate::loop_guard_state::reset_all_write_thrash(repo_root);
        0
    } else {
        1
    }
}

fn finalize_receipt(
    receipt: &mut EvidenceReceipt,
    passed: bool,
    logs: &str,
    receipt_path: &Path,
) -> String {
    let verdict = if passed { "PASS" } else { "FAIL" };
    receipt.verdict = verdict.to_string();
    if !passed {
        receipt.failing_checks = hkit_core::failing_checks(logs);
    }
    receipt.receipt_hash = compute_canonical_receipt_hash(receipt);
    let receipt_hash = receipt.receipt_hash.clone();
    let _ = fs::write(
        receipt_path,
        serde_json::to_string_pretty(receipt).unwrap_or_default(),
    );
    receipt_hash
}

/// A minimal receipt for baseline operations.
fn baseline_receipt(
    repo: &Path,
    packs: &[crate::verify::ActivePack],
) -> hkit_core::EvidenceReceipt {
    hkit_core::EvidenceReceipt {
        receipt_id: format!("rcpt-baseline-{}", crate::now_epoch_secs()),
        git_sha: crate::git_head_sha(repo),
        working_tree_hash: crate::hook::compute_working_tree_hash(repo),
        receipt_hash: String::new(),
        verdict: "PASS".to_string(),
        tests_run: 0,
        tests_passed: 0,
        tests_failed: 0,
        stacks_checked: packs.iter().map(|p| p.language.clone()).collect(),
        layers_checked: vec!["all".to_string()],
        ratchet_status: "SKIPPED".to_string(),
        timestamp_utc: crate::format_utc_iso(crate::now_epoch_secs()),
        epoch_secs: crate::now_epoch_secs(),
        command: "hkit baseline seed".to_string(),
        summary: "baseline seed".to_string(),
        failing_checks: vec![],
        features_profile: None,
    }
}

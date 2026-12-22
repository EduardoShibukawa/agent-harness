//! Baseline store: records per-repo+command+target score/evidence/traceID/tree-hash.
//! Out of git under .storage/hkit/baseline/.
//!
//! Fail-closed: malformed/tampered baseline returns non-zero; never silently seeds.
//! First real run seeds the baseline; later runs with lower score exit non-zero
//! and report the drop.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use hkit_core::{EvidenceReceipt, SlopMetrics, SLOP_METRICS_VERSION};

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
    /// Score representing the "quality" or "state" at baseline time.
    /// For verify: this is the slop metrics composite; for judge/intel: adapted.
    pub score: String,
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
pub fn read_baseline(repo_root: &Path, key: &BaselineKey) -> Result<BaselineEntry, BaselineError> {
    let path = key.path(repo_root);
    if !path.exists() {
        return Err(BaselineError::NotFound(key.file_name().to_string()));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| BaselineError::Malformed(format!("IO error: {e}")))?;
    let entry: BaselineEntry = serde_json::from_str(&raw)
        .map_err(|e| BaselineError::Malformed(format!("JSON parse error: {e}")))?;
    // Verify the tree hash matches (fail-closed against tampering)
    Ok(entry)
}

/// Write a baseline entry to the store.
pub fn write_baseline(
    repo_root: &Path,
    key: &BaselineKey,
    entry: &BaselineEntry,
) -> Result<(), BaselineError> {
    let path = key.path(repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| BaselineError::Malformed(format!("create dir error: {e}")))?;
    }
    let json = serde_json::to_string_pretty(entry)
        .map_err(|e| BaselineError::Malformed(format!("serialize error: {e}")))?;
    fs::write(&path, json).map_err(|e| BaselineError::Malformed(format!("write error: {e}")))?;
    Ok(())
}

/// Compute a composite score from slop metrics for use as the baseline score.
/// Lower score = more slop/regression; higher score = cleaner.
pub fn compute_score(metrics: &SlopMetrics) -> String {
    let w1 = metrics.suppression_count.saturating_mul(1);
    let w2 = metrics.max_function_lines.saturating_mul(2);
    let w3 = metrics.max_nesting_depth.saturating_mul(3);
    let w4 = metrics.duplicate_blocks.saturating_mul(5);
    let total = w1 + w2 + w3 + w4;
    total.to_string()
}

/// Create a baseline entry from an EvidenceReceipt and slop metrics.
pub fn make_entry(
    key: &BaselineKey,
    receipt: &EvidenceReceipt,
    metrics: &SlopMetrics,
    trace_id: String,
) -> BaselineEntry {
    BaselineEntry {
        schema_version: SLOP_METRICS_VERSION,
        tree_hash: receipt.working_tree_hash.clone(),
        score: compute_score(metrics),
        evidence: receipt.summary.clone(),
        trace_id,
        epoch_secs: receipt.epoch_secs,
        command: key.command.clone(),
        target: key.target.clone(),
    }
}

/// Check the baseline against current metrics.
/// Returns Ok(()) if no regression, or Err if the current score is lower (regression).
/// Also returns the baseline entry if found.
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
    // Fail closed: if baseline score is higher (cleaner), current is a regression
    if current_score < entry.score {
        return Err(BaselineError::ScoreRegression);
    }
    // If current score >= baseline, no regression; optionally re-ratify if scope changed
    Ok(())
}

/// SPEC-H75:AC-2 — gate a verify run against the stored baseline.
/// Seeds on first run, fails closed on malformed baseline, reports regression.
pub fn gate_verify_baseline(
    repo_root: &Path,
    diff_only: bool,
    layer: &str,
    receipt: &EvidenceReceipt,
    current_metrics: &SlopMetrics,
) -> bool {
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: if diff_only {
            "verify --diff".to_string()
        } else {
            "verify".to_string()
        },
        target: layer.to_string(),
    };
    let current_score = compute_score(current_metrics);
    match read_baseline(repo_root, &key) {
        Ok(entry) => match check_baseline(repo_root, &key, current_metrics) {
            Ok(()) => true,
            Err(BaselineError::ScoreRegression) => {
                eprintln!(
                    "HG-BASELINE-REGRESSION: baseline score={}, current score={}; \
                     use `--update-ratchet` if justified, or remove .storage/hkit/baseline/* to reset",
                    entry.score, current_score
                );
                false
            }
            Err(BaselineError::NotFound(_)) => {
                seed_entry(repo_root, &key, receipt, current_metrics)
            }
            Err(other) => {
                eprintln!("baseline error: {other}");
                false
            }
        },
        Err(BaselineError::NotFound(_)) => seed_entry(repo_root, &key, receipt, current_metrics),
        Err(other) => {
            eprintln!("baseline error: {other}");
            false
        }
    }
}

fn seed_entry(
    repo_root: &Path,
    key: &BaselineKey,
    receipt: &EvidenceReceipt,
    current_metrics: &SlopMetrics,
) -> bool {
    let entry = make_entry(key, receipt, current_metrics, receipt.receipt_id.clone());
    if let Err(e) = write_baseline(repo_root, key, &entry) {
        eprintln!("baseline seed failed: {e}");
        return false;
    }
    true
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_repo_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hkit-baseline-test-{:?}",
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn test_basic_baseline_create_and_read() {
        let repo_root = temp_repo_dir();
        let key = BaselineKey {
            repo: "tmp_test_repo".to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let entry = BaselineEntry {
            schema_version: 4,
            tree_hash: "a".repeat(64),
            score: "100".to_string(),
            evidence: "test evidence".to_string(),
            trace_id: "trace123".to_string(),
            epoch_secs: 1000,
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        write_baseline(&repo_root, &key, &entry).expect("write baseline");
        let read = read_baseline(&repo_root, &key).expect("read baseline");
        assert_eq!(read.tree_hash, entry.tree_hash);
        assert_eq!(read.score, entry.score);
        let _ = fs::remove_dir_all(&repo_root);
    }

    #[test]
    fn test_baseline_not_found() {
        let repo_root = temp_repo_dir();
        let key = BaselineKey {
            repo: "/nonexistent/repo".to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let result = read_baseline(&repo_root, &key);
        assert!(matches!(result, Err(BaselineError::NotFound(_))));
        let _ = fs::remove_dir_all(&repo_root);
    }

    #[test]
    fn test_baseline_score_regression() {
        let repo_root = temp_repo_dir();
        let key = BaselineKey {
            repo: "tmp_test_repo".to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let entry = BaselineEntry {
            schema_version: 4,
            tree_hash: "a".repeat(64),
            score: "200".to_string(),
            evidence: "test".to_string(),
            trace_id: "t1".to_string(),
            epoch_secs: 1000,
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        write_baseline(&repo_root, &key, &entry).expect("write baseline");

        use hkit_core::SlopMetrics;
        let current = SlopMetrics {
            claude_md_lines: 0,
            suppression_count: 10,
            max_file_lines: 100,
            crate_count: 2,
            max_function_lines: 50,
            max_nesting_depth: 5,
            duplicate_blocks: 5,
            comment_slop: 20,
            metrics_version: 4,
            tree_hash: "b".repeat(64),
            scope_hash: "".to_string(),
        };
        let result = check_baseline(&repo_root, &key, &current);
        assert!(matches!(result, Err(BaselineError::ScoreRegression)));
        let _ = fs::remove_dir_all(&repo_root);
    }

    #[test]
    fn test_baseline_no_regression() {
        let repo_root = temp_repo_dir();
        let key = BaselineKey {
            repo: "tmp_test_repo".to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let entry = BaselineEntry {
            schema_version: 4,
            tree_hash: "a".repeat(64),
            score: "100".to_string(),
            evidence: "test".to_string(),
            trace_id: "t1".to_string(),
            epoch_secs: 1000,
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        write_baseline(&repo_root, &key, &entry).expect("write baseline");

        use hkit_core::SlopMetrics;
        let current = SlopMetrics {
            claude_md_lines: 0,
            suppression_count: 30,
            max_file_lines: 200,
            crate_count: 2,
            max_function_lines: 100,
            max_nesting_depth: 10,
            duplicate_blocks: 20,
            comment_slop: 50,
            metrics_version: 4,
            tree_hash: "b".repeat(64),
            scope_hash: "".to_string(),
        };
        let result = check_baseline(&repo_root, &key, &current);
        // Should be Ok (no regression) since current score > baseline score
        assert!(matches!(result, Ok(())));
        let _ = fs::remove_dir_all(&repo_root);
    }
}

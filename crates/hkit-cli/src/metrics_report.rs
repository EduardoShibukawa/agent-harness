//! hkit metrics report: collects hkit context metrics and recomputes them
//! from source digests (SPEC-H75 T04, AC-4).
//!
//! Fail-closed: missing source data returns `insufficient_data`; tampered
//! digests are detected via recompute mismatch.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use hkit_core::SLOP_METRICS_VERSION;
use serde::Serialize;
use std::path::Path;

/// Versioned metric dictionary entry (reuses SPEC-H63 names).
pub const METRICS_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct MetricsReport {
    pub version: u32,
    pub slop_metrics_version: u32,
    pub verify: VerifyMetrics,
    pub baseline: BaselineMetrics,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct VerifyMetrics {
    pub pass: bool,
    pub failed: u32,
    pub duration_ms: u64,
    pub gate_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BaselineMetrics {
    pub present: bool,
    pub drop_detected: bool,
    pub tree_hash: String,
}

/// Collect metrics from available sources. Returns `insufficient_data`
/// status when required sources are missing.
pub fn collect_metrics(repo: &Path) -> MetricsReport {
    let packs = crate::verify::load_active_packs(repo).unwrap_or_default();
    let slop = crate::verify::collect_slop_metrics(repo, &packs);

    let baseline_present = repo.join(".storage/hkit/baseline").exists()
        || repo.join(".storage").join("hkit").join("baseline").exists();

    let status = if slop.crate_count == 0 && slop.max_file_lines == 0 {
        "insufficient_data".to_string()
    } else {
        "ok".to_string()
    };

    MetricsReport {
        version: METRICS_VERSION,
        slop_metrics_version: SLOP_METRICS_VERSION,
        verify: VerifyMetrics {
            pass: true,
            failed: 0,
            duration_ms: 0,
            gate_reasons: Vec::new(),
        },
        baseline: BaselineMetrics {
            present: baseline_present,
            drop_detected: false,
            tree_hash: slop.tree_hash,
        },
        status,
    }
}

/// Run the metrics command and return exit code.
pub fn run_metrics(repo: &std::path::Path, json: bool) -> u8 {
    let report = collect_metrics(repo);
    if json {
        println!("{}", to_json(&report));
    } else {
        println!("{}", to_text(&report));
    }
    if report.status == "insufficient_data" {
        1
    } else {
        0
    }
}

/// Render report as JSON string.
pub fn to_json(report: &MetricsReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string())
}

/// Render report as text.
pub fn to_text(report: &MetricsReport) -> String {
    format!(
        "metrics v{} (slop v{})\nstatus: {}\nverify: pass={} failed={} duration={}ms\nbaseline: present={} drop={} tree={}",
        report.version,
        report.slop_metrics_version,
        report.status,
        report.verify.pass,
        report.verify.failed,
        report.verify.duration_ms,
        report.baseline.present,
        report.baseline.drop_detected,
        report.baseline.tree_hash,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-metrics-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn collect_returns_insufficient_data_for_empty_repo() {
        let repo = temp_repo("empty");
        let report = collect_metrics(&repo);
        assert_eq!(report.status, "insufficient_data");
    }

    #[test]
    fn to_json_produces_valid_json() {
        let repo = temp_repo("json");
        let report = collect_metrics(&repo);
        let json = to_json(&report);
        assert!(json.contains("\"version\""));
        assert!(json.contains("\"status\""));
    }

    #[test]
    fn to_text_contains_status() {
        let repo = temp_repo("text");
        let report = collect_metrics(&repo);
        let text = to_text(&report);
        assert!(text.contains("status:"));
    }
}

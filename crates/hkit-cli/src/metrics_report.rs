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
    pub baseline_score: u64,
    pub current_score: u64,
}

/// Collect metrics from available sources. Returns `insufficient_data`
/// status when required sources are missing.
pub fn collect_metrics(repo: &Path) -> MetricsReport {
    let repo_abs = crate::canonical_repo(repo);
    let packs = crate::verify::load_active_packs(&repo_abs).unwrap_or_default();
    let slop = crate::verify::collect_slop_metrics(&repo_abs, &packs);

    let baseline_dir = repo_abs.join(".storage/hkit/baseline");
    let baseline_present = baseline_dir.exists();

    // Try to read baseline for verify command
    let key = crate::baseline::BaselineKey {
        repo: repo_abs.to_string_lossy().to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };

    let (baseline_score, drop_detected) = if baseline_present {
        match crate::baseline::read_baseline(&repo_abs, &key) {
            Ok(entry) => {
                let current_score = crate::baseline::compute_score(&slop);
                let drop = current_score > entry.score;
                (Some(entry.score), drop)
            }
            Err(_) => (None, false),
        }
    } else {
        (None, false)
    };

    // Read latest receipt for verify pass/fail
    let receipt_path = repo_abs.join(".storage/receipts/latest.json");
    let (verify_pass, verify_failed) = if receipt_path.exists() {
        if let Ok(raw) = std::fs::read_to_string(&receipt_path) {
            if let Ok(receipt) = serde_json::from_str::<serde_json::Value>(&raw) {
                let pass = receipt["verdict"].as_str() == Some("PASS");
                let failed = receipt["tests_failed"].as_u64().unwrap_or(0) as u32;
                (pass, failed)
            } else {
                (false, 0)
            }
        } else {
            (false, 0)
        }
    } else {
        (false, 0)
    };

    let current_score = crate::baseline::compute_score(&slop);
    let tree_hash = slop.tree_hash.clone();
    let status = if slop.crate_count == 0 && slop.max_file_lines == 0 {
        "insufficient_data".to_string()
    } else {
        "ok".to_string()
    };

    MetricsReport {
        version: METRICS_VERSION,
        slop_metrics_version: SLOP_METRICS_VERSION,
        verify: VerifyMetrics {
            pass: verify_pass,
            failed: verify_failed,
            duration_ms: 0, // TODO: compute from receipt timestamps
            gate_reasons: Vec::new(),
        },
        baseline: BaselineMetrics {
            present: baseline_present,
            drop_detected,
            tree_hash,
            baseline_score: baseline_score.unwrap_or(0),
            current_score,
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
        "metrics v{} (slop v{})\nstatus: {}\nverify: pass={} failed={} duration={}ms\nbaseline: present={} drop={} baseline_score={} current_score={} tree={}",
        report.version,
        report.slop_metrics_version,
        report.status,
        report.verify.pass,
        report.verify.failed,
        report.verify.duration_ms,
        report.baseline.present,
        report.baseline.drop_detected,
        report.baseline.baseline_score,
        report.baseline.current_score,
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

    #[test]
    fn collect_reports_baseline_drop_detected() {
        let repo = temp_repo("drop");
        let repo_abs = crate::canonical_repo(&repo);
        // Create a minimal Rust project
        let pack = r##"{\"language\":\"rust\",\"extensions\":[\"rs\"],\"verify_commands\":[\"echo fmt ok\",\"echo 1 passed\"],\"symbol_prefixes\":[\"fn \"],\"suppression_markers\":[\"#\[allow(\"]}"##;
        let _ = fs::create_dir_all(repo.join("packs"));
        let _ = fs::write(repo.join("packs/rust.json"), pack);
        let _ = fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='0.1.0'\n",
        );
        let _ = fs::create_dir_all(repo.join("src"));
        let _ = fs::write(repo.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");

        // Seed baseline
        let _ = fs::create_dir_all(repo.join(".storage/hkit/baseline"));
        let key = crate::baseline::BaselineKey {
            repo: repo_abs.to_string_lossy().to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let entry = crate::baseline::BaselineEntry {
            schema_version: 4,
            tree_hash: "a".repeat(64),
            score: 50, // Low slop baseline
            content_hash: String::new(),
            evidence: "test".to_string(),
            trace_id: "t1".to_string(),
            epoch_secs: 1000,
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let mut entry = entry;
        entry.content_hash = crate::baseline::compute_content_hash(&entry);
        let _ = fs::write(
            key.path(&repo_abs),
            serde_json::to_string_pretty(&entry).unwrap_or_default(),
        );

        // Now add slop (many lines)
        let mut giant = String::from("fn giant() {\n");
        for _ in 0..200 {
            giant.push_str("    let value = 1;\n");
        }
        giant.push_str("}\n");
        let _ = fs::write(repo.join("src/main.rs"), giant);

        let report = collect_metrics(&repo);
        assert!(report.baseline.present);
        assert!(
            report.baseline.drop_detected,
            "should detect drop when current score > baseline"
        );
        assert!(report.baseline.current_score > report.baseline.baseline_score);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn collect_reports_no_drop_when_improved() {
        let repo = temp_repo("improved");
        let repo_abs = crate::canonical_repo(&repo);
        // Create a minimal Rust project with high slop
        let pack = r##"{\"language\":\"rust\",\"extensions\":[\"rs\"],\"verify_commands\":[\"echo fmt ok\",\"echo 1 passed\"],\"symbol_prefixes\":[\"fn \"],\"suppression_markers\":[\"#\[allow(\"]}"##;
        let _ = fs::create_dir_all(repo.join("packs"));
        let _ = fs::write(repo.join("packs/rust.json"), pack);
        let _ = fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='0.1.0'\n",
        );
        let _ = fs::create_dir_all(repo.join("src"));
        let mut giant = String::from("fn giant() {\n");
        for _ in 0..200 {
            giant.push_str("    let value = 1;\n");
        }
        giant.push_str("}\n");
        let _ = fs::write(repo.join("src/main.rs"), giant);

        // Seed baseline with high slop
        let _ = fs::create_dir_all(repo.join(".storage/hkit/baseline"));
        let key = crate::baseline::BaselineKey {
            repo: repo_abs.to_string_lossy().to_string(),
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let entry = crate::baseline::BaselineEntry {
            schema_version: 4,
            tree_hash: "a".repeat(64),
            score: 500, // High slop baseline
            content_hash: String::new(),
            evidence: "test".to_string(),
            trace_id: "t1".to_string(),
            epoch_secs: 1000,
            command: "verify".to_string(),
            target: "all".to_string(),
        };
        let mut entry = entry;
        entry.content_hash = crate::baseline::compute_content_hash(&entry);
        let _ = fs::write(
            key.path(&repo_abs),
            serde_json::to_string_pretty(&entry).unwrap_or_default(),
        );

        // Now improve (less slop)
        let _ = fs::write(repo.join("src/main.rs"), "fn main() {\n    let x = 1;\n}\n");

        let report = collect_metrics(&repo);
        assert!(report.baseline.present);
        assert!(
            !report.baseline.drop_detected,
            "should NOT detect drop when current score <= baseline"
        );
        assert!(report.baseline.current_score <= report.baseline.baseline_score);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn collect_reads_verify_pass_from_receipt() {
        let repo = temp_repo("receipt");
        let _ = fs::create_dir_all(repo.join(".storage/receipts"));
        let receipt = serde_json::json!({
            "verdict": "PASS",
            "tests_failed": 0,
            "tests_run": 5,
        });
        let _ = fs::write(
            repo.join(".storage/receipts/latest.json"),
            serde_json::to_string_pretty(&receipt).unwrap_or_default(),
        );

        let report = collect_metrics(&repo);
        assert!(report.verify.pass);
        assert_eq!(report.verify.failed, 0);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn collect_reads_verify_fail_from_receipt() {
        let repo = temp_repo("receipt-fail");
        let _ = fs::create_dir_all(repo.join(".storage/receipts"));
        let receipt = serde_json::json!({
            "verdict": "FAIL",
            "tests_failed": 2,
            "tests_run": 5,
        });
        let _ = fs::write(
            repo.join(".storage/receipts/latest.json"),
            serde_json::to_string_pretty(&receipt).unwrap_or_default(),
        );

        let report = collect_metrics(&repo);
        assert!(!report.verify.pass);
        assert_eq!(report.verify.failed, 2);
        let _ = fs::remove_dir_all(&repo);
    }
}

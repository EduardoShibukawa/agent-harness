#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use super::*;
use serde_json::Value;
use std::path::PathBuf;

fn temp_repo_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hkit-baseline-test-{}-{:?}",
        std::process::id(),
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
        score: 100,
        content_hash: String::new(),
        evidence: "test evidence".to_string(),
        trace_id: "trace123".to_string(),
        epoch_secs: 1000,
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let mut entry = entry;
    write_baseline(&repo_root, &key, &mut entry).expect("write baseline");
    let read = read_baseline(&repo_root, &key).expect("read baseline");
    assert_eq!(read.tree_hash, entry.tree_hash);
    assert_eq!(read.score, entry.score);
    assert!(!read.content_hash.is_empty());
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
fn test_baseline_tamper_detected() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: "tmp_test_repo".to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let entry = BaselineEntry {
        schema_version: 4,
        tree_hash: "a".repeat(64),
        score: 100,
        content_hash: String::new(),
        evidence: "test".to_string(),
        trace_id: "t1".to_string(),
        epoch_secs: 1000,
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let mut entry = entry;
    write_baseline(&repo_root, &key, &mut entry).expect("write baseline");
    let path = key.path(&repo_root);
    // Tamper: change the score in the file directly (pretty JSON uses ": 100")
    let raw = fs::read_to_string(&path).expect("read");
    let tampered = raw.replacen("\"score\": 100", "\"score\": 50", 1);
    assert_ne!(tampered, raw, "test setup must actually tamper file");
    fs::write(&path, tampered).expect("write tampered");
    let result = read_baseline(&repo_root, &key);
    assert!(matches!(result, Err(BaselineError::Malformed(msg)) if msg.contains("tampered")));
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
        score: 100,
        content_hash: String::new(),
        evidence: "test".to_string(),
        trace_id: "t1".to_string(),
        epoch_secs: 1000,
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let mut entry = entry;
    write_baseline(&repo_root, &key, &mut entry).expect("write baseline");

    use hkit_core::SlopMetrics;
    // Current metrics with higher score (worse slop) -> regression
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
    // Baseline with higher score (more slop)
    let entry = BaselineEntry {
        schema_version: 4,
        tree_hash: "a".repeat(64),
        score: 200,
        content_hash: String::new(),
        evidence: "test".to_string(),
        trace_id: "t1".to_string(),
        epoch_secs: 1000,
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let mut entry = entry;
    write_baseline(&repo_root, &key, &mut entry).expect("write baseline");

    use hkit_core::SlopMetrics;
    // Current metrics with lower score (less slop) -> no regression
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
    // Should be Ok (no regression) since current score (100) <= baseline score (200)
    assert!(matches!(result, Ok(())));
    let _ = fs::remove_dir_all(&repo_root);
}

#[test]
fn test_baseline_same_score_no_regression() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: "tmp_test_repo".to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let entry = BaselineEntry {
        schema_version: 4,
        tree_hash: "a".repeat(64),
        score: 100,
        content_hash: String::new(),
        evidence: "test".to_string(),
        trace_id: "t1".to_string(),
        epoch_secs: 1000,
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let mut entry = entry;
    write_baseline(&repo_root, &key, &mut entry).expect("write baseline");

    use hkit_core::SlopMetrics;
    // Current metrics with same score as baseline (100)
    let current = SlopMetrics {
        claude_md_lines: 0,
        suppression_count: 100, // 100*1 = 100
        max_file_lines: 0,
        crate_count: 2,
        max_function_lines: 0,
        max_nesting_depth: 0,
        duplicate_blocks: 0,
        comment_slop: 0,
        metrics_version: 4,
        tree_hash: "b".repeat(64),
        scope_hash: "".to_string(),
    };
    let result = check_baseline(&repo_root, &key, &current);
    // Same score = no regression (not worse)
    assert!(matches!(result, Ok(())));
    let _ = fs::remove_dir_all(&repo_root);
}

#[test]
fn test_gate_verify_baseline_seeds_on_pass_only() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    use hkit_core::{EvidenceReceipt, SlopMetrics};
    let receipt = EvidenceReceipt {
        receipt_id: "rcpt-1".to_string(),
        git_sha: "abc".to_string(),
        working_tree_hash: "tree1".to_string(),
        receipt_hash: "hash1".to_string(),
        verdict: "PASS".to_string(),
        tests_run: 1,
        tests_passed: 1,
        tests_failed: 0,
        stacks_checked: vec!["rust".to_string()],
        layers_checked: vec!["all".to_string()],
        ratchet_status: "PASS".to_string(),
        timestamp_utc: "2024-01-01T00:00:00Z".to_string(),
        epoch_secs: 1000,
        command: "hkit verify".to_string(),
        summary: "test".to_string(),
        failing_checks: vec![],
        features_profile: None,
    };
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
        tree_hash: "tree1".to_string(),
        scope_hash: "".to_string(),
    };
    // FAIL should not seed
    let result = gate_verify_baseline(&repo_root, false, "all", &receipt, &current, false, false);
    assert!(result.is_ok());
    assert!(
        !key.path(&repo_root).exists(),
        "baseline should not be seeded on FAIL"
    );
    // PASS should seed
    let result = gate_verify_baseline(&repo_root, false, "all", &receipt, &current, true, false);
    assert!(result.is_ok());
    assert!(
        key.path(&repo_root).exists(),
        "baseline should be seeded on PASS"
    );
    let _ = fs::remove_dir_all(&repo_root);
}

#[test]
fn test_gate_verify_baseline_update_on_pass() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    use hkit_core::{EvidenceReceipt, SlopMetrics};
    let receipt = EvidenceReceipt {
        receipt_id: "rcpt-1".to_string(),
        git_sha: "abc".to_string(),
        working_tree_hash: "tree1".to_string(),
        receipt_hash: "hash1".to_string(),
        verdict: "PASS".to_string(),
        tests_run: 1,
        tests_passed: 1,
        tests_failed: 0,
        stacks_checked: vec!["rust".to_string()],
        layers_checked: vec!["all".to_string()],
        ratchet_status: "PASS".to_string(),
        timestamp_utc: "2024-01-01T00:00:00Z".to_string(),
        epoch_secs: 1000,
        command: "hkit verify".to_string(),
        summary: "test".to_string(),
        failing_checks: vec![],
        features_profile: None,
    };
    // Seed with higher slop
    let current_high = SlopMetrics {
        claude_md_lines: 0,
        suppression_count: 30,
        max_file_lines: 200,
        crate_count: 2,
        max_function_lines: 100,
        max_nesting_depth: 10,
        duplicate_blocks: 20,
        comment_slop: 50,
        metrics_version: 4,
        tree_hash: "tree1".to_string(),
        scope_hash: "".to_string(),
    };
    let result = gate_verify_baseline(
        &repo_root,
        false,
        "all",
        &receipt,
        &current_high,
        true,
        false,
    );
    assert!(result.is_ok());
    // Now improve (lower slop) and update baseline
    let current_low = SlopMetrics {
        claude_md_lines: 0,
        suppression_count: 5,
        max_file_lines: 50,
        crate_count: 2,
        max_function_lines: 20,
        max_nesting_depth: 3,
        duplicate_blocks: 2,
        comment_slop: 10,
        metrics_version: 4,
        tree_hash: "tree2".to_string(),
        scope_hash: "".to_string(),
    };
    let result = gate_verify_baseline(&repo_root, false, "all", &receipt, &current_low, true, true);
    assert!(result.is_ok());
    // Baseline should now have the lower score
    let entry = read_baseline(&repo_root, &key).expect("read baseline");
    assert!(
        entry.score
            < current_high.suppression_count as u64
                + current_high.max_file_lines as u64 * 2
                + current_high.max_nesting_depth as u64 * 3
                + current_high.duplicate_blocks as u64 * 5
                + current_high.comment_slop as u64
    );
    let _ = fs::remove_dir_all(&repo_root);
}

/// A legacy baseline with score as a numeric string is accepted and migrated
/// to u64 on read. Content hash is verified against the raw JSON.
#[test]
fn test_baseline_legacy_string_score_accepted() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: "tmp_test_repo".to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let tree_hash = "a".repeat(64);

    let mut legacy: Value = serde_json::json!({
        "schema_version": 4,
        "tree_hash": tree_hash,
        "score": "654",
        "content_hash": "",
        "evidence": "legacy",
        "trace_id": "t1",
        "epoch_secs": 1000,
        "command": "verify",
        "target": "all"
    });
    let computed_hash = compute_content_hash_from_value(&legacy);
    legacy["content_hash"] = Value::String(computed_hash);
    let legacy_json = serde_json::to_string_pretty(&legacy).unwrap();
    let path = key.path(&repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).expect("create dir");
    }
    fs::write(&path, legacy_json).expect("write legacy baseline");

    let entry = read_baseline(&repo_root, &key).expect("read legacy baseline");
    assert_eq!(entry.score, 654, "legacy string score should parse as u64");
    assert_eq!(entry.schema_version, 4);
    let _ = fs::remove_dir_all(&repo_root);
}

/// A legacy baseline with a non-numeric string score fails closed (tamper).
#[test]
fn test_baseline_non_numeric_string_score_fails() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: "tmp_test_repo".to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let tree_hash = "a".repeat(64);

    let mut legacy: Value = serde_json::json!({
        "schema_version": 4,
        "tree_hash": tree_hash,
        "score": "not_a_number",
        "content_hash": "",
        "evidence": "legacy",
        "trace_id": "t1",
        "epoch_secs": 1000,
        "command": "verify",
        "target": "all"
    });
    let computed_hash = compute_content_hash_from_value(&legacy);
    legacy["content_hash"] = Value::String(computed_hash);
    let legacy_json = serde_json::to_string_pretty(&legacy).unwrap();
    let path = key.path(&repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).expect("create dir");
    }
    fs::write(&path, legacy_json).expect("write legacy baseline");

    let result = read_baseline(&repo_root, &key);
    assert!(
        matches!(&result, Err(BaselineError::Malformed(msg)) if msg.contains("not a valid number")),
        "non-numeric string score should fail closed: {:?}",
        result
    );
    let _ = fs::remove_dir_all(&repo_root);
}

/// A content hash mismatch on a legacy baseline fails closed (tamper).
#[test]
fn test_baseline_legacy_tamper_detected() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: "tmp_test_repo".to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };
    let tree_hash = "a".repeat(64);

    let mut legacy: Value = serde_json::json!({
        "schema_version": 4,
        "tree_hash": tree_hash,
        "score": "654",
        "content_hash": "",
        "evidence": "legacy",
        "trace_id": "t1",
        "epoch_secs": 1000,
        "command": "verify",
        "target": "all"
    });
    let computed_hash = compute_content_hash_from_value(&legacy);
    legacy["content_hash"] = Value::String(computed_hash);
    legacy["score"] = Value::String("999".to_string());
    let legacy_json = serde_json::to_string_pretty(&legacy).unwrap();
    let path = key.path(&repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).expect("create dir");
    }
    fs::write(&path, legacy_json).expect("write tampered baseline");

    let result = read_baseline(&repo_root, &key);
    assert!(
        matches!(&result, Err(BaselineError::Malformed(msg)) if msg.contains("tampered")),
        "tampered legacy baseline should fail closed: {:?}",
        result
    );
    let _ = fs::remove_dir_all(&repo_root);
}

/// A baseline gate error returns the correct rule_id for failing-checks output.
#[test]
fn test_baseline_gate_error_rule_id() {
    let repo_root = temp_repo_dir();
    let key = BaselineKey {
        repo: repo_root.to_string_lossy().to_string(),
        command: "verify".to_string(),
        target: "all".to_string(),
    };

    // Write a tampered baseline (wrong content hash) so read_baseline fails.
    let legacy_json = r#"{
  "schema_version": 4,
  "tree_hash": "a".repeat(64),
  "score": "654",
  "content_hash": "wrong_hash",
  "evidence": "legacy",
  "trace_id": "t1",
  "epoch_secs": 1000,
  "command": "verify",
  "target": "all"
}"#;
    let path = key.path(&repo_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).expect("create dir");
    }
    fs::write(&path, legacy_json).expect("write tampered baseline");

    use hkit_core::{EvidenceReceipt, SlopMetrics};
    let receipt = EvidenceReceipt {
        receipt_id: "rcpt-1".to_string(),
        git_sha: "abc".to_string(),
        working_tree_hash: "tree1".to_string(),
        receipt_hash: "hash1".to_string(),
        verdict: "PASS".to_string(),
        tests_run: 1,
        tests_passed: 1,
        tests_failed: 0,
        stacks_checked: vec!["rust".to_string()],
        layers_checked: vec!["all".to_string()],
        ratchet_status: "PASS".to_string(),
        timestamp_utc: "2024-01-01T00:00:00Z".to_string(),
        epoch_secs: 1000,
        command: "hkit verify".to_string(),
        summary: "test".to_string(),
        failing_checks: vec![],
        features_profile: None,
    };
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
        tree_hash: "tree1".to_string(),
        scope_hash: "".to_string(),
    };

    let failure =
        gate_verify_baseline_check(&repo_root, false, "all", &receipt, &current, true, false);
    assert!(
        failure.is_some(),
        "tampered baseline should produce a gate failure"
    );
    let failure = failure.unwrap();
    assert_eq!(
        failure.rule_id, "HG-BASELINE-ERROR",
        "tampered baseline should report HG-BASELINE-ERROR"
    );
    let _ = fs::remove_dir_all(&repo_root);
}

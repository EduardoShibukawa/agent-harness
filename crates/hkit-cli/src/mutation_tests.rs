//! Mutation testing tests (moved from mutation.rs).

use super::*;

#[test]
fn parse_outcomes_from_array_and_map() {
    let arr = r#"[{"status":"Caught"},{"status":"Caught"},{"status":"Missed"},{"status":"Timeout"},{"status":"Unviable"}]"#;
    assert_eq!(parse_outcomes(arr), (2, 2));
    let map = r#"{"caught":3,"missed":1,"timeout":1,"unviable":9}"#;
    assert_eq!(parse_outcomes(map), (3, 2));
    assert_eq!(parse_outcomes("not json"), (0, 0));
}

#[test]
fn score_gate_threshold_and_zero() {
    assert!(score_gate(true, 0, 0));
    assert!(score_gate(true, 8, 2));
    assert!(!score_gate(true, 7, 3));
    assert!(score_gate(false, 0, 100));
}

#[test]
fn critical_path_detection() {
    assert!(is_critical("crates/hkit-core/route.rs"));
    assert!(is_critical("crates/hkit-cli/src/hook.rs"));
    assert!(is_critical("data-ml/src/hkit_data/medallion.py"));
    assert!(is_critical("data-ml/src/hkit_data/verify_ui.py"));
    assert!(!is_critical("crates/hkit-cli/src/curate.rs"));
    assert!(!is_critical("data-ml/src/hkit_data/vision_judge.py"));
}

#[test]
fn absent_tool_lookup_is_skipped() {
    let mut absent = |_: &str| None;
    let (mutants, mutmut) = tool_lookup(&mut absent);
    assert!(mutants.is_none() && mutmut.is_none());
    let result = skipped_tool_missing("cargo-mutants");
    assert_eq!(result.status, "SKIPPED_TOOL_MISSING");
    assert_eq!(result.code, 0);
}

//! SPEC-H09 T02: Bronze read-only additions and interpreter hint.

use crate::hooks::evaluate_pre_tool_use;
use crate::{Decision, PreToolInput};

fn bash(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        protected_paths: vec!["data/".into()],
    }
}

#[test]
fn read_only_heads_may_name_protected_paths() {
    // SPEC-H09:AC-1
    for cmd in [
        "cut -d, -f1 data/billing/invoices.csv",
        "tr ',' ';' < data/a.csv",
        "paste data/a.csv data/b.csv",
        "nl data/a.csv",
        "od -c data/a.csv",
        "column -t data/a.csv",
        "comm data/a.csv data/b.csv",
        "cmp data/a.csv data/b.csv",
        "diff data/a.csv data/b.csv",
        "jq . data/x.json",
        "md5 data/a.csv",
        "md5sum data/a.csv",
        "shasum -a 256 data/a.csv",
        "sha256sum data/a.csv",
    ] {
        assert_eq!(
            evaluate_pre_tool_use(&bash(cmd)).decision,
            Decision::Allow,
            "expected allow: {cmd}"
        );
    }
}

#[test]
fn alti_pipeline_is_allowed() {
    // SPEC-H09:AC-1
    let cmd = "head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c";
    assert_eq!(evaluate_pre_tool_use(&bash(cmd)).decision, Decision::Allow);
}

#[test]
fn mutating_commands_still_denied() {
    // SPEC-H09:AC-1
    for cmd in [
        "sort data/a.csv",
        "uniq data/a.csv data/b.csv",
        "awk '{print}' data/a.csv",
        "xxd data/a.csv",
        "cut -f1 data/a.csv > data/b.csv",
        "rm data/a.csv",
    ] {
        let outcome = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
    }
}

#[test]
fn inline_interpreters_stay_denied_with_hint() {
    // SPEC-H09:AC-2
    for cmd in [
        "python3 -c \"open('data/a.csv').read()\"",
        "uv run python -c \"open('data/a.csv').read()\"",
    ] {
        let outcome = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
        let hint = outcome.remediation.as_deref().unwrap_or("");
        assert!(hint.contains("Read tool"), "hint: {hint}");
        assert!(hint.contains("cat <path> | python3 -c"), "hint: {hint}");
        assert!(
            hint.contains("script outside the protected path"),
            "hint: {hint}"
        );
    }
}

#[test]
fn piped_read_into_interpreter_is_allowed() {
    // SPEC-H09:AC-2
    let cmd = "cat data/a.csv | python3 -c \"import sys; print(sys.stdin.read())\"";
    assert_eq!(evaluate_pre_tool_use(&bash(cmd)).decision, Decision::Allow);
}

//! SPEC-H46 T02 hint tests — assignment hint.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const CLAUDE_PROJECTS: &str = "/Users/shibuka/.claude/projects";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}

// SPEC-H46:AC-2
// SPEC-H46:AC-3
#[test]
fn assignment_hint_contains_shell_variable() -> Result<(), String> {
    // M=/Users/shibuka/.claude/projects; cat $M/x
    // This is a bare assignment feeding a later read command — the assignment
    // itself is denied and should teach the inline rewrite.
    let cmd = format!("M={CLAUDE_PROJECTS}; cat $M/x");
    let d = shell(&cmd)?;
    assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
    let rem = d.remediation.as_deref().unwrap_or("");
    assert!(
        rem.contains("shell variable"),
        "remediation should mention 'shell variable', got: {rem}"
    );
    Ok(())
}

// Root-collapse hint (§2.4): the sed command `… | sed 's/sha256=//'` is denied
// because the `//` token collapses to filesystem root `/`. The spec calls for a
// special hint "A '//' or '=/' token reads as the filesystem root; for sed use
// another delimiter (s|a|b|)." However, detecting this case at `read_list_deny`
// requires knowing *why* `names_protected` returned true — the call site at
// `bronze.rs:727` is outside the allowed touch range for this task, and
// `read_list_deny` only receives `cmd_name`. Without editing decision code, the
// root-collapse case cannot be isolated. The current `READ_LIST_HINT` is kept.

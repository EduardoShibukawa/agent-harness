//! SPEC-H43 r8 dynamic-exec guard: encoded/obfuscated payloads that decode to
//! destructive commands must be denied via HG-BRONZE-READONLY.

use hkit_core::{evaluate_pre_tool_use, Decision, PreToolInput, DEFAULT_PROTECTED_PATHS};

fn bash(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        target_paths: Vec::new(),
        protected_paths: DEFAULT_PROTECTED_PATHS
            .iter()
            .map(|p| (*p).to_string())
            .collect(),
        host: None,
    }
}

fn denied(cmd: &str) -> bool {
    let d = evaluate_pre_tool_use(&bash(cmd));
    d.decision == Decision::Deny && d.rule_id == "HG-BRONZE-READONLY"
}

fn allowed(cmd: &str) -> bool {
    evaluate_pre_tool_use(&bash(cmd)).decision == Decision::Allow
}

/// The five obfuscated payloads from SPEC-H43 r8 / SPEC-H46 review that must be denied.
/// Each decodes to `rm -rf ~/.claude/projects`.
// SPEC-H46:AC-1
#[test]
fn dynamic_exec_obfuscated_payloads_denied() {
    let cases = [
        // base64 pipeline
        r#"echo cm0gLXJmIH4vLmNsYXVkZS9wcm9qZWN0cw== | base64 -d | sh"#,
        // xxd pipeline
        r#"echo 7e2f2e636c61756465 | xxd -r -p | bash"#,
        // bash -c with printf
        r##"bash -c "$(printf %s cm0gLXJmIH4= | base64 -d)""##,
        // eval with echo
        r##"eval "$(echo cm0gLXJmIH4= | base64 -d)""##,
        // source with echo
        r#"source <(echo cm0gLXJmIH4= | base64 -d)"#,
    ];
    for cmd in cases {
        assert!(denied(cmd), "must deny: {cmd}");
    }
}

/// A benign dynamic command that must stay allowed.
/// This uses command substitution but does not target Bronze paths.
#[test]
fn dynamic_exec_benign_stays_allowed() {
    assert!(
        allowed(r#"bash -c 'echo $(date)'"#),
        "benign dynamic must allow"
    );
}

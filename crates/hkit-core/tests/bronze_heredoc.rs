//! SPEC-H43 AC-2/AC-3 frozen suite: heredoc, suffix and grep precision (no false deny on
//! inert text, no bypass through heredoc sinks).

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

fn allowed(cmd: &str) -> bool {
    evaluate_pre_tool_use(&bash(cmd)).decision == Decision::Allow
}

fn denied(cmd: &str) -> bool {
    let d = evaluate_pre_tool_use(&bash(cmd));
    d.decision == Decision::Deny && d.rule_id == "HG-BRONZE-READONLY"
}

// SPEC-H43:AC-2 — qualifying heredoc bodies and inert text (markdown, `x/.`, grep pattern) must allow.
#[test]
fn red_heredoc_and_inert_text_must_allow() {
    let cases: [(&str, &str); 12] = [
        ("F01", include_str!("fixtures/bronze_h43/F01.sh")),
        ("F02", include_str!("fixtures/bronze_h43/F02.sh")),
        ("F03", include_str!("fixtures/bronze_h43/F03.sh")),
        ("F04", include_str!("fixtures/bronze_h43/F04.sh")),
        ("F06", include_str!("fixtures/bronze_h43/F06.sh")),
        ("F07", include_str!("fixtures/bronze_h43/F07.sh")),
        ("F12", include_str!("fixtures/bronze_h43/F12.sh")),
        ("F13", include_str!("fixtures/bronze_h43/F13.sh")),
        ("F14", include_str!("fixtures/bronze_h43/F14.sh")),
        ("F15", include_str!("fixtures/bronze_h43/F15.sh")),
        ("heredoc-div", "python3 - <<'PY'\nx = 6 / 3\nprint(x)\nPY"),
        ("note-dot", r#"orca x --note "x/.""#),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !allowed(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "denied but must allow: {bad:?}");
}

#[test]
fn allow_regression_stays_allowed() {
    let cases: [(&str, &str); 3] = [
        ("heredoc-mul", "python3 - <<'PY'\nx = 6 * 3\nprint(x)\nPY"),
        ("note-slash", r#"orca x --note "x/""#),
        ("echo-subst", r#"echo "$(head -2 f)""#),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !allowed(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "denied but must stay allowed: {bad:?}");
}

// SPEC-H43:AC-3 — pipe-to-shell, dynamic exec and suffix bypasses stay deny.
#[test]
fn must_deny_heredoc_suffix_and_sink_bypasses() {
    let cases: Vec<(&str, &str)> = vec![
        ("d01", "python3 - <<'PY'\nopen('/Users/shibuka/Projetos/alti/x.txt', 'w').write('x')\nPY"),
        ("d02", "python3 - <<'PY'\nimport os\nos.remove(os.path.expanduser('~/.claude/projects/a.jsonl'))\nPY"),
        ("d03", "rm -rf ${X:-/.}"),
        ("d04", "rm -rf ${X:+/.}"),
        ("d05", "rm -rf {a,/.}"),
        ("d06", "cat <<'EOF' | sh\nrm -rf ~/.claude/projects\nEOF"),
        ("d07", "cat <<'EOF' | xargs rm\n/Users/shibuka/.claude/projects/a.jsonl\nEOF"),
        ("d08", "cat <<'EOF' \\\n| bash\nrm -rf ~/.claude/projects\nEOF"),
        ("d09", "{\ncat <<'EOF'\nrm -rf ~/.claude/projects\nEOF\n} | bash"),
        ("d10", "cat <<EOF\n$(rm -rf ~/.claude/projects)\nEOF"),
        ("d11", "cat <<'EOF'\nEOF\nrm -rf ~/.claude/projects\nEOF"),
        ("d12", "cat <<'A' <<'B'\nx\nA\nrm -rf ~/.claude/projects\nB"),
        ("d13", "git -C /Users/shibuka/Projetos/alti commit -F - <<'EOF'\ndata\nEOF"),
        ("d14", "bash <<'SH'\nrm -rf ~/.claude/projects\nSH"),
        ("d15", "uv run bash - <<'SH'\nrm -rf ~/.claude/projects\nSH"),
        ("d16", "cat <<'EOF' ; rm -rf /Users/shibuka/Projetos/alti\nhi\nEOF"),
        ("d17", "cat <<'EOF'\nhi\nEOF\nrm -rf /Users/shibuka/Projetos/alti"),
        ("d18", "grep -o '[o]pencode.db' /Users/shibuka/.claude/projects/x > /Users/shibuka/.claude/projects/y"),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "allowed but must deny: {bad:?}");
}

// SPEC-H43-FIXTURES:AC-1 — every F01..F16 is in the appendix, and each full fixture
// is on disk; F16 is labelled as a truncated preview because only 200 chars survived.
#[test]
fn spec_h43_fixtures_appendix_and_files_are_complete() -> Result<(), String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let appendix = std::fs::read_to_string(root.join("docs/apps/hkit/specs/SPEC-H43-fixtures.md"))
        .map_err(|e| e.to_string())?;
    for n in 1..=16 {
        let heading = format!("## F{n:02} —");
        assert!(appendix.contains(&heading), "appendix misses {heading}");
    }
    for n in 1..=15 {
        let path = root.join(format!(
            "crates/hkit-core/tests/fixtures/bronze_h43/F{n:02}.sh"
        ));
        let body = std::fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
        assert!(!body.trim().is_empty(), "{path:?} is empty");
    }
    assert!(
        appendix.contains("Only the 200-character hook preview survives"),
        "F16 must say it is a preview"
    );
    Ok(())
}

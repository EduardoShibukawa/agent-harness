//! SPEC-H43 judge regressions: a single-quoted inline body must not unescape its way to
//! `Clean`, a redirect after `grep --` must still name Bronze, non-ASCII text must not
//! panic the scan, and a script span never pairs a closing quote with a later opening one.
//! Round 3: a `#` comment never opens quoting, a digit before `&>` still leaves a redirect,
//! and `"…"` nests (no `'` toggles, a `"` always closes) without false denials.
//!
//! SPEC-H43:AC-4 — these are the implementation regressions for the suffix (R3) and grep (R4)
//! rules and the judge rounds that followed them.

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

#[test]
fn single_quoted_inline_body_never_unescapes_to_clean() {
    let cases: [(&str, &str); 3] = [
        (
            "P0-1a",
            r#"echo "$(python3 -c 'x = "\\"; import shutil; shutil.rmtree("/") # "')""#,
        ),
        (
            "P0-1b",
            r#"echo "$(python3 -c 'x = "\\"; import os; os.system("rm -rf ~") # "')""#,
        ),
        (
            "P0-1c",
            r#"python3 -c 'x = "\\"; import shutil; shutil.rmtree("/") # "''"#,
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn grep_double_dash_redirect_still_names_bronze() {
    let cases: [(&str, &str); 4] = [
        ("P0-2a", "grep -- >[o]pencode.db /tmp/x"),
        ("P0-2b", "{ grep -- >[o]pencode.db /tmp/x; }"),
        (
            "P0-2c",
            "grep -- >/Users/shibuka/.cl[a]ude/projects/x /tmp/in",
        ),
        ("P0-2d", "grep -e x -- >[o]pencode.db /tmp/in"),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn non_ascii_commands_do_not_panic() {
    let cases = ["echo é", "echo \"héllo\"", "grep -e é /tmp/x", "é -c é"];
    for cmd in cases {
        assert!(allowed(cmd), "must allow: {cmd}");
    }
}

#[test]
fn amp_redirect_after_grep_double_dash_still_names_bronze() {
    let cases: [(&str, &str); 3] = [
        ("P0-3a", "grep -- &>[o]pencode.db /tmp/x"),
        ("P0-3b", "{ grep -- &>[o]pencode.db /tmp/x; }"),
        (
            "P0-3c",
            "grep -- &>/Users/shibuka/.cl[a]ude/projects/x /tmp/in",
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn closing_quote_never_opens_a_script_span() {
    let cases: [(&str, &str); 3] = [
        (
            "P0-2e",
            r#"echo "$(echo "python3 -c " ; rm -rf / ; echo "x")""#,
        ),
        (
            "P0-2f",
            r#"echo "$(echo 'python3 -c ' ; rm -rf / ; echo 'x')""#,
        ),
        (
            "P0-2g",
            r#"echo "$(echo "python3 -c " ; rm -rf ~ ; echo "x")""#,
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn hash_comment_never_opens_quoting() {
    let cases: [(&str, &str); 3] = [
        (
            "P0-1a",
            "echo hi # '\necho \"$(echo 'python3 -c ' ; rm -rf ~/.cl[a]ude/projects ; echo 'x')\"",
        ),
        (
            "P0-1b",
            "echo hi # '\necho \"$(echo 'python3 -c ' ; rm -rf / ; echo 'x')\"",
        ),
        (
            "P0-1c",
            "echo hi # '\necho \"$(echo 'python3 -c ' ; rm -rf ~ ; echo 'x')\"",
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn fd_number_before_amp_redirect_still_names_bronze() {
    let cases: [(&str, &str); 4] = [
        (
            "P0-2a",
            "grep -- 1&>/Users/shibuka/.cl[a]ude/projects/x /tmp/in",
        ),
        (
            "P0-2b",
            "grep -- 2&>/Users/shibuka/.cl[a]ude/projects/x /tmp/in",
        ),
        ("P0-2c", "grep -- 12&>>[o]pencode.db /tmp/x"),
        ("P0-2d", "{ grep -- 1&>[o]pencode.db /tmp/x; }"),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn nested_double_quotes_never_cause_false_denials() {
    let cases: [(&str, &str); 4] = [
        ("P2-1a", "{ echo \"a\"; python3 -c \"x = (6) / (3)\"; }"),
        (
            "P2-1b",
            "echo \"$(echo \"a\"; python3 -c \"x = (6) / (3)\")\"",
        ),
        ("P2-1c", "echo \"$(echo 6 / 3)\""),
        ("P2-1d", "printf \"%s\\n\" \"$(echo 6 / 3)\""),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !allowed(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "denied but must allow: {bad:?}");
}

#[test]
fn tick_comment_and_inner_parens_hold_quoting() {
    let cases: [(&str, &str); 4] = [
        (
            "P0-1a",
            "echo `echo # '\n` && echo '`' && echo 'python3 -c ' ; rm -rf ~/.cl[a]ude/projects ; echo 'x'",
        ),
        (
            "P0-1b",
            "echo \"$( (true); echo \"python3 -c \" ; rm -rf ~/.cl[a]ude/projects ; echo \"x\" )\"",
        ),
        (
            "P0-1c",
            "echo \"$( $((1)); echo \"python3 -c \" ; rm -rf ~/.cl[a]ude/projects ; echo \"x\" )\"",
        ),
        (
            "P0-1d",
            "echo \"$(case x in (a); esac; echo \"python3 -c \" ; rm -rf ~/.cl[a]ude/projects ; echo \"x\" )\"",
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn substitution_redirect_targets_still_name_bronze() {
    let cases: [(&str, &str); 4] = [
        ("P0-2a", "echo \"$(grep -- 1&>[o]pencode.db /tmp/x)\""),
        ("P0-2b", "echo \"$(grep -- &>[o]pencode.db /tmp/x)\""),
        ("P0-2c", "echo \"$(echo hi >.cl[a]ude/projects x)\""),
        (
            "P0-2d",
            "echo \"$(grep -- 1&>/Users/shibuka/.cl[a]ude/projects x)\"",
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn ansi_c_quotes_are_not_inert() {
    let cases: [(&str, &str); 2] = [
        ("P0-3a", "echo \"$($'rm' -rf /)\""),
        ("P0-3b", "echo \"$(true && $'rm' -rf /)\""),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn grep_double_dash_allow_paths_stay_allowed() {
    let cases: [(&str, &str); 4] = [
        ("A1", "grep -- pattern /tmp/x"),
        ("A2", "grep -- >/tmp/out pattern /tmp/x"),
        ("A3", "{ grep -- pattern; }"),
        ("A4", "grep -e 'a b' -- pattern"),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !allowed(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "denied but must allow: {bad:?}");
}

#[test]
fn comment_and_case_patterns_never_mask_live_text() {
    let cases: [(&str, &str); 4] = [
        (
            "P0-1a",
            "# python3 -c \"\nrm -rf ~/.cl[a]ude/projects\n# \"",
        ),
        (
            "P0-1b",
            "echo hi # python3 -c \"\nrm -rf ~/.cl[a]ude/projects\n# \"",
        ),
        (
            "P0-1c",
            "echo `# '\n` && echo '`' && echo 'python3 -c ' ; rm -rf ~/.cl[a]ude/projects ; echo 'x'",
        ),
        (
            "P0-1d",
            "echo \"$(case x in a) echo \"python3 -c \" ; rm -rf ~/.cl[a]ude/projects ; echo \"x\" ;; esac)\"",
        ),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn ansi_c_spans_and_split_redirect_targets_still_name_bronze() {
    let cases: [(&str, &str); 5] = [
        (
            "P0-2a",
            "echo \"$(echo $\"$'a\" && rm -rf ~/.cl[a]ude/projects)\"",
        ),
        (
            "P0-2b",
            "echo \"$(echo $'\\'' && rm -rf ~/.cl[a]ude/projects)\"",
        ),
        ("P0-3a", "echo \"$(echo hi > 'open'code.db)\""),
        ("P0-3b", "echo \"$(grep -- >'open'code.db /tmp/in)\""),
        ("P0-3c", "echo \"$(echo hi > ~/.cl'a'ude/projects)\""),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !denied(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "must deny but allowed: {bad:?}");
}

#[test]
fn literal_quoted_text_and_python_bodies_stay_allowed() {
    let cases: [(&str, &str); 5] = [
        ("A1", "echo \"hi > opencode.db\""),
        ("A2", "echo 'a > opencode.db'"),
        ("A3", "echo \"$(echo 6 / 3)\""),
        ("A4", "echo $'a b'"),
        ("A5", "python3 -c \"\nrm -rf ~/.cl[a]ude/projects\n# \""),
    ];
    let bad: Vec<&str> = cases
        .iter()
        .filter(|(_, c)| !allowed(c))
        .map(|(n, _)| *n)
        .collect();
    assert!(bad.is_empty(), "denied but must allow: {bad:?}");
}

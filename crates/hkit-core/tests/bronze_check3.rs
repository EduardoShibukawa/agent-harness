//! SPEC-H40 T04d frozen suite. RED first; never edit after `test(SPEC-H40 T04d): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, PreToolInput};
use serde_json::json;

fn decision(cmd: &str) -> Result<Decision, String> {
    let input: PreToolInput =
        serde_json::from_value(json!({"tool_name": "Bash", "command": cmd, "host": null}))
            .map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input).decision)
}

fn expect(cmds: &[&str], want: Decision) -> Result<(), String> {
    for cmd in cmds {
        assert_eq!(decision(cmd)?, want, "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn git_writes_in_backticks_denied() -> Result<(), String> {
    expect(
        &[
            r#"echo "`cd ~ && git -C Projetos/alti reset --hard`""#,
            r#"echo "`cd ~; git -C Projetos/alti commit -m x`""#,
            r#"echo "`cd ~ && git -C Projetos/alti clean -fdx`""#,
            r#"printf %s "`cd ~ && git -C Projetos/alti checkout .`""#,
            r#"echo "`cd /Users/shibuka && git -C Projetos/alti add .`""#,
        ],
        Decision::Deny,
    )
}

#[test]
fn git_writes_in_compound_denied() -> Result<(), String> {
    expect(
        &[
            r#"echo "$(cd ~ && git -C Projetos/alti reset --hard)""#,
            r#"echo "$(cd ~ && git -C Projetos/alti commit -m x)""#,
            r#"echo "$(cd ~ && git -C Projetos/alti clean -fdx)""#,
            "(cd ~ && git -C Projetos/alti checkout .)",
            r#"echo "$(git -C ~/Projetos/alti add .)""#,
        ],
        Decision::Deny,
    )
}

#[test]
fn quoted_names_in_substitution_denied() -> Result<(), String> {
    expect(
        &[
            r#"echo "$(rm /Users/shibuka/Proj'etos'/alti/x)""#,
            r#"echo "$(rm ~/.cl'aude'/projects/x)""#,
            r#"echo "$(rm ~/.cl\aude/projects/x)""#,
            r#"echo "$(rm $'/Users/shibuka/Projetos/alti/x')""#,
            r#"echo "`rm ~/.cl'aude'/projects/x`""#,
            "(rm /Users/shibuka/Proj'etos'/alti/x)",
        ],
        Decision::Deny,
    )
}

#[test]
fn compound_reads_still_allowed() -> Result<(), String> {
    expect(
        &[
            r#"echo "$(git status --short)""#,
            r#"echo "`cd ~ && git -C Projetos/alti log --oneline | head -1`""#,
            "(cd /tmp && git commit -m x)",
            r#"echo "$(date)""#,
            r#"echo "it's $(date)""#,
            "cat '/Users/shibuka/Projetos/alti/README.md' | head",
            "grep -E '(a|b)' /Users/shibuka/Projetos/alti/x",
            "(cd /tmp && ls)",
            "cargo test -q 2>&1 | tail -5",
        ],
        Decision::Allow,
    )
}

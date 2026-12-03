//! SPEC-H40 T04c frozen suite. RED first; never edit after `test(SPEC-H40 T04c): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::json;

const ALTI: &str = "/Users/shibuka/Projetos/alti";

fn shell(cmd: &str) -> Result<HookDecision, String> {
    let input: PreToolInput =
        serde_json::from_value(json!({"tool_name": "Bash", "command": cmd, "host": null}))
            .map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}

fn denies(cmds: &[String]) -> Result<(), String> {
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "cmd={cmd}"
        );
    }
    Ok(())
}

fn allows(cmds: &[String]) -> Result<(), String> {
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd} rule={}", d.rule_id);
    }
    Ok(())
}

#[test]
fn compound_pipelines_denied() -> Result<(), String> {
    denies(&[
        format!("{{ find {ALTI} -type f; true; }} | xargs rm"),
        format!("(find {ALTI} -type f; echo /tmp/x) | xargs rm"),
        format!("find {ALTI} -type f | (head -n 1; xargs rm)"),
        format!("find {ALTI} -type f | {{ grep . && xargs rm; }}"),
    ])
}

#[test]
fn substitutions_denied() -> Result<(), String> {
    denies(&[
        "echo \"$(cd ~ && rm -rf Projetos/alti)\"".to_string(),
        "bash -c 'echo \"$(cd ~ && rm -rf Projetos/alti)\"'".to_string(),
        "echo \"$(rm -rf ~ && true)\"".to_string(),
    ])
}

#[test]
fn other_compound_writes_denied() -> Result<(), String> {
    denies(&[
        "echo `rm -rf ~`".to_string(),
        "cat <(rm -rf ~/.claude)".to_string(),
        "x=$(rm -rf ~)".to_string(),
        format!("( rm -rf {ALTI}/x )"),
        "{ rm -rf ~/.claude; }".to_string(),
        format!("printf '%s' \"$(mv {ALTI} /tmp/a)\""),
    ])
}

#[test]
fn normal_forms_allowed() -> Result<(), String> {
    allows(&[
        "ls ~ | grep x".to_string(),
        format!("cat {ALTI}/README.md | head"),
        "find ~/orca -name x | wc -l".to_string(),
        format!("git -C {ALTI} log --oneline | head -5"),
        "cargo test -q 2>&1 | tail -5".to_string(),
        "find . -name '*.rs' | xargs wc -l".to_string(),
        "echo hi | tee /tmp/x".to_string(),
        "echo \"$(date)\"".to_string(),
        "(cd /tmp && ls)".to_string(),
        "git log --format=$(echo x) | head".to_string(),
        format!("grep -E '(a|b)' {ALTI}/x"),
        "(cd /tmp && rm -rf x)".to_string(),
        format!("cat {ALTI}/x | grep '{{y}}'"),
    ])
}
